//! نام‌گذاری خروجی‌ها — قرارداد ثابت و بدون پیکربندی.
//!
//! بازخورد محصول: کاربر قالب نام انتخاب نمی‌کند. خروجی sidecar سینک‌شده
//! همیشه **هم‌نام دقیق خود ویدیو** است: `Episode.mkv` → `Episode.srt`.
//! - پسوند `.srt` ساده خروجی نهایی است؛ نام‌های قدیمی `.fa.synced.srt` و
//!   `.fa.srt` هنوز برای سازگاری با کتابخانه‌های قبلی شناسایی می‌شوند.
//! - خروجی فقط رشتهٔ نام است — همیشه زیر پوشهٔ خود ویدیو join می‌شود، پس
//!   path traversal ساختاری ناممکن است.
//! - تعارض با فایل موجود از مسیر no-overwrite موجود (`place_subtitle` با
//!   `create_new`) حل می‌شود — نام‌گذاری هرگز بازنویسی نمی‌کند.

use std::path::Path;

/// پسوند نهایی sidecar سینک‌شده: دقیقاً هم‌نام ویدیو با `.srt`.
pub const SYNCED_SIDECAR_SUFFIX: &str = ".srt";

/// پسوند قدیمی sidecar سینک‌شده — فقط برای شناسایی فایل‌های موجود.
pub const LEGACY_SYNCED_SIDECAR_SUFFIX: &str = ".fa.synced.srt";

/// مسیر نهایی sidecar سینک‌شده — هم‌نام دقیق ویدیو، داخل پوشهٔ خود ویدیو.
/// stem از نام فایل موجود روی فایل‌سیستم می‌آید؛ اگر عجیب‌تر از انتظار بود
/// (بدون stem قابل‌خواندن) fallback قطعی به «subtitle» می‌رود، هرگز مسیر
/// پوچ یا شکسته ساخته نمی‌شود.
pub fn synced_sidecar_target(video: &Path) -> std::path::PathBuf {
    let parent = video.parent().unwrap_or_else(|| Path::new("."));
    let stem = video
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "subtitle".into());
    parent.join(format!("{stem}{SYNCED_SIDECAR_SUFFIX}"))
}

/// آیا این مسیر خروجی سینک‌شدهٔ همین ویدیو است (قرارداد جدید یا نام‌های قدیمی)؟
/// مقایسه روی نام فایل است؛ caller باید اطمینان داشته باشد مسیر در پوشهٔ
/// همان ویدیو و از فهرست sidecarهای معتبر است.
pub fn is_synced_sidecar_path(video: &Path, candidate: &Path) -> bool {
    let Some(candidate_name) = candidate.file_name().map(|name| name.to_string_lossy()) else {
        return false;
    };
    let candidate_lower = candidate_name.to_lowercase();
    if let Some(target_name) = synced_sidecar_target(video).file_name() {
        if candidate_lower == target_name.to_string_lossy().to_lowercase() {
            return true;
        }
    }
    // سازگاری با خروجی نسخه‌های قبلی: `<stem>.fa.synced.srt`
    candidate_lower.contains(".fa.synced.") || candidate_lower.ends_with(".fa.synced.srt")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_is_video_name_with_srt_suffix_in_same_dir() {
        let video = std::path::PathBuf::from("D:/Media/Season 01/Show.S01E05.1080p.mkv");
        let target = synced_sidecar_target(&video);
        assert_eq!(
            target,
            std::path::PathBuf::from("D:/Media/Season 01/Show.S01E05.1080p.srt")
        );
        assert!(
            target.parent() == video.parent(),
            "خروجی داخل همان پوشه است"
        );
        assert!(target.to_string_lossy().ends_with(SYNCED_SIDECAR_SUFFIX));
        assert!(is_synced_sidecar_path(&video, &target));
    }

    #[test]
    fn persian_and_spaces_stay_untouched() {
        let video = std::path::PathBuf::from("D:/Media/قسمت اول.mkv");
        let target = synced_sidecar_target(&video);
        assert_eq!(
            target.file_name().unwrap().to_string_lossy(),
            "قسمت اول.srt"
        );
    }

    #[test]
    fn no_stem_falls_back_to_subtitle() {
        // مسیر عجیب/بدون stem — خروجی قطعی، نه شکسته
        let target = synced_sidecar_target(Path::new(""));
        assert_eq!(
            target.file_name().unwrap().to_string_lossy(),
            "subtitle.srt"
        );
    }

    #[test]
    fn legacy_synced_names_are_still_recognized_but_plain_fa_is_not_synced() {
        let video = std::path::PathBuf::from("D:/Media/Episode.mkv");
        assert!(is_synced_sidecar_path(
            &video,
            Path::new("D:/Media/Episode.fa.synced.srt")
        ));
        assert!(!is_synced_sidecar_path(
            &video,
            Path::new("D:/Media/Episode.fa.srt")
        ));
        assert!(!is_synced_sidecar_path(
            &video,
            Path::new("D:/Media/Other.srt")
        ));
    }
}
