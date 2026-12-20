//! دستورهای تاریخچهٔ پردازش — query/precheck/retry؛ لایهٔ نازک Tauri.
//!
//! منطق retry: اعتبارسنجی fail-closed در `history::validate_retry`، سپس
//! شروع از **همان هستهٔ مشترک pipeline** (`start_pipeline_core`) با
//! `retry_of` — هیچ پیاده‌سازی موازی‌ای وجود ندارد و admission/لغو/timeout
//! و no-overwrite همان مسیرهای موجود است.

use tauri::{AppHandle, Manager, State};

use crate::history::{HistoryEntry, PrecheckMatch, RetryValidation};
use crate::pipeline::PipelineSnapshot;
use crate::state::{AppPaths, AppState};

/// تاریخچهٔ کامل — جدیدترین اول؛ فرانت فیلتر/جست‌وجو را خودش انجام می‌دهد
/// (سقف entries بک‌اند ۱۰۰۰ است و پاسخ کوچک می‌ماند).
#[tauri::command]
pub fn get_history(paths: State<'_, AppPaths>) -> Result<Vec<HistoryEntry>, String> {
    Ok(crate::history::load_entries(
        &paths.data_dir.join("history"),
    ))
}

/// هشدار «قبلاً پردازش‌شده» — فقط مشاوره؛ هیچ چیز را نمی‌بندد و نمی‌پرد.
/// خواندن ساده از فایل تاریخچه (زیر قفل IO) — با jobهای هم‌زمان race نمی‌سازد.
#[tauri::command]
pub fn check_history_precheck(
    paths: State<'_, AppPaths>,
    video_paths: Vec<String>,
) -> Result<Vec<PrecheckMatch>, String> {
    Ok(crate::history::find_precheck_matches(
        &paths.data_dir.join("history"),
        &video_paths,
    ))
}

/// اعتبارسنجی نمایشی retry — همان بررسی‌های خود retry برای UI؛ اجرا در
/// `retry_history_entry` دوباره از نو اعتبارسنجی می‌کند (fail-closed).
#[tauri::command]
pub fn validate_history_retry(
    paths: State<'_, AppPaths>,
    entry_id: String,
) -> Result<RetryValidation, String> {
    let entries = crate::history::load_entries(&paths.data_dir.join("history"));
    Ok(crate::history::validate_retry(&entries, &entry_id))
}

/// تلاش دوبارهٔ یک رکورد ناموفق — اعتبارسنجی از نو (هرگز اعتبار نمایشی به
/// اجرا اعتماد نمی‌کند)، سپس شروع pipeline با یک ویدیو و لینک `retry_of`.
/// رکورد جدید در پایان اجرا به‌طور خودکار ثبت می‌شود (hook در run_worker).
#[tauri::command]
pub fn retry_history_entry(
    app: AppHandle,
    state: State<'_, AppState>,
    entry_id: String,
) -> Result<PipelineSnapshot, String> {
    let paths = app.state::<AppPaths>();
    let entries = crate::history::load_entries(&paths.data_dir.join("history"));
    let validation = crate::history::validate_retry(&entries, &entry_id);
    let entry = match validation.entry {
        Some(entry) if validation.ok => entry,
        _ => {
            return Err(validation
                .error
                .unwrap_or_else(|| "تلاش دوباره مجاز نیست.".into()))
        }
    };
    crate::logging::info(
        "history",
        &format!("تلاش دوبارهٔ رکورد {} برای {}", entry.id, entry.video_path),
    );
    let input = crate::pipeline::PipelineInput::Files {
        paths: vec![entry.video_path],
        context_paths: Vec::new(),
        user_subtitles: Vec::new(),
    };
    super::pipeline::start_pipeline_core(app, state, input, Some(entry.id))
}

/// تلاش دوبارهٔ فقط یک آیتم ناموفق از نتیجهٔ اجرای جاری (دکمهٔ Retry کنار
/// همان ردیف). Fail-closed: جدیدترین رکورد تاریخچهٔ همین ویدیو باید Failed
/// باشد و فایل موجود باشد؛ pipeline فقط با همین یک مسیر اجرا می‌شود تا هیچ
/// آیتم موفق/خروجی موفق دیگری تکرار یا دست‌کاری نشود.
#[tauri::command]
pub fn retry_failed_item(
    app: AppHandle,
    state: State<'_, AppState>,
    video_path: String,
) -> Result<PipelineSnapshot, String> {
    let paths = app.state::<AppPaths>();
    let entries = crate::history::load_entries(&paths.data_dir.join("history"));
    let validation = crate::history::validate_retry_for_video_path(&entries, &video_path);
    let entry = match validation.entry {
        Some(entry) if validation.ok => entry,
        _ => {
            return Err(validation
                .error
                .unwrap_or_else(|| "تلاش دوباره مجاز نیست.".into()))
        }
    };
    crate::logging::info(
        "history",
        &format!(
            "تلاش دوبارهٔ آیتم ناموفق ( نتیجه {} ) برای {}",
            entry.id, entry.video_path
        ),
    );
    let input = crate::pipeline::PipelineInput::Files {
        paths: vec![entry.video_path],
        context_paths: Vec::new(),
        user_subtitles: Vec::new(),
    };
    super::pipeline::start_pipeline_core(app, state, input, Some(entry.id))
}
