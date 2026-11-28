//! دستورهای بررسی به‌روزرسانی — لایهٔ نازک Tauri؛ منطق در `update.rs`.
//!
//! قراردادها:
//! - بررسی شبکه‌ای در spawn_blocking — هرگز runtime/main-thread بلاک نمی‌شود
//!   و هیچ‌گاه مانع باز شدن برنامه یا پردازش زیرنویس نیست (شکست فقط وضعیت است).
//! - cooldown فقط با نتیجهٔ موفق persisted می‌شود؛ شکست دفعهٔ بعد دوباره بررسی.
//! - نسخهٔ نصب‌شده فقط از package_info (tauri.conf.json) — بدون ثابت تکراری.

use tauri::{AppHandle, Manager};

use crate::update::{
    acquire_check_guard, check, production_fetch, CheckGuard, UpdateCheckSettings, UpdateState,
    UpdateStatus,
};

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// وضعیت ذخیره‌شدهٔ settings را می‌خواند — poison-safe.
fn persisted(state: &tauri::State<'_, crate::state::AppState>) -> UpdateCheckSettings {
    let settings = state
        .settings
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    settings.update_check.clone()
}

/// ذخیرهٔ نتیجهٔ موفق در settings — هیچ retry ای لازم نیست؛ شکست ذخیره فقط
/// لاگ می‌شود (بررسی بعدی دوباره تلاش می‌کند).
fn persist_success(state: &tauri::State<'_, crate::state::AppState>, outcome: &UpdateState) {
    let mut settings = state
        .settings
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    settings.update_check = UpdateCheckSettings {
        last_checked_ms: outcome.last_checked_ms,
        last_outcome: Some(crate::update::PersistedUpdateOutcome {
            status: outcome.status,
            latest_version: outcome.latest_version.clone(),
            release_page_url: outcome.release_page_url.clone(),
            published_at_ms: outcome.published_at_ms,
            release_notes: outcome.release_notes.clone(),
        }),
    };
}

/// ترکیب وضعیت نمایشی از نتیجهٔ ماندگار — نسخهٔ فعلی runtime است.
fn compose_persisted(current_version: String, persisted: &UpdateCheckSettings) -> UpdateState {
    match &persisted.last_outcome {
        Some(outcome) => UpdateState {
            current_version,
            status: outcome.status,
            latest_version: outcome.latest_version.clone(),
            release_page_url: outcome.release_page_url.clone(),
            published_at_ms: outcome.published_at_ms,
            release_notes: outcome.release_notes.clone(),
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
            last_checked_ms: None,
            error: Some("هنوز بررسی موفقی انجام نشده است.".into()),
        },
    }
}

/// هستهٔ بررسی شبکه‌ای — گارد هم‌زمان + spawn_blocking + persist موفق.
async fn perform_check(app: AppHandle) -> Result<UpdateState, String> {
    if !acquire_check_guard() {
        return Err("بررسی به‌روزرسانی دیگری در جریان است؛ چند لحظه بعد دوباره تلاش کنید.".into());
    }
    let _guard = CheckGuard;
    let state = app.state::<crate::state::AppState>();
    let current_version = app.package_info().version.to_string();
    let result =
        tauri::async_runtime::spawn_blocking(move || check(&current_version, &production_fetch))
            .await
            .map_err(|e| format!("خطای داخلی بررسی به‌روزرسانی: {e}"))?;
    if result.last_checked_ms.is_some() {
        // فقط نتیجهٔ موفق (یا NoReleases — بررسی واقعی انجام شده) persisted می‌شود
        persist_success(&state, &result);
    }
    Ok(result)
}

/// وضعیت به‌روزرسانی برای UI — با احترام به cooldown؛ درون cooldown نتیجهٔ
/// ذخیره‌شده بدون شبکه برمی‌گردد، بیرون آن بررسی تازه انجام می‌شود.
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

/// بررسی دستی صریح — همیشه شبکه، بدون cooldown؛ برای دکمهٔ «بررسی به‌روزرسانی».
#[tauri::command]
pub async fn check_for_updates(app: AppHandle) -> Result<UpdateState, String> {
    perform_check(app).await
}

/// باز کردن صفحهٔ انتشار در مرورگر پیش‌فرض — URL دوباره در مرز command
/// اعتبارسنجی می‌شود (allowlist سخت‌گیرانه؛ ورودی فرانت هرگز قابل اعتماد نیست).
/// explorer بدون shell — هیچ تفسیر دستوری رخ نمی‌دهد.
#[tauri::command]
pub fn open_release_page(url: String) -> Result<(), String> {
    let url = crate::update::validate_release_page_url_for_command(&url)?;
    crate::logging::info("update", &format!("باز کردن صفحهٔ انتشار در مرورگر: {url}"));
    std::process::Command::new("explorer")
        .arg(&url)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("باز کردن مرورگر ناموفق بود: {e}"))
}
