//! دستورهای Watch Folder — lifecycle حلقهٔ نظارت + پیکربندی ماندگار.
//!
//! منطق کشف/پایداری/تکرار در `watch.rs` (دامنه، بدون وابستگی به commands)؛
//! اینجا فقط wiring است: ساخت seam ارسال production (همان هستهٔ مشترک
//! pipeline)، spawn/stop thread و اعتبارسنجی ورودی کاربر.
//!
//! قراردادها:
//! - نظارت فقط با انتخاب صریح کاربر فعال می‌شود؛ پیش‌فرض خاموش.
//! - start/stop idempotent است — هیچ thread تکراری یا leakedtask ای نمی‌ماند.
//! - تعارض admission در خود حلقه مدیریت می‌شود (poll بعدی retry)؛ اینجا
//!   فقط خطاهای ساخت/اعتبارسنجی Err می‌دهند.

use std::sync::Arc;

use tauri::{AppHandle, Manager};

use crate::state::{AppPaths, AppState};
use crate::watch::{WatchConfig, WatchStatus};

/// ترکیب نمای وضعیت برای UI — config از دیسک (منبع حقیقت پیکربندی) و
/// وضعیت زندهٔ runtime (در صورت خاموشی: مقادیر پیش‌فرض صادقانه).
fn status_view(app: &AppHandle) -> WatchStatus {
    let state = app.state::<AppState>();
    let active = state
        .watch_handle
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_some();
    let runtime = state
        .watch_status
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    let config = crate::watch::load_config(&app.state::<AppPaths>().config_dir);
    WatchStatus {
        enabled: config.enabled,
        // active فقط از handle واقعی می‌آید نه از status thread
        active,
        folder: config.folder,
        poll_interval_secs: config.poll_interval_secs,
        last_scan_ms: if active { runtime.last_scan_ms } else { None },
        last_error: if active { runtime.last_error } else { None },
        submitted_count: if active { runtime.submitted_count } else { 0 },
        files: if active { runtime.files } else { Vec::new() },
    }
}

/// شروع حلقهٔ نظارت — idempotent: اگر فعال است کاری نمی‌کند.
/// شکست → Err؛ هیچ‌گاه برنامه را نمی‌شکند.
pub(crate) fn start_watcher(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    let handle_slot = state
        .watch_handle
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if handle_slot.is_some() {
        return Ok(()); // از قبل فعال — idempotent
    }
    drop(handle_slot);
    let (folder, poll_interval_secs, history_dir) = {
        let paths = app.state::<AppPaths>();
        let config = crate::watch::load_config(&paths.config_dir);
        let Some(folder) = config.folder.clone() else {
            return Err("پوشهٔ نظارت انتخاب نشده است.".into());
        };
        if !std::path::Path::new(&folder).is_dir() {
            return Err(format!("پوشهٔ نظارت روی دیسک پیدا نشد: {folder}"));
        }
        (
            folder,
            config.poll_interval_secs,
            paths.data_dir.join("history"),
        )
    };

    let status_arc = {
        let state = app.state::<AppState>();
        Arc::clone(&state.watch_status)
    };
    let stop = Arc::new(crate::watch::StopSignal::new());
    let loop_stop = Arc::clone(&stop);
    let app_for_submit = app.clone();
    let folder_for_submit = folder.clone();

    // seam ارسال production — همان هستهٔ مشترک pipeline (admission/لغو/timeout/
    // no-overwrite و ثبت تاریخچهٔ خودکار همه از همان مسیر عادی می‌آیند)
    let submit = move |paths: &[String]| -> Result<(), String> {
        let state = app_for_submit.state::<AppState>();
        // زمینهٔ هم‌پوشه برای کشف بین‌فایلی — خود فایل‌ها پردازش نمی‌شوند.
        let context_paths =
            crate::watch::folder_video_paths(std::path::Path::new(&folder_for_submit));
        let input = crate::pipeline::PipelineInput::Files {
            paths: paths.to_vec(),
            context_paths,
            user_subtitles: Vec::new(),
        };
        crate::commands::pipeline::start_pipeline_core(app_for_submit.clone(), state, input, None)
            .map(|_| ())
    };

    let spawned = std::thread::Builder::new()
        .name("watch-folder".into())
        .spawn(move || {
            let mut submit = submit;
            crate::watch::run_watch_loop(
                folder.into(),
                poll_interval_secs,
                status_arc,
                loop_stop,
                Some(history_dir),
                &mut submit,
            );
        });
    match spawned {
        Ok(_) => {
            let state = app.state::<AppState>();
            *state
                .watch_handle
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) =
                Some(crate::watch::WatchHandle::new(stop));
            crate::logging::info("watch", "نظارت پوشه فعال شد");
            Ok(())
        }
        Err(err) => {
            stop.stop();
            Err(format!("شروع حلقهٔ نظارت ناموفق بود: {err}"))
        }
    }
}

/// توقف حلقهٔ نظارت — idempotent؛ سیگنال توقف فوری است (بدون join بلاک‌کننده؛
/// thread تمیز خارج می‌شود و status خودش active=false می‌گذارد).
pub(crate) fn stop_watcher(app: &AppHandle) {
    let state = app.state::<AppState>();
    let taken = {
        let mut slot = state
            .watch_handle
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        slot.take()
    };
    if let Some(handle) = taken {
        handle.request_stop();
        crate::logging::info("watch", "نظارت پوشه متوقف شد");
    }
}

/// همگام‌سازی lifecycle با پیکربندی ذخیره‌شده — در شروع برنامه هم صدا زده
/// می‌شود: نظارت فقط وقتی config کاربر enabled باشد شروع می‌شود.
pub(crate) fn sync_watcher(app: &AppHandle) {
    let config = crate::watch::load_config(&app.state::<AppPaths>().config_dir);
    if config.enabled && config.folder.is_some() {
        if let Err(err) = start_watcher(app) {
            crate::logging::warn("watch", &format!("شروع نظارت در sync ناموفق بود: {err}"));
        }
    } else {
        stop_watcher(app);
    }
}

/// وضعیت نظارت برای UI — هیچ عمل جانبی ندارد.
#[tauri::command]
pub fn get_watch_folder_status(app: AppHandle) -> WatchStatus {
    status_view(&app)
}

/// ذخیرهٔ پیکربندی نظارت + همگام‌سازی lifecycle — نویسندهٔ واحد پیکربندی
/// بک‌اند است (فرانت فقط این دستور را صدا می‌زند؛ هیچ مسیر draft-محور
/// settings برای این بخش وجود ندارد).
#[tauri::command]
pub fn set_watch_folder_config(
    app: AppHandle,
    enabled: bool,
    folder: Option<String>,
    poll_interval_secs: Option<u32>,
) -> Result<WatchStatus, String> {
    let mut config = WatchConfig {
        enabled,
        folder,
        poll_interval_secs: poll_interval_secs
            .unwrap_or(crate::watch::WATCH_POLL_INTERVAL_DEFAULT_SECS),
    };
    config.sanitized()?;

    let changed = {
        let paths = app.state::<AppPaths>();
        let old = crate::watch::load_config(&paths.config_dir);
        let changed = config != old;
        crate::watch::save_config(&paths.config_dir, &config)?;
        changed
    };

    if changed {
        // restart قطعی — پیکربندی تازه (پوشه/فاصله) از cycle بعدی اعمال می‌شود
        stop_watcher(&app);
        if config.enabled {
            start_watcher(&app)?;
        }
    }
    Ok(status_view(&app))
}
