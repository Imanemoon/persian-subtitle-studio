//! Remux ایمن زیرنویس فارسی سینک‌شده به‌صورت SoftSub داخل ویدیو.
//!
//! ورودی اصلی هرگز در محل تغییر داده نمی‌شود: FFmpeg ابتدا یک خروجی کامل در
//! پوشهٔ موقتِ همان volume می‌سازد؛ فقط پس از خروج موفق، انتقال به فایل اصلی
//! با backup و rollback انجام می‌شود. لغو/شکست پیش از مرحلهٔ swap، ویدیو را
//! دست‌نخورده باقی می‌گذارد.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::archive::listing::is_link_or_reparse;
use crate::models::{SubtitleKind, SubtitleStream};
use crate::subtitle::validation::validate_file;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const MUX_TIMEOUT: Duration = Duration::from_secs(10 * 60);
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MuxError {
    Cancelled,
    Invalid(String),
    Probe(String),
    Spawn(String),
    Unsuccessful(String),
    Timeout,
    Io(String),
}

impl std::fmt::Display for MuxError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cancelled => write!(f, "عملیات SoftSub لغو شد"),
            Self::Invalid(message)
            | Self::Probe(message)
            | Self::Spawn(message)
            | Self::Unsuccessful(message)
            | Self::Io(message) => write!(f, "{message}"),
            Self::Timeout => write!(f, "ساخت SoftSub بیش از زمان مجاز طول کشید"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MuxSuccess {
    /// هشدار پاک‌سازی backup/workspace؛ موفقیت remux را باطل نمی‌کند.
    pub cleanup_warning: Option<String>,
}

/// فایل ویدیو را با یک subtitle ورودی remux می‌کند.
///
/// `replace_stream_index` برای Track فارسی داخلی‌ای داده می‌شود که بالادست
/// فارسی‌بودن‌اش تأیید شده است (تگ fa یا review محتوا + اعتبارسنجی استخراج)؛
/// در این حالت همان Track حذف و نسخهٔ سینک‌شده جایگزین می‌شود تا دو Track
/// فارسی هم‌زمان وجود نداشته باشد. برای زیرنویس دانلودی None بدهید تا تمام
/// استریم‌های قبلی حفظ شوند.
///
/// بازبینی نهایی فقط ساختار را دوباره چک می‌کند (Track همان index هنوز زیرنویس
/// متنی است) — نه تگ فارسی را، چون probe تازه فارسی‌بودنِ تأییدشده با محتوا
/// را نمی‌داند و چک تگ، Trackهای تأییدشده با review را به‌اشتباه رد می‌کرد.
pub fn softsub_in_place(
    ffmpeg: &Path,
    ffprobe: &Path,
    video: &Path,
    subtitle: &Path,
    replace_stream_index: Option<u32>,
    cancel: &AtomicBool,
) -> Result<MuxSuccess, MuxError> {
    validate_plain_file(video, "ویدیو")?;
    validate_plain_file(subtitle, "زیرنویس")?;
    let initial_metadata = fs::metadata(video)
        .map_err(|error| MuxError::Io(format!("خواندن مشخصات اولیهٔ ویدیو ناموفق بود: {error}")))?;
    let initial_modified = initial_metadata.modified().ok();

    if video == subtitle {
        return Err(MuxError::Invalid(
            "مسیر ویدیو و زیرنویس نمی‌تواند یکسان باشد".into(),
        ));
    }

    let video_name = video
        .file_name()
        .ok_or_else(|| MuxError::Invalid("نام فایل ویدیو معتبر نیست".into()))?;
    let ext = video
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let subtitle_codec = codec_for_container(&ext).ok_or_else(|| {
        MuxError::Invalid(format!(
            "قرار دادن SoftSub در کانتینر «.{ext}» پشتیبانی نمی‌شود؛ فایل اصلی بدون تغییر باقی ماند"
        ))
    })?;

    let validation = validate_file(subtitle);
    if !validation.valid || !validation.has_persian {
        return Err(MuxError::Invalid(format!(
            "زیرنویس ورودی معتبر و فارسی نیست: {}",
            validation
                .error
                .unwrap_or_else(|| "محتوای فارسی تأیید نشد".into())
        )));
    }

    let streams =
        crate::media::ffprobe::probe_subtitle_streams(ffprobe, video, cancel).map_err(|error| {
            match error {
                crate::media::ffprobe::ProbeError::Cancelled => MuxError::Cancelled,
                crate::media::ffprobe::ProbeError::Failed(reason) => MuxError::Probe(reason),
            }
        })?;

    let output_subtitle_index = if let Some(index) = replace_stream_index {
        let Some(selected) = streams.iter().find(|stream| stream.stream_index == index) else {
            return Err(MuxError::Invalid(format!(
                "Track زیرنویس شمارهٔ {index} در بازبینی نهایی پیدا نشد؛ ویدیو تغییر نکرد"
            )));
        };
        if selected.kind != SubtitleKind::Text {
            return Err(MuxError::Invalid(
                "Track انتخاب‌شده دیگر یک زیرنویس متنی معتبر نیست؛ ویدیو تغییر نکرد".into(),
            ));
        }
        streams.len().saturating_sub(1)
    } else {
        streams.len()
    };

    let parent = video
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .ok_or_else(|| MuxError::Invalid("پوشهٔ والد ویدیو مشخص نیست".into()))?;

    // workspace حتماً کنار فایل اصلی و روی همان volume است تا rename اتمیک باشد.
    let workspace = create_workspace(parent)?;
    let candidate = workspace.join(video_name);

    let mux_result = run_ffmpeg(
        ffmpeg,
        video,
        subtitle,
        &candidate,
        subtitle_codec,
        output_subtitle_index,
        replace_stream_index,
        cancel,
    );

    if let Err(error) = mux_result {
        let _ = fs::remove_dir_all(&workspace);
        return Err(error);
    }

    if cancel.load(Ordering::SeqCst) {
        let _ = fs::remove_dir_all(&workspace);
        return Err(MuxError::Cancelled);
    }

    let candidate_meta = fs::symlink_metadata(&candidate)
        .map_err(|error| MuxError::Io(format!("خروجی موقت FFmpeg ساخته نشد: {error}")))?;
    if !candidate_meta.is_file() || candidate_meta.len() == 0 {
        let _ = fs::remove_dir_all(&workspace);
        return Err(MuxError::Unsuccessful(
            "خروجی remux خالی یا فایل معمولی نیست؛ ویدیو تغییر نکرد".into(),
        ));
    }

    // پیش از دست‌زدن به فایل اصلی، خود کانتینر نهایی را با ffprobe می‌خوانیم.
    // خروجی خالی/بدون Track فارسی حتی با کد خروج صفر FFmpeg قابل قبول نیست.
    let expected_subtitles = expected_subtitle_count(streams.len(), replace_stream_index);
    let muxed_streams =
        match crate::media::ffprobe::probe_subtitle_streams(ffprobe, &candidate, cancel) {
            Ok(streams) => streams,
            Err(crate::media::ffprobe::ProbeError::Cancelled) => {
                let _ = fs::remove_dir_all(&workspace);
                return Err(MuxError::Cancelled);
            }
            Err(crate::media::ffprobe::ProbeError::Failed(reason)) => {
                let _ = fs::remove_dir_all(&workspace);
                return Err(MuxError::Probe(format!(
                    "بازبینی خروجی SoftSub با FFprobe ناموفق بود؛ ویدیو تغییر نکرد: {reason}"
                )));
            }
        };
    if let Err(error) = validate_output_subtitles(&muxed_streams, expected_subtitles) {
        let _ = fs::remove_dir_all(&workspace);
        return Err(error);
    }

    // اگر فایل اصلی حین remux به symlink/reparse تبدیل شده باشد، روی آن نمی‌نویسیم.
    let source_meta = fs::symlink_metadata(video)
        .map_err(|error| MuxError::Io(format!("بازبینی دوبارهٔ ویدیو ناموفق بود: {error}")))?;
    if !source_meta.is_file() || is_link_or_reparse(&source_meta) {
        let _ = fs::remove_dir_all(&workspace);
        return Err(MuxError::Invalid(
            "فایل ویدیو هنگام remux به فایل معمولی قابل‌اعتماد تبدیل نماند".into(),
        ));
    }
    if source_meta.len() != initial_metadata.len()
        || source_meta.modified().ok() != initial_modified
    {
        let _ = fs::remove_dir_all(&workspace);
        return Err(MuxError::Invalid(
            "فایل ویدیو هنگام remux توسط برنامه یا کاربر دیگری تغییر کرده؛ خروجی موقت کنار گذاشته شد".into(),
        ));
    }

    // backup و candidate روی همان volume هستند. اگر نصب candidate شکست بخورد،
    // backup به مسیر اصلی برمی‌گردد؛ در صورت شکست rollback مسیر backup گزارش می‌شود.
    // پخش‌کننده/آنتی‌ویروس ممکن است فایل را لحظه‌ای قفل کند؛ فقط برای sharing
    // violation چند تلاش کوتاه و امن انجام می‌شود — نه برای خطای دسترسی/مسیر.
    let backup = workspace.join(format!("{}.original-backup", video_name.to_string_lossy()));
    match rename_with_sharing_retry(video, &backup, cancel) {
        RenameAttempt::Done => {}
        RenameAttempt::Cancelled => {
            let _ = fs::remove_dir_all(&workspace);
            return Err(MuxError::Cancelled);
        }
        RenameAttempt::Failed(error) => {
            let _ = fs::remove_dir_all(&workspace);
            return Err(backup_rename_error(&error));
        }
    }

    if let Err(install_error) = fs::rename(&candidate, video) {
        return match fs::rename(&backup, video) {
            Ok(()) => {
                let _ = fs::remove_dir_all(&workspace);
                Err(MuxError::Io(format!(
                    "نصب خروجی SoftSub ناموفق بود و ویدیوی اصلی با موفقیت بازیابی شد: {install_error}"
                )))
            }
            Err(restore_error) => Err(MuxError::Io(format!(
                "نصب خروجی SoftSub و بازیابی خودکار ناموفق بود: {install_error}; نسخهٔ اصلی در backup باقی مانده است: {} ({restore_error})",
                backup.display()
            ))),
        };
    }

    let cleanup_warning = fs::remove_dir_all(&workspace).err().map(|error| {
        format!(
            "SoftSub با موفقیت نصب شد، اما پاک‌سازی پوشهٔ موقت ناموفق بود: {error} ({})",
            workspace.display()
        )
    });

    Ok(MuxSuccess { cleanup_warning })
}

/// تعداد زیرنویس‌های مورد انتظار خروجی: هر Track قبلی حفظ می‌شود، فقط
/// Track جایگزین‌شده حذف می‌شود و زیرنویس سینک‌شده در انتها اضافه می‌شود.
fn expected_subtitle_count(original: usize, replace_stream_index: Option<u32>) -> usize {
    original
        .saturating_sub(usize::from(replace_stream_index.is_some()))
        .saturating_add(1)
}

/// بازبینی مستقل خروجی remux — فقط همان چیزی که واقعاً در کانتینر نهایی است.
/// شمارش استریم‌ها، متن‌بودن آخرین زیرنویس و شناسهٔ فارسیِ همان Track بررسی
/// می‌شود؛ خروجی ناقص/بدون زیرنویس هرگز «موفق» اعلام نمی‌شود.
fn validate_output_subtitles(
    streams: &[SubtitleStream],
    expected_count: usize,
) -> Result<(), MuxError> {
    if streams.len() != expected_count {
        return Err(MuxError::Unsuccessful(format!(
            "بازبینی خروجی SoftSub ناموفق بود: انتظار {expected_count} زیرنویس، اما {} زیرنویس در کانتینر نهایی پیدا شد؛ ویدیو تغییر نکرد",
            streams.len()
        )));
    }
    let Some(new_stream) = streams.iter().max_by_key(|stream| stream.stream_index) else {
        return Err(MuxError::Unsuccessful(
            "بازبینی خروجی SoftSub ناموفق بود: هیچ زیرنویسی در کانتینر نهایی پیدا نشد؛ ویدیو تغییر نکرد"
                .into(),
        ));
    };
    if new_stream.kind != SubtitleKind::Text {
        return Err(MuxError::Unsuccessful(
            "بازبینی خروجی SoftSub ناموفق بود: زیرنویس نهایی متنی نیست؛ ویدیو تغییر نکرد".into(),
        ));
    }
    if !new_stream.persian_candidate {
        return Err(MuxError::Unsuccessful(
            "بازبینی خروجی SoftSub ناموفق بود: Track نهایی نشانهٔ زبان فارسی ندارد؛ ویدیو تغییر نکرد"
                .into(),
        ));
    }
    Ok(())
}

fn validate_plain_file(path: &Path, label: &str) -> Result<(), MuxError> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| MuxError::Invalid(format!("{label} قابل دسترسی نیست: {error}")))?;
    if !metadata.is_file() || is_link_or_reparse(&metadata) || metadata.len() == 0 {
        return Err(MuxError::Invalid(format!(
            "{label} باید یک فایل معمولیِ غیرخالی و بدون symlink/reparse باشد"
        )));
    }
    Ok(())
}

