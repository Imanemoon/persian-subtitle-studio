//! دستورهای بررسی و نصب به‌روزرسانی — لایهٔ نازک Tauri؛ منطق در `update.rs`.
//!
//! - بررسی‌ها در `spawn_blocking` انجام می‌شوند تا event loop/رابط کند نشود.
//! - نتیجهٔ موفق در settings ذخیره می‌شود؛ شکست‌ها cooldown نمی‌سازند.
//! - نصب فقط پس از دانلود و تطبیق SHA256 با checksum رسمی ریلیز آغاز می‌شود.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex, PoisonError};

use tauri::{AppHandle, Emitter, Manager};

use crate::update::{
    acquire_check_guard, check, production_download, production_fetch, production_launch_installer,
    release_api_url, run_update_install, CheckGuard, UpdateCheckSettings, UpdateInstallState,
    UpdateInstallStatus, UpdateState, UpdateStatus,
};

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// وضعیت آخرین نصب — برای UI و reattach.
static INSTALL_STATE: LazyLock<Mutex<UpdateInstallState>> =
    LazyLock::new(|| Mutex::new(UpdateInstallState::default()));
static INSTALL_IN_FLIGHT: AtomicBool = AtomicBool::new(false);
static INSTALL_CANCEL: AtomicBool = AtomicBool::new(false);

fn store_install_state(next: &UpdateInstallState) {
    *INSTALL_STATE.lock().unwrap_or_else(PoisonError::into_inner) = next.clone();
}

/// وضعیت واقعی آخرین تلاش نصب (idle/downloading/verifying/launched/failed/...).
#[tauri::command]
pub fn get_update_install_state() -> UpdateInstallState {
    INSTALL_STATE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// شروع دانلود + بررسی checksum + اجرای نصب‌کننده در thread جدا.
#[tauri::command]
pub fn start_update_install(app: AppHandle) -> Result<UpdateInstallState, String> {
    if INSTALL_IN_FLIGHT
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err("یک به‌روزرسانی دیگر در حال دریافت یا نصب است.".into());
    }
    INSTALL_CANCEL.store(false, Ordering::SeqCst);
    let initial = UpdateInstallState {
        status: UpdateInstallStatus::Downloading,
        downloaded_bytes: 0,
        total_bytes: None,
        percent: 0,
        message: Some("در حال آماده‌سازی به‌روزرسانی…".into()),
    };
    store_install_state(&initial);
    let current_version = app.package_info().version.to_string();
    let api_url = release_api_url();
    let app_worker = app.clone();
    let spawned = std::thread::Builder::new()
        .name("subsync-update-install".into())
        .spawn(move || {
            let mut emit = |state: &UpdateInstallState| {
                store_install_state(state);
                let _ = app_worker.emit("update:install", state);
            };
            let outcome = run_update_install(
                &current_version,
                &api_url,
                &production_fetch,
                &|url, dest, expected_size, cancel, progress| {
                    production_download(url, dest, expected_size, cancel, progress)
                },
                &|path| production_launch_installer(path),
                &INSTALL_CANCEL,
                &mut emit,
            );
            crate::logging::info(
                "update",
                &format!(
                    "پایان تلاش نصب به‌روزرسانی: {:?}{}",
                    outcome.status,
                    outcome
                        .message
                        .as_deref()
                        .map(|m| format!(" — {m}"))
                        .unwrap_or_default()
                ),
            );
            INSTALL_IN_FLIGHT.store(false, Ordering::SeqCst);
            INSTALL_CANCEL.store(false, Ordering::SeqCst);
        });
    if let Err(error) = spawned {
        INSTALL_IN_FLIGHT.store(false, Ordering::SeqCst);
        return Err(format!("شروع Thread نصب به‌روزرسانی ناموفق بود: {error}"));
    }
    Ok(initial)
}

/// لغو امن دریافت/بررسی — اگر نصب‌کننده قبلاً اجرا شده باشد اثری ندارد.
#[tauri::command]
pub fn cancel_update_install() -> bool {
    if INSTALL_IN_FLIGHT.load(Ordering::SeqCst) {
        INSTALL_CANCEL.store(true, Ordering::SeqCst);
        true
    } else {
        false
    }
}

