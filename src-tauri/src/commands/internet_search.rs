//! دستورات «جستجو در اینترنت» — تولید پرس‌وجو از متادیتای واقعی و آماده‌سازی
//! Chrome بدون ارسال خودکار جست‌وجو.

use tauri::State;

use crate::state::AppState;

/// پرس‌وجوی پیشنهادی برای یک ویدیو — فقط خواندن؛ هیچ مرورگری باز نمی‌شود.
#[tauri::command]
pub fn internet_search_query(
    state: State<'_, AppState>,
    video_path: String,
) -> Result<String, String> {
    let entry = crate::commands::media::get_entry(&state, &video_path)
        .ok_or_else(|| "این ویدیو در کتابخانه نیست — ابتدا پوشه را اسکن کنید.".to_string())?;
    Ok(crate::internet_search::build_query(&entry))
}

/// باز کردن صفحهٔ محلی جست‌وجو در یک پنجرهٔ تازهٔ Chrome — پرس‌وجو از قبل
/// پر و قابل‌ویرایش است و فقط با Enter/دکمهٔ کاربر ارسال می‌شود.
#[tauri::command]
pub fn open_internet_search(
    state: State<'_, AppState>,
    video_path: String,
) -> Result<crate::internet_search::InternetSearchOutcome, String> {
    let entry = crate::commands::media::get_entry(&state, &video_path)
        .ok_or_else(|| "این ویدیو در کتابخانه نیست — ابتدا پوشه را اسکن کنید.".to_string())?;
    let query = crate::internet_search::build_query(&entry);
    crate::logging::info(
        "pipeline",
        &format!(
            "آماده‌سازی جست‌وجوی اینترنتی برای {} — پرس‌وجو: {}",
            entry.file_name, query
        ),
    );
    crate::internet_search::launch_chrome_with_query(&query)
}