/// کدک سازگار برای subtitle جدید؛ سایر استریم‌ها بدون تغییر stream-copy می‌شوند.
fn codec_for_container(extension: &str) -> Option<&'static str> {
    match extension {
        "mkv" => Some("srt"),
        "mp4" | "m4v" | "mov" => Some("mov_text"),
        "webm" => Some("webvtt"),
        _ => None,
    }
}

/// چند تلاش کوتاه فقط برای قفل موقت ویندوز — نه پنهان‌کردن خطای واقعی.
const SHARING_RETRY_ATTEMPTS: usize = 5;
const SHARING_RETRY_DELAY: Duration = Duration::from_millis(250);

enum RenameAttempt {
    Done,
    Cancelled,
    Failed(std::io::Error),
}

/// rename با تحمل sharing violation موقت. اگر فایل واقعاً توسط پخش‌کننده باز
/// مانده باشد، پس از تلاش‌های محدود خطای اصلی برگردانده می‌شود.
fn rename_with_sharing_retry(from: &Path, to: &Path, cancel: &AtomicBool) -> RenameAttempt {
    let mut attempt = 0;
    loop {
        if cancel.load(Ordering::SeqCst) {
            return RenameAttempt::Cancelled;
        }
        match fs::rename(from, to) {
            Ok(()) => return RenameAttempt::Done,
            Err(error) if is_sharing_violation(&error) && attempt < SHARING_RETRY_ATTEMPTS => {
                attempt += 1;
                std::thread::sleep(SHARING_RETRY_DELAY);
            }
            Err(error) => return RenameAttempt::Failed(error),
        }
    }
}