/// وضعیت ذخیره‌شدهٔ بررسی به‌روزرسانی — poison-safe.
fn persisted(state: &tauri::State<'_, crate::state::AppState>) -> UpdateCheckSettings {
    let settings = state
        .settings
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    settings.update_check.clone()
}

/// ذخیرهٔ نتیجهٔ موفق بررسی — شکست هرگز persist نمی‌شود.
fn persist_success(state: &tauri::State<'_, crate::state::AppState>, outcome: &UpdateState) {
    let mut settings = state
        .settings
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    settings.update_check = UpdateCheckSettings {
        last_checked_ms: outcome.last_checked_ms,
        last_outcome: Some(crate::update::PersistedUpdateOutcome {
            status: outcome.status,
            latest_version: outcome.latest_version.clone(),
            release_page_url: outcome.release_page_url.clone(),
            published_at_ms: outcome.published_at_ms,
            release_notes: outcome.release_notes.clone(),
            installer: outcome.installer.clone(),
        }),
    };
}

/// بازسازی وضعیت از نتیجهٔ ذخیره‌شده (داخل cooldown بدون شبکه).
fn compose_persisted(current_version: String, persisted: &UpdateCheckSettings) -> UpdateState {
    match &persisted.last_outcome {
        Some(outcome) => UpdateState {
            current_version,
            status: outcome.status,
            latest_version: outcome.latest_version.clone(),
            release_page_url: outcome.release_page_url.clone(),
            published_at_ms: outcome.published_at_ms,
            release_notes: outcome.release_notes.clone(),
            installer: outcome.installer.clone(),
            last_checked_ms: persisted.last_checked_ms,
            error: None,
        },
        None => UpdateState {
            current_version,
            status: UpdateStatus::UpToDate,
            latest_version: None,
            release_page_url: None,
            published_at_ms: None,
            release_notes: None,
            installer: None,
            last_checked_ms: None,
            error: Some("هنوز بررسی به‌روزرسانی انجام نشده است.".into()),
        },
    }
}

/// بررسی با guard ضد هم‌زمانی + spawn_blocking + persist نتیجهٔ موفق.
async fn perform_check(app: AppHandle) -> Result<UpdateState, String> {
    if !acquire_check_guard() {
        return Err("بررسی به‌روزرسانی دیگری در حال انجام است؛ کمی بعد دوباره تلاش کنید.".into());
    }
    let _guard = CheckGuard;
    let state = app.state::<crate::state::AppState>();
    let current_version = app.package_info().version.to_string();
    let result =
        tauri::async_runtime::spawn_blocking(move || check(&current_version, &production_fetch))
            .await
            .map_err(|e| format!("اجرای بررسی به‌روزرسانی ناموفق بود: {e}"))?;
    if result.last_checked_ms.is_some() {
        persist_success(&state, &result);
    }
    Ok(result)
}

/// وضعیت به‌روزرسانی برای UI — داخل cooldown از نتیجهٔ ذخیره‌شده، بیرون آن شبکه.
#[tauri::command]
pub async fn get_update_state(app: AppHandle) -> Result<UpdateState, String> {
    let persisted_value = {
        let state = app.state::<crate::state::AppState>();
        persisted(&state)
    };
    let current_version = app.package_info().version.to_string();
    if crate::update::within_cooldown(
        persisted_value.last_checked_ms,
        persisted_value.last_outcome.is_some(),
        now_ms(),
    ) {
        return Ok(compose_persisted(current_version, &persisted_value));
    }
    perform_check(app).await
}

/// بررسی دستی — همیشه شبکه.
#[tauri::command]
pub async fn check_for_updates(app: AppHandle) -> Result<UpdateState, String> {
    perform_check(app).await
}

/// باز کردن صفحهٔ انتشار رسمی (allowlist سخت‌گیرانه).
#[tauri::command]
pub fn open_release_page(url: String) -> Result<(), String> {
    let url = crate::update::validate_release_page_url_for_command(&url)?;
    crate::logging::info("update", &format!("باز کردن صفحهٔ انتشار در مرورگر: {url}"));
    std::process::Command::new("explorer")
        .arg(&url)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("باز کردن صفحهٔ انتشار ناموفق بود: {e}"))
}
