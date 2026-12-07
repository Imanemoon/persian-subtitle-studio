//! دستورات اسکن و دسترسی به کتابخانه.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::archive::listing::is_link_or_reparse;
use crate::models::{ScanProgress, ScanSummary, VideoEntry};
use crate::scanner;
use crate::scanner::naming::is_video_file;
use crate::state::{acquire_scan_op, request_scan_cancel, AppState};

#[tauri::command]
pub fn start_scan(app: AppHandle, state: State<'_, AppState>, root: String) -> Result<(), String> {
    // admission اتمیک — تعارض با اسکن دیگر، عملیات گروهی و عملیات تکی‌ها
    // زیر همان قفل Registry رد می‌شود. گارد RAII است: هر Err بعدی (اعتبارسنجی
    // مسیر/مستثناها) با Drop فوری گارد، رزرو را آزاد می‌کند.
    let scan_guard = acquire_scan_op(&state.ops)?;

    let root_path = PathBuf::from(root.trim().trim_matches('"'));
    if root_path.as_os_str().is_empty() || !root_path.is_dir() {
        return Err("مسیر انتخاب‌شده یک پوشه معتبر نیست.".into());
    }

    crate::logging::info("scan", &format!("شروع اسکن: {}", root_path.display()));

    let app2 = app.clone();
    std::thread::spawn(move || {
        let mut last_emit = Instant::now() - Duration::from_millis(500);
        let mut throttle = |p: ScanProgress| {
            if last_emit.elapsed() >= Duration::from_millis(200) {
                last_emit = Instant::now();
                let _ = app2.emit("scan:progress", &p);
            }
        };

        let st = app2.state::<AppState>();
        // پرچم لغو مخصوص همین نسل اسکن — از گارد رزرو می‌آید
        let out = scanner::scan_folder(&root_path, &scan_guard.cancel, &mut throttle);

        {
            let mut lib = st.library.lock().unwrap();
            *lib = out.entries;
            *st.last_scan.lock().unwrap() = Some(out.summary.clone());
        }
        // پایان عمر رزرو: رزرو همین‌جا آزاد می‌شود تا رویداد scan:done به UI برسد
        // و شروع اسکن جدید بلافاصله ممکن باشد.
        drop(scan_guard);

        if out.summary.cancelled {
            crate::logging::warn(
                "scan",
                &format!(
                    "اسکن لغو شد — {} ویدیو تا این لحظه در {} ms",
                    out.summary.video_count, out.summary.duration_ms
                ),
            );
        } else {
            crate::logging::info(
                "scan",
                &format!(
                    "اسکن کامل شد: {} ویدیو، {} پوشه، {} ms",
                    out.summary.video_count, out.summary.dirs_scanned, out.summary.duration_ms
                ),
            );
        }
        for w in out.warnings.iter().take(20) {
            crate::logging::warn("scan", w);
        }

        let _ = app2.emit("scan:done", &out.summary);
    });

    Ok(())
}

/// یک مسیر رهاشدهٔ ردشده — مسیر ورودی + دلیل انسانی.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DroppedPathIssue {
    pub path: String,
    pub reason: String,
}

/// تفکیک مسیرهای رهاشده در پنجره — فقط خواندن متادیتا، بدون هیچ تغییر روی دیسک.
/// فایل‌های ویدیویی مستقیم و پوشه‌ها جدا برمی‌گردند تا فرانت مسیرهای موجود
/// (پیک/اسکن پوشه) را دوباره استفاده کند؛ اعتبارسنجی نهایی همچنان در Scanner
/// و pipeline انجام می‌شود.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DroppedPaths {
    pub videos: Vec<String>,
    pub folders: Vec<String>,
    pub rejected: Vec<DroppedPathIssue>,
}

#[tauri::command]
pub fn classify_dropped_paths(paths: Vec<String>) -> DroppedPaths {
    let mut out = DroppedPaths::default();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();

    for raw in paths {
        let text = raw.trim().trim_matches('"');
        if text.is_empty() {
            out.rejected.push(DroppedPathIssue {
                path: raw,
                reason: "مسیر خالی است".into(),
            });
            continue;
        }
        let key = dropped_path_key(text);
        if !seen.insert(key) {
            out.rejected.push(DroppedPathIssue {
                path: text.to_string(),
                reason: "این مورد تکراری است".into(),
            });
            continue;
        }

        let path = Path::new(text);
        match classify_dropped_path(path) {
            Ok(kind) => match kind {
                DroppedKind::Video => out.videos.push(text.to_string()),
                DroppedKind::Folder => out.folders.push(text.to_string()),
            },
            Err(reason) => out.rejected.push(DroppedPathIssue {
                path: text.to_string(),
                reason: reason.into(),
            }),
        }
    }
    out
}