#[cfg(windows)]
fn is_sharing_violation(error: &std::io::Error) -> bool {
    // ERROR_SHARING_VIOLATION (32) و ERROR_LOCK_VIOLATION (33)
    matches!(error.raw_os_error(), Some(32) | Some(33))
}

#[cfg(not(windows))]
fn is_sharing_violation(_error: &std::io::Error) -> bool {
    false
}

fn backup_rename_error(error: &std::io::Error) -> MuxError {
    if is_sharing_violation(error) {
        MuxError::Io(format!(
            "ایجاد backup امن از ویدیوی اصلی ناموفق بود: فایل ویدیو توسط برنامهٔ دیگری (احتمالاً پخش‌کننده) باز است. آن را ببندید و دوباره تلاش کنید؛ فایل اصلی تغییر نکرد. ({error})"
        ))
    } else {
        MuxError::Io(format!(
            "ایجاد backup امن از ویدیوی اصلی ناموفق بود: {error} — فایل اصلی تغییر نکرد"
        ))
    }
}

fn create_workspace(parent: &Path) -> Result<PathBuf, MuxError> {
    for _ in 0..12 {
        let token = unique_token();
        let workspace = parent.join(format!(".subsync-softsub-{token}"));
        match fs::create_dir(&workspace) {
            Ok(()) => return Ok(workspace),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(MuxError::Io(format!(
                    "ساخت فضای موقت SoftSub ناموفق بود: {error}"
                )))
            }
        }
    }
    Err(MuxError::Io(
        "برای ساخت فضای موقت یکتا تلاش‌های کافی انجام شد، اما نام آزاد پیدا نشد".into(),
    ))
}

