//! دستورات ظاهر زیرنویس: فونت‌های نصب‌شده، ذخیرهٔ پیش‌فرض و اعمال امن.

use std::path::PathBuf;
use std::sync::PoisonError;

use tauri::{AppHandle, Manager, State};

use crate::settings::{validate_subtitle_appearance, SubtitleAppearance};
use crate::state::{acquire_batch_op, AppPaths, AppState};
use crate::subtitle::appearance::{self, AppearanceApplyResult, AppearanceTools};

/// فهرست خانواده‌های فونت نصب‌شده روی ویندوز — برای انتخابگر فونت ویرایشگر.
#[tauri::command]
pub async fn list_subtitle_fonts(app: AppHandle) -> Vec<String> {
    use tauri::Manager;
    let resource_dir = app.path().resource_dir().ok();
    let source_dir = crate::subtitle::fonts::find_bundled_fonts_dir(resource_dir.as_deref());
    tauri::async_runtime::spawn_blocking(move || {
        crate::subtitle::fonts::available_font_families_with_bundled(source_dir.as_deref())
    })
    .await
    .unwrap_or_default()
}

/// ذخیرهٔ ظاهر پیش‌فرض در همان settings.json (یا override کاربر) بدون دست‌زدن
/// به سایر تنظیمات؛ `update_check` و بخش‌های دیگر از وضعیت فعلی حفظ می‌شوند.
#[tauri::command]
pub fn save_subtitle_appearance(
    app: AppHandle,
    state: State<'_, AppState>,
    appearance: SubtitleAppearance,
) -> Result<SubtitleAppearance, String> {
    validate_subtitle_appearance(&appearance)?;
    let mut clean = appearance;
    clean.sanitized_in_place();
    let mut settings = state
        .settings
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    settings.subtitle_appearance = clean.clone();
    let paths = app.state::<AppPaths>();
    crate::settings::save(&paths.config_dir, &settings)?;
    *state
        .settings
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = settings;
    crate::logging::info("settings", "ظاهر پیش‌فرض زیرنویس ذخیره شد");
    Ok(clean)
}

/// اعمال ظاهر روی ویدیوهای انتخاب‌شده — خروجی ASS جدا یا MKV جدید؛ هیچ فایل
/// موجودی بازنویسی نمی‌شود و خطای هر آیتم جداگانه گزارش می‌شود.
#[tauri::command]
pub async fn apply_subtitle_appearance(
    app: AppHandle,
    video_paths: Vec<String>,
    appearance: SubtitleAppearance,
) -> Result<AppearanceApplyResult, String> {
    validate_subtitle_appearance(&appearance)?;
    let mut clean = appearance;
    clean.sanitized_in_place();
    let targets: Vec<PathBuf> = video_paths
        .into_iter()
        .map(|path| path.trim().to_string())
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .collect();
    if targets.is_empty() {
        return Err("هیچ ویدیویی برای اعمال ظاهر انتخاب نشده است.".into());
    }
    let app_for_worker = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = app_for_worker.state::<AppState>();
        let guard = acquire_batch_op(&state.ops)?;
        let tools = AppearanceTools {
            ffmpeg: crate::commands::media::resolve_tool(&state, "ffmpeg").ok(),
            ffprobe: crate::commands::media::resolve_tool(&state, "ffprobe").ok(),
        };
        let cancel = guard.cancel.clone();
        let result = appearance::apply_to_videos(&targets, &clean, &tools, cancel.as_ref());
        drop(guard);
        let applied = result
            .items
            .iter()
            .filter(|item| {
                matches!(
                    item.status,
                    appearance::AppearanceApplyStatus::AssSidecar
                        | appearance::AppearanceApplyStatus::StyledVideo
                )
            })
            .count();
        crate::logging::info(
            "subtitle-appearance",
            &format!(
                "اعمال ظاهر زیرنویس: {} هدف، {} خروجی ساخته شد، {} رد/ناموفق",
                result.items.len(),
                applied,
                result.items.len().saturating_sub(applied)
            ),
        );
        Ok(result)
    })
    .await
    .map_err(|error| format!("خطای Thread اعمال ظاهر زیرنویس: {error}"))?
}