enum DroppedKind {
    Video,
    Folder,
}

/// اعتبارسنجی حداقلیِ فقط-خواندنی — Scanner/pipeline همچنان مرجع نهایی‌اند.
fn classify_dropped_path(path: &Path) -> Result<DroppedKind, &'static str> {
    if !path.is_absolute() {
        return Err("مسیر مطلق نیست");
    }
    let meta = std::fs::symlink_metadata(path).map_err(|_| "این مورد روی دیسک پیدا نشد")?;
    if is_link_or_reparse(&meta) {
        return Err("پیوند نمادین یا Reparse Point پذیرفته نمی‌شود");
    }
    if meta.is_dir() {
        return Ok(DroppedKind::Folder);
    }
    if !meta.is_file() {
        return Err("این مورد فایل یا پوشهٔ معتبر نیست");
    }
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    if !is_video_file(&name) {
        return Err("فرمت ویدیویی پشتیبانی نمی‌شود");
    }
    Ok(DroppedKind::Video)
}

/// کلید مقایسهٔ مسیر برای حذف تکراری‌ها — ویندوز به بزرگی/کوچکی و جداکننده حساس نیست.
fn dropped_path_key(text: &str) -> String {
    if cfg!(windows) {
        text.replace('/', "\\").to_lowercase()
    } else {
        text.to_string()
    }
}

#[tauri::command]
pub fn stop_scan(state: State<'_, AppState>) -> bool {
    // اتمیک زیر قفل Registry: چک رزرو فعال + ست پرچمِ «همان نسل» یکجا.
    // بدون اسکن فعال → false و هیچ پرچمی ست نمی‌شود؛ هر نسل اسکن پرچم تازه
    // دارد، پس درخواست قدیمی هرگز اسکن بعدی را لغو نمی‌کند.
    match request_scan_cancel(&state.ops) {
        Ok(was_scanning) => {
            if was_scanning {
                crate::logging::info("scan", "درخواست توقف اسکن ثبت شد");
            }
            was_scanning
        }
        Err(err) => {
            crate::logging::warn("scan", &format!("درخواست توقف اسکن ناموفق بود: {err}"));
            false
        }
    }
}

#[tauri::command]
pub fn get_library(state: State<'_, AppState>) -> Vec<VideoEntry> {
    state.library.lock().unwrap().clone()
}

#[tauri::command]
pub fn get_last_scan(state: State<'_, AppState>) -> Option<ScanSummary> {
    state.last_scan.lock().unwrap().clone()
}

#[tauri::command]
pub fn is_scanning(state: State<'_, AppState>) -> bool {
    // از Registry می‌خواند — منبع حقیقت یکتا برای وضعیت اسکن
    // قفل مسموم: وضعیت نامشخص → false (بدون panic در مرز command)
    crate::state::is_scan_active(&state.ops).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "subsync-drop-test-{tag}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn separates_video_folders_and_rejects_unsupported_without_duplicates() {
        let root = temp_dir("classify");
        let folder = root.join("Series");
        std::fs::create_dir_all(&folder).unwrap();
        let video = root.join("Episode.mkv");
        let text = root.join("notes.txt");
        std::fs::write(&video, b"").unwrap();
        std::fs::write(&text, b"").unwrap();
        let missing = root.join("missing.mp4");

        let out = classify_dropped_paths(vec![
            video.to_string_lossy().into_owned(),
            video.to_string_lossy().replace('/', "\\"),
            folder.to_string_lossy().into_owned(),
            text.to_string_lossy().into_owned(),
            missing.to_string_lossy().into_owned(),
            "   ".into(),
        ]);

        assert_eq!(out.videos.len(), 1, "{out:?}");
        assert_eq!(out.folders.len(), 1, "{out:?}");
        assert_eq!(out.rejected.len(), 4, "{out:?}");
        assert!(out
            .rejected
            .iter()
            .any(|issue| issue.reason.contains("تکراری")));
        assert!(out
            .rejected
            .iter()
            .any(|issue| issue.reason.contains("پشتیبانی نمی‌شود")));
        assert!(out
            .rejected
            .iter()
            .any(|issue| issue.reason.contains("پیدا نشد")));
        assert!(out
            .rejected
            .iter()
            .any(|issue| issue.reason.contains("مسیر خالی")));

        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn supported_extension_is_case_insensitive() {
        let root = temp_dir("case");
        let video = root.join("MOVIE.MP4");
        std::fs::write(&video, b"").unwrap();
        let out = classify_dropped_paths(vec![video.to_string_lossy().into_owned()]);
        assert_eq!(out.videos.len(), 1, "{out:?}");
        std::fs::remove_dir_all(&root).ok();
    }
}
