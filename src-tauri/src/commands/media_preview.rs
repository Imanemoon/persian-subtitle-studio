//! دستورات پیش‌نمایش ویدیو/زیرنویس داخلی — لایهٔ نازک Tauri.

use std::path::PathBuf;

use tauri::{AppHandle, State};

use crate::media_preview::{self, PreviewMediaInfo};
use crate::settings::SubtitleAppearance;
use crate::state::AppState;
use crate::subtitle::appearance::{self, AppearanceTools, SubtitlePreviewAss};
use crate::subtitle::fonts::{self, BundledFontStatus};

/// آماده‌سازی پیش‌نمایش ویدیو با توکن محدود — فقط برای ویدیوهای کتابخانه.
#[tauri::command]
pub async fn prepare_preview_media(
    state: State<'_, AppState>,
    video_path: String,
) -> Result<PreviewMediaInfo, String> {
    let requested = video_path.trim().to_string();
    let entry = crate::commands::media::get_entry(&state, &requested)
        .ok_or_else(|| "این ویدیو در کتابخانه نیست — ابتدا پوشه را اسکن کنید.".to_string())?;
    let video = PathBuf::from(entry.path);
    let ffmpeg = crate::commands::media::resolve_tool(&state, "ffmpeg").ok();
    let ffprobe = crate::commands::media::resolve_tool(&state, "ffprobe").ok();
    tauri::async_runtime::spawn_blocking(move || {
        media_preview::prepare_preview_media(&video, ffmpeg.as_deref(), ffprobe.as_deref())
    })
    .await
    .map_err(|error| format!("خطای Thread پیش‌نمایش ویدیو: {error}"))?
}

/// آزادسازی توکن پیش‌نمایش و حذف فایل‌های موقت آن — idempotent.
#[tauri::command]
pub fn release_preview_media(token: String) -> bool {
    media_preview::release_preview_media(&token)
}

/// ساخت ASS پیش‌نمایش از همان منبع/مولد خروجی استایل‌دار (SRT/ASS اصلی دست‌نخورده).
#[tauri::command]
pub async fn build_subtitle_preview_ass(
    state: State<'_, AppState>,
    video_path: String,
    subtitle_path: Option<String>,
    appearance: SubtitleAppearance,
) -> Result<SubtitlePreviewAss, String> {
    let requested = video_path.trim().to_string();
    let entry = crate::commands::media::get_entry(&state, &requested)
        .ok_or_else(|| "این ویدیو در کتابخانه نیست — ابتدا پوشه را اسکن کنید.".to_string())?;
    let video = PathBuf::from(entry.path);
    let hint = subtitle_path
        .map(|path| path.trim().to_string())
        .filter(|path| !path.is_empty())
        .map(PathBuf::from);
    let tools = AppearanceTools {
        ffmpeg: crate::commands::media::resolve_tool(&state, "ffmpeg").ok(),
        ffprobe: crate::commands::media::resolve_tool(&state, "ffprobe").ok(),
    };
    tauri::async_runtime::spawn_blocking(move || {
        let cancel = std::sync::atomic::AtomicBool::new(false);
        appearance::build_preview_ass(&video, hint.as_deref(), &appearance, &tools, &cancel)
    })
    .await
    .map_err(|error| format!("خطای Thread ساخت پیش‌نمایش زیرنویس: {error}"))?
}

/// وضعیت واقعی فونت‌های همراه و نصب کاربر جاری (برای نمایش در UI).
#[tauri::command]
pub async fn bundled_subtitle_fonts(app: AppHandle) -> Vec<BundledFontStatus> {
    tauri::async_runtime::spawn_blocking(move || fonts::bundled_font_status_for_app(&app))
        .await
        .unwrap_or_default()
}

/// توکن محلی فونت نصب‌شده روی ویندوز برای JASSUB (فقط خانواده‌های اسکن‌شده).
#[tauri::command]
pub fn preview_font_token(family: String) -> Result<Option<String>, String> {
    Ok(media_preview::preview_font_token_for_family(&family))
}