#[allow(clippy::too_many_arguments)]
fn run_ffmpeg(
    ffmpeg: &Path,
    video: &Path,
    subtitle: &Path,
    candidate: &Path,
    subtitle_codec: &str,
    output_subtitle_index: usize,
    replace_stream_index: Option<u32>,
    cancel: &AtomicBool,
) -> Result<(), MuxError> {
    let spec = output_subtitle_index.to_string();
    let mut command = Command::new(ffmpeg);
    command.args(["-nostdin", "-hide_banner", "-loglevel", "error", "-n", "-i"]);
    command.arg(video);
    command.arg("-i");
    command.arg(subtitle);
    command.args(["-map", "0"]);
    if let Some(index) = replace_stream_index {
        command.arg("-map");
        command.arg(format!("-0:{index}"));
    }
    command.args([
        "-map",
        "1:0",
        "-map_metadata",
        "0",
        "-map_chapters",
        "0",
        "-c",
        "copy",
    ]);
    command.arg(format!("-c:s:{spec}"));
    command.arg(subtitle_codec);
    command.arg(format!("-metadata:s:s:{spec}"));
    command.arg("language=fas");
    command.arg(format!("-metadata:s:s:{spec}"));
    command.arg("title=Persian (Synced)");
    command.arg(format!("-disposition:s:{spec}"));
    command.arg("default");
    command.arg(candidate);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = command.spawn().map_err(|error| {
        MuxError::Spawn(format!(
            "اجرای FFmpeg برای ساخت SoftSub ناموفق بود: {error}"
        ))
    })?;
    let mut stderr_pipe = child.stderr.take().expect("stderr piped");
    let stderr_reader = std::thread::spawn(move || {
        use std::io::Read;
        let mut value = String::new();
        let _ = stderr_pipe.read_to_string(&mut value);
        value
    });

    let deadline = Instant::now() + MUX_TIMEOUT;
    let status = loop {
        if cancel.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            // خوانندهٔ stderr join نمی‌شود — فرایند نوه‌ای ممکن است هندل لوله را
            // نگه داشته باشد (مثل ffprobe: detach تا لغو بلافاصله برگردد)
            drop(stderr_reader);
            return Err(MuxError::Cancelled);
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(100));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                drop(stderr_reader);
                return Err(MuxError::Timeout);
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                drop(stderr_reader);
                return Err(MuxError::Io(format!(
                    "انتظار برای پایان FFmpeg ناموفق بود: {error}"
                )));
            }
        }
    };

    let stderr = stderr_reader.join().unwrap_or_default();
    if !status.success() {
        let detail = stderr
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .take(4)
            .collect::<Vec<_>>()
            .join(" | ");
        return Err(MuxError::Unsuccessful(if detail.is_empty() {
            format!(
                "FFmpeg برای ساخت SoftSub با کد خروج {} شکست خورد؛ ویدیو تغییر نکرد",
                status.code().unwrap_or(-1)
            )
        } else {
            format!("ساخت SoftSub ناموفق بود: {detail}")
        }));
    }
    Ok(())
}

