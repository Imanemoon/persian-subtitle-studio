//! اتصال مستقیم زیرنویس‌های واردشده (فایل/پوشه/ZIP) به ویدیوهای انتخاب‌شده.
//!
//! برخلاف `start_pipeline`، این مسیر هیچ probe، تحلیل، تشخیص هاردساب یا
//! سینک اضافه‌ای اجرا نمی‌کند؛ فقط منبع‌ها را امن استخراج/اعتبارسنجی می‌کند،
//! با نام قسمت/فیلم تطبیق می‌دهد و در نبود ابهام `<stem>.srt` را کنار ویدیو
//! با no-overwrite جانمایی می‌کند.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use tauri::{AppHandle, Emitter, Manager};

use crate::state::{acquire_batch_op, AppState};
use crate::subtitle_import::{
    attach_imported_subtitles as attach_core, SubtitleImportResult, SubtitleImportStatus,
};

#[tauri::command]
pub async fn attach_imported_subtitles(
    app: AppHandle,
    video_paths: Vec<String>,
    sources: Vec<String>,
    selected_source: Option<String>,
) -> Result<SubtitleImportResult, String> {
    let targets: Vec<String> = video_paths
        .into_iter()
        .map(|path| path.trim().to_string())
        .filter(|path| !path.is_empty())
        .collect();
    if targets.is_empty() {
        return Err("هیچ ویدیویی برای اتصال زیرنویس انتخاب نشده است.".into());
    }
    if sources.is_empty() {
        return Err("هیچ فایل، پوشه یا ZIP زیرنویسی انتخاب نشده است.".into());
    }

    let app_for_worker = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = app_for_worker.state::<AppState>();
        let guard = acquire_batch_op(&state.ops)?;
        let cancel = AtomicBool::new(false);
        let mut entries = Vec::with_capacity(targets.len());
        for path in &targets {
            let entry = crate::commands::media::get_entry(&state, path).ok_or_else(|| {
                format!(
                    "ویدیوی «{}» در کتابخانه پیدا نشد؛ ابتدا اسکن یا پردازش را کامل کنید.",
                    Path::new(path)
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.clone())
                )
            })?;
            if !Path::new(path).is_file() {
                return Err(format!("فایل ویدیو «{path}» روی دیسک موجود نیست."));
            }
            entries.push(entry);
        }

        let started = std::time::Instant::now();
        let result = attach_core(&entries, &sources, selected_source.as_deref(), &cancel)?;
        let attached = result
            .items
            .iter()
            .filter(|item| item.status == SubtitleImportStatus::Attached)
            .count();
        let ambiguous = result
            .items
            .iter()
            .filter(|item| item.status == SubtitleImportStatus::Ambiguous)
            .count();
        crate::logging::info(
            "subtitle-import",
            &format!(
                "نتیجهٔ اتصال مستقیم زیرنویس: {} هدف، {} متصل، {} مبهم، {} دیگر ({}ms)",
                result.items.len(),
                attached,
                ambiguous,
                result.items.len().saturating_sub(attached + ambiguous),
                started.elapsed().as_millis()
            ),
        );

        for item in &result.items {
            if item.status != SubtitleImportStatus::Attached {
                continue;
            }
            let Some(mut entry) = crate::commands::media::get_entry(&state, &item.video_path)
            else {
                continue;
            };
            let dir = Path::new(&entry.parent_dir);
            let stem = Path::new(&entry.file_name)
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default();
            if dir.is_dir() && !stem.is_empty() {
                entry.sibling_subtitles = crate::scanner::scan_sibling_subtitles(dir, &stem);
                crate::commands::media::apply_entry(&state, entry.clone());
                let _ = app_for_worker.emit("library:entry", &entry);
            }
        }
        drop(guard);
        Ok(result)
    })
    .await
    .map_err(|error| format!("خطای Thread اتصال زیرنویس: {error}"))?
}
