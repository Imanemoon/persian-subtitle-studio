//! نام‌گذاری خروجی‌ها — قرارداد ثابت و بدون پیکربندی.
//!
//! بازخورد محصول: کاربر قالب نام انتخاب نمی‌کند. خروجی sidecar سینک‌شده
//! همیشه **هم‌نام خود ویدیو** است با پسوند قراردادی `.fa.synced.srt`:
//! - پسوند قراردادی هرگز عوض نمی‌شود تا تشخیص فارسی/سینک‌شده در اجراهای
//!   بعدی (`inspect_persian_sidecars` و plan هاردساب) کار کند.
//! - خروجی فقط رشتهٔ نام است — همیشه زیر پوشهٔ خود ویدیو join می‌شود، پس
//!   path traversal ساختاری ناممکن است.
//! - تعارض با فایل موجود از مسیر no-overwrite موجود (`place_subtitle` با
//!   `create_new`) حل می‌شود — نام‌گذاری هرگز بازنویسی نمی‌کند.

use std::path::Path;

/// پسوند قراردادی sidecar سینک‌شدهٔ فارسی.
pub const SYNCED_SIDECAR_SUFFIX: &str = ".fa.synced.srt";

/// مسیر نهایی sidecar سینک‌شده — همیشه هم‌نام ویدیو، داخل پوشهٔ خود ویدیو.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_is_video_name_with_contract_suffix_in_same_dir() {
        let video = std::path::PathBuf::from("D:/Media/Season 01/Show.S01E05.1080p.mkv");
        let target = synced_sidecar_target(&video);
        assert_eq!(
            target,
            std::path::PathBuf::from("D:/Media/Season 01/Show.S01E05.1080p.fa.synced.srt")
        );
        assert!(
            target.parent() == video.parent(),
            "خروجی داخل همان پوشه است"
        );
        assert!(target.to_string_lossy().ends_with(SYNCED_SIDECAR_SUFFIX));
    }

    #[test]
    fn persian_and_spaces_stay_untouched() {
        let video = std::path::PathBuf::from("D:/Media/قسمت اول.mkv");
        let target = synced_sidecar_target(&video);
        assert_eq!(
            target.file_name().unwrap().to_string_lossy(),
            "قسمت اول.fa.synced.srt"
        );
    }

    #[test]
    fn no_stem_falls_back_to_subtitle() {
        // مسیر عجیب/بدون stem — خروجی قطعی، نه شکسته
        let target = synced_sidecar_target(Path::new(""));
        assert_eq!(
            target.file_name().unwrap().to_string_lossy(),
            "subtitle.fa.synced.srt"
        );
    }
}