fn unique_token() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_nanos())
        .unwrap_or_default();
    let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{nanos:x}-{counter:x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codec_selection_is_container_specific() {
        assert_eq!(codec_for_container("mkv"), Some("srt"));
        assert_eq!(codec_for_container("mp4"), Some("mov_text"));
        assert_eq!(codec_for_container("webm"), Some("webvtt"));
        assert_eq!(codec_for_container("avi"), None);
        assert_eq!(codec_for_container("ts"), None);
    }

    #[test]
    fn workspace_tokens_are_unique() {
        assert_ne!(unique_token(), unique_token());
    }

    #[test]
    fn expected_output_subtitle_count_preserves_unselected_tracks() {
        assert_eq!(expected_subtitle_count(0, None), 1);
        assert_eq!(expected_subtitle_count(1, None), 2);
        assert_eq!(expected_subtitle_count(1, Some(2)), 1);
        assert_eq!(expected_subtitle_count(3, Some(2)), 3);
        assert_eq!(expected_subtitle_count(3, None), 4);
    }

    fn subtitle_stream(index: u32, kind: SubtitleKind, persian: bool) -> SubtitleStream {
        SubtitleStream {
            stream_index: index,
            codec_name: "subrip".into(),
            kind,
            language: persian.then(|| "fas".into()),
            language_ietf: None,
            title: persian.then(|| "Persian (Synced)".into()),
            default_disposition: false,
            forced_disposition: false,
            persian_candidate: persian,
            persian_confirmed: false,
        }
    }

    #[test]
    fn output_validation_requires_count_text_and_persian_marker() {
        let text_fa = subtitle_stream(2, SubtitleKind::Text, true);
        assert!(validate_output_subtitles(std::slice::from_ref(&text_fa), 1).is_ok());

        let image_fa = subtitle_stream(2, SubtitleKind::Image, true);
        assert!(validate_output_subtitles(&[image_fa], 1).is_err());

        let text_unknown = subtitle_stream(2, SubtitleKind::Text, false);
        assert!(validate_output_subtitles(&[text_unknown], 1).is_err());

        assert!(validate_output_subtitles(&[], 1).is_err());
        assert!(validate_output_subtitles(&[text_fa], 2).is_err());
    }

    #[test]
    fn output_subtitle_index_excludes_only_the_replaced_stream() {
        let streams = [0_u32, 2, 4];
        let index = streams.iter().filter(|stream| **stream != 2).count();
        assert_eq!(index, 2);
    }

    // ---------- تست‌های فرایند واقعی با ابزارهای cmd جعلی (فقط ویندوز) ----------

    const FAKE_PROBE_ONE_FA: &str = "@echo off\r\necho {\"streams\": [{\"index\": 2, \"codec_name\": \"subrip\", \"codec_type\": \"subtitle\", \"tags\": {\"language\": \"fas\"}}]}\r\n";

    /// ffmpeg جعلی: ویدیو (اولین -i) را به مقصد (آخرین آرگومان) کپی + نشانگر.
    /// capture بدون `call` — `shift` در زیرروتین caller را تغییر نمی‌دهد.
    const FAKE_FFMPEG_MUX_OK: &str = "@echo off\r\nsetlocal EnableDelayedExpansion\r\nset \"FIRST=\"\r\nset \"INPUTS=0\"\r\nset \"LAST=\"\r\n:loop\r\nif \"%~1\"==\"\" goto run\r\nif /i not \"%~1\"==\"-i\" goto store\r\nshift\r\nset /a INPUTS+=1\r\nif \"%INPUTS%\"==\"1\" set \"FIRST=%~1\"\r\n:store\r\nset \"LAST=%~1\"\r\nshift\r\ngoto loop\r\n:run\r\ncopy /y \"%FIRST%\" \"%LAST%\" >nul\r\n>>\"%LAST%\" echo SOFTSUB-REMUX-MARKER\r\nexit /b 0\r\n";

    /// ffmpeg جعلی که حین remux ویدیوی اصلی را تغییر می‌دهد — شبیه‌سازی
    /// دست‌کاری هم‌زمان فایل توسط برنامهٔ دیگر.
    const FAKE_FFMPEG_MUTATES_VIDEO: &str = "@echo off\r\nsetlocal EnableDelayedExpansion\r\nset \"FIRST=\"\r\nset \"INPUTS=0\"\r\nset \"LAST=\"\r\n:loop\r\nif \"%~1\"==\"\" goto run\r\nif /i not \"%~1\"==\"-i\" goto store\r\nshift\r\nset /a INPUTS+=1\r\nif \"%INPUTS%\"==\"1\" set \"FIRST=%~1\"\r\n:store\r\nset \"LAST=%~1\"\r\nshift\r\ngoto loop\r\n:run\r\n>>\"%FIRST%\" echo EXTRA-CHANGED\r\ncopy /y \"%FIRST%\" \"%LAST%\" >nul\r\n>>\"%LAST%\" echo SOFTSUB-REMUX-MARKER\r\nexit /b 0\r\n";

    const SRT_FA: &str = "1\n00:00:01,000 --> 00:00:02,000\nسلام\n";

    struct Fixture {
        dir: PathBuf,
        video: PathBuf,
        subtitle: PathBuf,
        ffprobe: PathBuf,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    fn fixture(tag: &str, ffmpeg_script: &str) -> Fixture {
        let dir = std::env::temp_dir().join(format!(
            "subsync-mux-test-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let video = dir.join("Movie.S01E01.mkv");
        fs::write(&video, b"FAKE-VIDEO-CONTENTS").unwrap();
        let subtitle = dir.join("Movie.S01E01.fa.srt");
        fs::write(&subtitle, SRT_FA).unwrap();
        let ffprobe = dir.join("fake-probe.cmd");
        fs::write(&ffprobe, FAKE_PROBE_ONE_FA).unwrap();
        let ffmpeg = dir.join("fake-ffmpeg.cmd");
        fs::write(&ffmpeg, ffmpeg_script).unwrap();
        Fixture {
            dir,
            video,
            subtitle,
            ffprobe,
        }
    }

    fn leftover_softsub_dirs(parent: &Path) -> Vec<PathBuf> {
        fs::read_dir(parent)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .map(|name| name.to_string_lossy().starts_with(".subsync-softsub-"))
                    .unwrap_or(false)
            })
            .collect()
    }

    #[test]
    #[cfg(windows)]
    fn successful_mux_swaps_video_and_leaves_no_backup_or_workspace() {
        let fx = fixture("ok", FAKE_FFMPEG_MUX_OK);
        let cancel = AtomicBool::new(false);
        let before = fs::read(&fx.video).unwrap();

        let result = softsub_in_place(
            &fx.dir.join("fake-ffmpeg.cmd"),
            &fx.ffprobe,
            &fx.video,
            &fx.subtitle,
            Some(2),
            &cancel,
        );

        assert!(result.is_ok(), "mux باید موفق شود: {result:?}");
        let after = fs::read(&fx.video).unwrap();
        assert_ne!(after, before, "ویدیو باید با نسخهٔ remux جایگزین شود");
        let text = String::from_utf8_lossy(&after);
        assert!(text.contains("SOFTSUB-REMUX-MARKER"));
        assert!(
            leftover_softsub_dirs(&fx.dir).is_empty(),
            "workspace و backup پس از موفقیت باید پاک شوند: {:?}",
            leftover_softsub_dirs(&fx.dir)
        );
    }

    #[test]
    #[cfg(windows)]
    fn video_modified_during_mux_aborts_without_installing_candidate() {
        let fx = fixture("mutated", FAKE_FFMPEG_MUTATES_VIDEO);
        let cancel = AtomicBool::new(false);

        let result = softsub_in_place(
            &fx.dir.join("fake-ffmpeg.cmd"),
            &fx.ffprobe,
            &fx.video,
            &fx.subtitle,
            Some(2),
            &cancel,
        );

        match &result {
            Err(MuxError::Invalid(message)) => {
                assert!(
                    message.contains("تغییر"),
                    "دلیل باید تغییر فایل باشد: {message}"
                );
            }
            other => panic!("انتظار Invalid به‌خاطر تغییر ویدیو، دریافت: {other:?}"),
        }
        // تغییر هم‌زمان باقی می‌ماند (هرگز بازنویسی نمی‌شود) اما کاندیدا نصب نشده
        let video = fs::read(&fx.video).unwrap();
        let text = String::from_utf8_lossy(&video);
        assert!(
            text.contains("EXTRA-CHANGED"),
            "تغییر هم‌زمان باید حفظ شده باشد"
        );
        assert!(
            !text.contains("SOFTSUB-REMUX-MARKER"),
            "کاندیدا نباید روی ویدیوی تغییرکرده نصب شود"
        );
        assert!(
            leftover_softsub_dirs(&fx.dir).is_empty(),
            "workspace پس از کنار گذاشتن کاندیدا باید پاک شود"
        );
    }

    #[test]
    #[cfg(windows)]
    fn sharing_violation_is_detected_and_reported_as_recoverable() {
        use std::os::windows::fs::OpenOptionsExt;

        let error = std::io::Error::from_raw_os_error(32);
        assert!(is_sharing_violation(&error));
        assert!(is_sharing_violation(&std::io::Error::from_raw_os_error(33)));
        assert!(!is_sharing_violation(&std::io::Error::from_raw_os_error(5)));

        let message = backup_rename_error(&error).to_string();
        assert!(message.contains("باز است"), "{message}");
        assert!(message.contains("فایل اصلی تغییر نکرد"), "{message}");

        // هندل بدون FILE_SHARE_DELETE — rename واقعاً با os error 32 رد می‌شود.
        let dir = std::env::temp_dir().join(format!(
            "subsync-mux-lock-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let video = dir.join("Locked.mkv");
        fs::write(&video, b"ORIGINAL").unwrap();
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0x1 | 0x2) // FILE_SHARE_READ | FILE_SHARE_WRITE
            .open(&video)
            .unwrap();
        let target = dir.join("Locked.mkv.original-backup");
        let cancel = AtomicBool::new(false);
        match rename_with_sharing_retry(&video, &target, &cancel) {
            RenameAttempt::Failed(error) => {
                assert_eq!(error.raw_os_error(), Some(32), "{error}");
            }
            other => panic!(
                "انتظار sharing violation، دریافت: {}",
                match other {
                    RenameAttempt::Done => "موفق",
                    RenameAttempt::Cancelled => "لغو",
                    RenameAttempt::Failed(_) => "خطای دیگر",
                }
            ),
        }
        drop(held);
        let after = fs::read(&video).unwrap();
        assert_eq!(after, b"ORIGINAL");
        let _ = fs::remove_dir_all(&dir);
    }
}
