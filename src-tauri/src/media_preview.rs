//! پیش‌نمایش ویدیوی داخلی — دسترسی محدود به فایل رسانه با توکن و remux امن.
//!
//! امنیت:
//! - WebView هرگز مسیر فایل خام نمی‌بیند؛ فقط توکن تصادفی کوتاه‌عمر برای همان
//!   فایل ثبت‌شده در registry دریافت می‌کند. پروتکل `subsyncmedia` فقط همان
//!   توکن‌های ثبت‌شده را serve می‌کند و درخواست ناشناخته/خارج از محدوده را رد
//!   می‌کند.
//! - فونت‌های نصب‌شده هم فقط از مسیرهای اسکن‌شدهٔ فونت ویندوز با توکن جداگانه
//!   برای JASSUB در دسترس‌اند؛ هیچ مسیری از frontend پذیرفته نمی‌شود.
//! - MKV/AVI و کانتینرهای ناسازگار WebView2 فقط با stream-copy (`-c copy`) به
//!   فایل موقت MP4/WebM تبدیل می‌شوند — هیچ transcoding سنگین یا تغییر فایل
//!   اصلی انجام نمی‌شود. فایل‌های موقت در workspace نشانه‌دار ساخته و با
//!   بستن پیش‌نمایش/خروج برنامه پاک می‌شوند.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::logging;
use crate::temp_workspace;

const PREVIEW_TEMP_PREFIX: &str = "subsync-preview-";
const REMUX_TIMEOUT: Duration = Duration::from_secs(120);
/// سقف هر پاسخ Range برای جلوگیری از خواندن کل ویدیوی چند گیگابایتی در حافظه.
/// مرورگر برای ادامه/جست‌وجو درخواست‌های Range بعدی می‌فرستد.
const MAX_RANGE_RESPONSE_BYTES: u64 = 8 * 1024 * 1024;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, PartialEq, Eq)]
enum PreviewTransport {
    Direct {
        container: &'static str,
    },
    Remux {
        target_ext: &'static str,
        include_audio: bool,
        notice: Option<String>,
    },
    Unsupported {
        reason: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PreviewMediaInfo {
    pub playable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    pub video_file_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_codec: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_codec: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_container: Option<String>,
    pub remuxed: bool,
    pub audio_in_preview: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
}

struct PreviewEntry {
    served_path: PathBuf,
    content_type: &'static str,
    temp_dir: Option<PathBuf>,
}

static PREVIEW_MEDIA: LazyLock<Mutex<HashMap<String, PreviewEntry>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

struct FontTokenRegistry {
    by_token: HashMap<String, PathBuf>,
    by_path: HashMap<String, String>,
}

static PREVIEW_FONTS: LazyLock<Mutex<FontTokenRegistry>> = LazyLock::new(|| {
    Mutex::new(FontTokenRegistry {
        by_token: HashMap::new(),
        by_path: HashMap::new(),
    })
});

fn lock_media() -> std::sync::MutexGuard<'static, HashMap<String, PreviewEntry>> {
    PREVIEW_MEDIA.lock().unwrap_or_else(PoisonError::into_inner)
}

fn lock_fonts() -> std::sync::MutexGuard<'static, FontTokenRegistry> {
    PREVIEW_FONTS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn normalize_ext(path: &Path) -> String {
    path.extension()
        .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

fn is_mp4_video_codec(codec: &str) -> bool {
    matches!(codec, "h264" | "avc1")
}

fn is_webm_video_codec(codec: &str) -> bool {
    matches!(codec, "vp8" | "vp9" | "av1")
}

fn is_mp4_audio_codec(codec: &str) -> bool {
    matches!(codec, "aac" | "mp3" | "mp3float")
}

fn is_webm_audio_codec(codec: &str) -> bool {
    matches!(codec, "opus" | "vorbis")
}

fn codec_label(codec: Option<&str>) -> String {
    codec
        .map(|value| value.to_uppercase())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "نامشخص".into())
}

/// تصمیم خالص و تست‌پذیر دربارهٔ مسیر پیش‌نمایش یک رسانه.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewTransportDecision {
    pub playable: bool,
    pub container: Option<&'static str>,
    pub remuxed: bool,
    pub include_audio: bool,
    pub reason: Option<String>,
    pub notice: Option<String>,
}

pub fn plan_preview_transport(
    source_ext: &str,
    video_codec: Option<&str>,
    video_pix_fmt: Option<&str>,
    audio_codec: Option<&str>,
) -> PreviewTransportDecision {
    let ext = source_ext.trim_start_matches('.').to_ascii_lowercase();
    let Some(video) = video_codec.map(str::trim).filter(|value| !value.is_empty()) else {
        return PreviewTransportDecision {
            playable: false,
            container: None,
            remuxed: false,
            include_audio: false,
            reason: Some("کدک ویدیوی این فایل تشخیص داده نشد؛ پیش‌نمایش داخلی ممکن نیست.".into()),
            notice: None,
        };
    };
    // WebView2/Media Foundation زیرنویس تصویریِ ۱۰/۱۲بیتی H.264/VP9 را پخش
    // نمی‌کند؛ این فایل‌ها اغلب فقط صدایشان شنیده می‌شود و تصویر سیاه می‌ماند.
    // به‌جای صفحهٔ سیاه، صریحاً مسیر پخش‌کنندهٔ بیرونی پیشنهاد می‌شود.
    let pix_fmt = video_pix_fmt
        .map(|value| value.trim().to_ascii_lowercase())
        .unwrap_or_default();
    let high_bit_depth = !pix_fmt.is_empty()
        && (pix_fmt.contains("10le")
            || pix_fmt.contains("10be")
            || pix_fmt.contains("12le")
            || pix_fmt.contains("12be")
            || pix_fmt.contains("14le")
            || pix_fmt.contains("16le")
            || pix_fmt.starts_with("p0")
            || pix_fmt.starts_with("y2")
            || pix_fmt.starts_with("y4"));
    if high_bit_depth
        && (is_mp4_video_codec(&video.to_ascii_lowercase())
            || is_webm_video_codec(&video.to_ascii_lowercase()))
    {
        return PreviewTransportDecision {
            playable: false,
            container: None,
            remuxed: false,
            include_audio: false,
            reason: Some(
                "این ویدیو ۱۰/۱۲بیتی است و پخش‌کنندهٔ داخلی از آن پشتیبانی نمی‌کند؛ فایل اصلی دست‌نخورده است — از پخش‌کنندهٔ بیرونی استفاده کنید.".into(),
            ),
            notice: None,
        };
    }
    let audio = audio_codec
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_lowercase);
    let video_lower = video.to_lowercase();

    let plan = if matches!(ext.as_str(), "mp4" | "m4v")
        && is_mp4_video_codec(&video_lower)
        && audio.as_deref().is_none_or(is_mp4_audio_codec)
    {
        PreviewTransport::Direct { container: "mp4" }
    } else if ext == "webm"
        && is_webm_video_codec(&video_lower)
        && audio.as_deref().is_none_or(is_webm_audio_codec)
    {
        PreviewTransport::Direct { container: "webm" }
    } else if is_mp4_video_codec(&video_lower) {
        let include_audio = audio.as_deref().is_none_or(is_mp4_audio_codec);
        let notice = if audio.is_some() && !include_audio {
            Some(format!(
                "صدای این فایل با کدک {} در پخش‌کنندهٔ داخلی پخش نمی‌شود؛ ویدیو بدون صدا پیش‌نمایش داده می‌شود.",
                codec_label(audio.as_deref())
            ))
        } else {
            Some(String::from(
                "این فایل برای پیش‌نمایش داخلی بدون تغییر فایل اصلی موقتاً به MP4 منتقل شد.",
            ))
        };
        PreviewTransport::Remux {
            target_ext: "mp4",
            include_audio,
            notice,
        }
    } else if is_webm_video_codec(&video_lower) {
        let include_audio = audio.as_deref().is_none_or(is_webm_audio_codec);
        let notice = if audio.is_some() && !include_audio {
            Some(format!(
                "صدای این فایل با کدک {} در پخش‌کنندهٔ داخلی پخش نمی‌شود؛ ویدیو بدون صدا پیش‌نمایش داده می‌شود.",
                codec_label(audio.as_deref())
            ))
        } else {
            Some(String::from(
                "این فایل برای پیش‌نمایش داخلی بدون تغییر فایل اصلی موقتاً به WebM منتقل شد.",
            ))
        };
        PreviewTransport::Remux {
            target_ext: "webm",
            include_audio,
            notice,
        }
    } else {
        PreviewTransport::Unsupported {
            reason: format!(
                "کدک ویدیوی {} در پخش‌کنندهٔ داخلی پشتیبانی نمی‌شود؛ فایل اصلی دست‌نخورده است — از پخش‌کنندهٔ بیرونی استفاده کنید.",
                codec_label(Some(video))
            ),
        }
    };

    match plan {
        PreviewTransport::Direct { container } => PreviewTransportDecision {
            playable: true,
            container: Some(container),
            remuxed: false,
            include_audio: true,
            reason: None,
            notice: None,
        },
        PreviewTransport::Remux {
            target_ext,
            include_audio,
            notice,
        } => PreviewTransportDecision {
            playable: true,
            container: Some(target_ext),
            remuxed: true,
            include_audio,
            reason: None,
            notice,
        },
        PreviewTransport::Unsupported { reason } => PreviewTransportDecision {
            playable: false,
            container: None,
            remuxed: false,
            include_audio: false,
            reason: Some(reason),
            notice: None,
        },
    }
}

fn content_type_for_ext(ext: &str) -> &'static str {
    match ext.trim_start_matches('.').to_ascii_lowercase().as_str() {
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "mov" => "video/quicktime",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "ttc" | "otc" => "font/collection",
        _ => "application/octet-stream",
    }
}

fn remux_args(
    source: &Path,
    candidate: &Path,
    target_ext: &str,
    include_audio: bool,
) -> Vec<String> {
    let mut args: Vec<String> = vec![
        "-nostdin".into(),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-y".into(),
        "-i".into(),
        source.to_string_lossy().into_owned(),
        "-map".into(),
        "0:v:0".into(),
    ];
    if include_audio {
        args.push("-map".into());
        args.push("0:a:0?".into());
    }
    args.extend(["-sn".into(), "-dn".into(), "-c".into(), "copy".into()]);
    if target_ext == "mp4" {
        args.extend([
            "-movflags".into(),
            "+faststart".into(),
            "-f".into(),
            "mp4".into(),
        ]);
    } else {
        args.extend(["-f".into(), "webm".into()]);
    }
    args.push(candidate.to_string_lossy().into_owned());
    args
}

fn run_remux(
    ffmpeg: &Path,
    source: &Path,
    candidate: &Path,
    target_ext: &str,
    include_audio: bool,
) -> Result<(), String> {
    let args = remux_args(source, candidate, target_ext, include_audio);
    let mut cmd = Command::new(ffmpeg);
    cmd.args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd
        .spawn()
        .map_err(|error| format!("اجرای FFmpeg برای آماده‌سازی پیش‌نمایش ناموفق بود: {error}"))?;
    let mut stderr_pipe = child.stderr.take();
    let error_reader = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(mut pipe) = stderr_pipe.take() {
            let _ = pipe.read_to_string(&mut text);
        }
        text
    });
    let deadline = Instant::now() + REMUX_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(String::from(
                    "آماده‌سازی موقت پیش‌نمایش بیش از حد طول کشید و متوقف شد.",
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(format!("انتظار برای FFmpeg پیش‌نمایش ناموفق بود: {error}"));
            }
        }
    };
    let stderr_text = error_reader.join().unwrap_or_default();
    let status = status?;
    if !status.success() {
        let detail: Vec<&str> = stderr_text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .take(4)
            .collect();
        let detail = if detail.is_empty() {
            String::from("بدون جزئیات")
        } else {
            detail.join(" | ")
        };
        return Err(format!("ساخت فایل موقت پیش‌نمایش ناموفق بود: {detail}"));
    }
    if !candidate.is_file() || fs::metadata(candidate).map(|meta| meta.len()).unwrap_or(0) == 0 {
        return Err(String::from(
            "فایل موقت پیش‌نمایش ساخته نشد؛ احتمالاً کدک‌ها برای این کانتینر سازگار نیستند.",
        ));
    }
    Ok(())
}

fn cleanup_temp_dir(dir: &Path) {
    let mut last_error = String::new();
    for attempt in 0..6 {
        match temp_workspace::remove_owned_dir(dir, PREVIEW_TEMP_PREFIX) {
            Ok(()) => return,
            Err(error) => {
                last_error = error;
                if attempt < 5 {
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        }
    }
    logging::warn(
        "preview",
        &format!(
            "پاک‌سازی پوشهٔ موقت پیش‌نمایش ناموفق بود ({}): {last_error}",
            dir.display()
        ),
    );
}

fn unplayable_info(
    video: &Path,
    video_codec: Option<String>,
    audio_codec: Option<String>,
    reason: String,
) -> PreviewMediaInfo {
    PreviewMediaInfo {
        playable: false,
        token: None,
        video_file_name: video
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| video.to_string_lossy().into_owned()),
        video_codec,
        audio_codec,
        preview_container: None,
        remuxed: false,
        audio_in_preview: false,
        reason: Some(reason),
        notice: None,
    }
}

/// آماده‌سازی پیش‌نمایش یک ویدیو — probe، تصمیم سازگاری و در صورت نیاز remux
/// موقت. هیچ فایلی کنار ویدیوی اصلی نوشته نمی‌شود.
pub fn prepare_preview_media(
    video: &Path,
    ffmpeg: Option<&Path>,
    ffprobe: Option<&Path>,
) -> Result<PreviewMediaInfo, String> {
    let meta = fs::symlink_metadata(video)
        .map_err(|error| format!("فایل ویدیو در دسترس نیست: {error}"))?;
    if !meta.is_file() || crate::archive::listing::is_link_or_reparse(&meta) {
        return Err("ویدیو باید فایل معمولی و بدون symlink/reparse باشد.".into());
    }
    let file_name = video
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| video.to_string_lossy().into_owned());
    let Some(ffprobe) = ffprobe else {
        return Ok(unplayable_info(
            video,
            None,
            None,
            String::from("ابزار FFprobe در دسترس نیست؛ پیش‌نمایش داخلی ممکن نیست."),
        ));
    };
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let streams = match crate::media::ffprobe::probe_preview_streams(ffprobe, video, &cancel) {
        Ok(streams) => streams,
        Err(error) => {
            return Ok(unplayable_info(
                video,
                None,
                None,
                format!(
                    "خواندن اطلاعات ویدیو ناموفق بود: {} — از پخش‌کنندهٔ بیرونی استفاده کنید.",
                    error.message()
                ),
            ))
        }
    };
    let ext = normalize_ext(video);
    let decision = plan_preview_transport(
        &ext,
        streams.video_codec.as_deref(),
        streams.video_pix_fmt.as_deref(),
        streams.audio_codec.as_deref(),
    );
    let audio_present = streams.audio_codec.is_some();
    if !decision.playable {
        return Ok(unplayable_info(
            video,
            streams.video_codec,
            streams.audio_codec,
            decision
                .reason
                .unwrap_or_else(|| String::from("این فرمت برای پیش‌نمایش داخلی پشتیبانی نمی‌شود.")),
        ));
    }
    let container = decision.container.unwrap_or("mp4");
    let remuxed = decision.remuxed;
    let notice = decision.notice;
    let audio_in_preview = audio_present && decision.include_audio;

    let (served_path, temp_dir) = if remuxed {
        let Some(ffmpeg) = ffmpeg else {
            return Ok(unplayable_info(
                video,
                streams.video_codec,
                streams.audio_codec,
                String::from(
                    "این فایل برای پیش‌نمایش داخلی به آماده‌سازی موقت نیاز دارد، اما FFmpeg در دسترس نیست؛ از پخش‌کنندهٔ بیرونی استفاده کنید.",
                ),
            ));
        };
        let dir = temp_workspace::create_dir(PREVIEW_TEMP_PREFIX)?;
        let candidate = dir.join(format!("preview.{container}"));
        let include_audio = audio_in_preview;
        let remuxed_ok = run_remux(ffmpeg, video, &candidate, container, include_audio);
        if let Err(error) = remuxed_ok {
            cleanup_temp_dir(&dir);
            logging::warn("preview", &format!("remux پیش‌نمایش ناموفق بود: {error}"));
            return Ok(unplayable_info(
                video,
                streams.video_codec,
                streams.audio_codec,
                format!("{error} — از پخش‌کنندهٔ بیرونی استفاده کنید."),
            ));
        }
        (candidate, Some(dir))
    } else {
        (video.to_path_buf(), None)
    };

    let token = format!("m-{}", crate::subtitle::extraction::unique_probe_token());
    let served_ext = normalize_ext(&served_path);
    lock_media().insert(
        token.clone(),
        PreviewEntry {
            served_path,
            content_type: content_type_for_ext(&served_ext),
            temp_dir,
        },
    );
    Ok(PreviewMediaInfo {
        playable: true,
        token: Some(token),
        video_file_name: file_name,
        video_codec: streams.video_codec,
        audio_codec: streams.audio_codec,
        preview_container: Some(container.to_string()),
        remuxed,
        audio_in_preview,
        reason: None,
        notice,
    })
}

/// آزادسازی توکن و حذف فایل(های) موقت مربوط به آن — idempotent.
pub fn release_preview_media(token: &str) -> bool {
    let entry = lock_media().remove(token.trim());
    if let Some(entry) = entry {
        if let Some(dir) = entry.temp_dir {
            cleanup_temp_dir(&dir);
        }
        true
    } else {
        false
    }
}

/// پاک‌سازی همهٔ نشست‌های پیش‌نمایش هنگام خروج برنامه.
pub fn release_all_preview_sessions() {
    let entries: Vec<PreviewEntry> = {
        let mut map = lock_media();
        map.drain().map(|(_, entry)| entry).collect()
    };
    for entry in entries {
        if let Some(dir) = entry.temp_dir {
            cleanup_temp_dir(&dir);
        }
    }
    let mut fonts = lock_fonts();
    fonts.by_token.clear();
    fonts.by_path.clear();
}

/// توکن دسترسی به فونت نصب‌شدهٔ ویندوز برای JASSUB؛ فقط خانواده‌های موجود در
/// پوشه‌های استاندارد فونت ویندوز پذیرفته می‌شوند (مسیر از frontend گرفته نمی‌شود).
pub fn preview_font_token_for_family(family: &str) -> Option<String> {
    let path = crate::subtitle::fonts::find_installed_font_path(family)?;
    let key = path.to_string_lossy().to_lowercase();
    let mut registry = lock_fonts();
    if let Some(existing) = registry.by_path.get(&key) {
        return Some(existing.clone());
    }
    let token = format!("f-{}", crate::subtitle::extraction::unique_probe_token());
    registry.by_token.insert(token.clone(), path);
    registry.by_path.insert(key, token.clone());
    Some(token)
}

fn token_is_safe(token: &str) -> bool {
    !token.is_empty()
        && token.len() <= 128
        && token
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
}

fn parse_byte_range(header: &str, total: u64) -> Result<(u64, u64), ()> {
    let spec = header.trim().strip_prefix("bytes=").ok_or(())?;
    if spec.contains(',') {
        return Err(());
    }
    let (start_text, end_text) = spec.split_once('-').ok_or(())?;
    let start_text = start_text.trim();
    let end_text = end_text.trim();
    if start_text.is_empty() {
        let suffix: u64 = end_text.parse().map_err(|_| ())?;
        if suffix == 0 || total == 0 {
            return Err(());
        }
        let start = total.saturating_sub(suffix);
        return Ok((start, total - 1));
    }
    let start: u64 = start_text.parse().map_err(|_| ())?;
    if total == 0 || start >= total {
        return Err(());
    }
    let end = if end_text.is_empty() {
        total - 1
    } else {
        end_text.parse::<u64>().map_err(|_| ())?.min(total - 1)
    };
    if end < start {
        return Err(());
    }
    Ok((start, end))
}

fn empty_response(
    status: u16,
    extra_headers: &[(&'static str, String)],
) -> tauri::http::Response<Vec<u8>> {
    let mut builder = tauri::http::Response::builder()
        .status(status)
        .header("Access-Control-Allow-Origin", "*")
        .header("Access-Control-Allow-Methods", "GET, HEAD, OPTIONS")
        .header("Access-Control-Allow-Headers", "Range")
        .header(
            "Access-Control-Expose-Headers",
            "Content-Range, Accept-Ranges, Content-Length",
        )
        .header("Cache-Control", "no-store");
    for (name, value) in extra_headers {
        builder = builder.header(*name, value);
    }
    builder
        .body(Vec::new())
        .unwrap_or_else(|_| tauri::http::Response::new(Vec::new()))
}

fn serve_file_bytes(path: &Path, content_type: &'static str) -> tauri::http::Response<Vec<u8>> {
    match fs::read(path) {
        Ok(bytes) => tauri::http::Response::builder()
            .status(200)
            .header("Content-Type", content_type)
            .header("Content-Length", bytes.len().to_string())
            .header("Cache-Control", "private, max-age=300")
            .header("Access-Control-Allow-Origin", "*")
            .body(bytes)
            .unwrap_or_else(|_| empty_response(500, &[])),
        Err(_) => empty_response(404, &[]),
    }
}

/// پاسخ‌دهندهٔ پروتکل `subsyncmedia` — فقط توکن‌های ثبت‌شده، با پشتیبانی Range.
pub fn serve_protocol_request(
    request: &tauri::http::Request<Vec<u8>>,
) -> tauri::http::Response<Vec<u8>> {
    let method = request.method().as_str().to_ascii_uppercase();
    let path = request.uri().path().trim_start_matches('/');
    if method == "OPTIONS" {
        return empty_response(204, &[]);
    }
    if method != "GET" && method != "HEAD" {
        return empty_response(405, &[]);
    }
    if !token_is_safe(path) {
        return empty_response(400, &[]);
    }

    // ابتدا توکن‌های فونت (فایل‌های کوچک).
    {
        let fonts = lock_fonts();
        if let Some(font_path) = fonts.by_token.get(path) {
            let content_type = content_type_for_ext(&normalize_ext(font_path));
            if method == "HEAD" {
                let len = fs::metadata(font_path).map(|m| m.len()).unwrap_or(0);
                return tauri::http::Response::builder()
                    .status(200)
                    .header("Content-Type", content_type)
                    .header("Content-Length", len.to_string())
                    .header("Access-Control-Allow-Origin", "*")
                    .header("Cache-Control", "private, max-age=300")
                    .body(Vec::new())
                    .unwrap_or_else(|_| empty_response(500, &[]));
            }
            return serve_file_bytes(font_path, content_type);
        }
    }

    // قفل رسانه تا پایان خواندن Range نگه داشته می‌شود تا آزادسازی/حذف پوشهٔ
    // موقت هم‌زمان با درخواست در حال اجرا، فایل را از زیر دستور خارج نکند.
    let media = lock_media();
    let Some(entry) = media.get(path) else {
        return empty_response(404, &[]);
    };
    let served_path = &entry.served_path;
    let content_type = entry.content_type;
    let Ok(meta) = fs::metadata(served_path) else {
        return empty_response(404, &[]);
    };
    let total = meta.len();
    if total == 0 {
        return empty_response(404, &[]);
    }

    let requested_range = request
        .headers()
        .get("range")
        .and_then(|value| value.to_str().ok());
    let mut status = 200u16;
    let (start, end) = if let Some(header) = requested_range {
        match parse_byte_range(header, total) {
            Ok((start, end)) => {
                status = 206;
                (start, end)
            }
            Err(()) => {
                return empty_response(416, &[("Content-Range", format!("bytes */{total}"))])
            }
        }
    } else {
        (0, total - 1)
    };
    let mut capped_end = end;
    if capped_end.saturating_sub(start) + 1 > MAX_RANGE_RESPONSE_BYTES {
        capped_end = start + MAX_RANGE_RESPONSE_BYTES - 1;
        if requested_range.is_none() {
            status = 206;
        }
    }
    let len = capped_end - start + 1;
    let content_range = format!("bytes {start}-{capped_end}/{total}");
    if method == "HEAD" {
        let mut builder = tauri::http::Response::builder()
            .status(status)
            .header("Content-Type", content_type)
            .header("Content-Length", len.to_string())
            .header("Accept-Ranges", "bytes")
            .header("Access-Control-Allow-Origin", "*")
            .header("X-Content-Type-Options", "nosniff")
            .header(
                "Access-Control-Expose-Headers",
                "Content-Range, Accept-Ranges, Content-Length",
            )
            .header("Cache-Control", "no-store");
        if status == 206 {
            builder = builder.header("Content-Range", content_range);
        }
        return builder
            .body(Vec::new())
            .unwrap_or_else(|_| empty_response(500, &[]));
    }
    let Ok(mut file) = File::open(served_path) else {
        return empty_response(404, &[]);
    };
    if file.seek(SeekFrom::Start(start)).is_err() {
        return empty_response(500, &[]);
    }
    let mut bytes = vec![0u8; len as usize];
    if file.read_exact(&mut bytes).is_err() {
        return empty_response(500, &[]);
    }
    let mut builder = tauri::http::Response::builder()
        .status(status)
        .header("Content-Type", content_type)
        .header("Content-Length", bytes.len().to_string())
        .header("Accept-Ranges", "bytes")
        .header("Access-Control-Allow-Origin", "*")
        .header("X-Content-Type-Options", "nosniff")
        .header(
            "Access-Control-Expose-Headers",
            "Content-Range, Accept-Ranges, Content-Length",
        )
        .header("Cache-Control", "no-store");
    if status == 206 {
        builder = builder.header("Content-Range", content_range);
    }
    builder
        .body(bytes)
        .unwrap_or_else(|_| empty_response(500, &[]))
}

// ---------------------------------------------------------------------------
// تست‌ها
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "subsync-preview-test-{tag}-{}-{}",
            std::process::id(),
            TEST_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn transport_plan_covers_mp4_mkv_webm_and_unsupported_codecs() {
        let direct = plan_preview_transport("mp4", Some("h264"), Some("yuv420p"), Some("aac"));
        assert!(direct.playable && !direct.remuxed && direct.include_audio);
        assert_eq!(direct.container, Some("mp4"));
        assert!(direct.reason.is_none() && direct.notice.is_none());

        let mkv = plan_preview_transport("mkv", Some("h264"), Some("yuv420p"), Some("aac"));
        assert!(mkv.playable && mkv.remuxed && mkv.include_audio);
        assert_eq!(mkv.container, Some("mp4"));
        assert!(mkv.notice.unwrap().contains("MP4"));

        // صدای ناسازگار → ویدیوی بی‌صدا با هشدار روشن، نه transcoding.
        let silent = plan_preview_transport("mkv", Some("h264"), Some("yuv420p"), Some("ac3"));
        assert!(silent.playable && silent.remuxed && !silent.include_audio);
        assert_eq!(silent.container, Some("mp4"));
        assert!(silent.notice.unwrap().contains("بدون صدا"));

        // WebM سازگار مستقیم.
        let webm = plan_preview_transport("webm", Some("vp9"), Some("yuv420p"), Some("opus"));
        assert!(webm.playable && !webm.remuxed && webm.include_audio);
        assert_eq!(webm.container, Some("webm"));
        assert!(webm.reason.is_none() && webm.notice.is_none());

        // کدک پشتیبانی‌نشده صریحاً رد می‌شود.
        let unsupported = plan_preview_transport("mkv", Some("hevc"), Some("yuv420p"), Some("aac"));
        assert!(!unsupported.playable && unsupported.container.is_none() && !unsupported.remuxed);
        assert!(unsupported.reason.unwrap().contains("HEVC"));
        let missing = plan_preview_transport("mp4", None, None, None);
        assert!(!missing.playable && missing.reason.unwrap().contains("تشخیص"));

        // H.264 ده‌بیتی با وجود codec سازگار نباید به صفحهٔ سیاه با صدا برسد.
        let ten_bit = plan_preview_transport("mkv", Some("h264"), Some("yuv420p10le"), Some("aac"));
        assert!(!ten_bit.playable && ten_bit.container.is_none() && !ten_bit.remuxed);
        assert!(ten_bit.reason.unwrap().contains("پخش‌کنندهٔ بیرونی"));
    }

    #[test]
    fn remux_args_use_stream_copy_and_never_include_original_output_path() {
        let source = Path::new(r"D:\Media\Show.mkv");
        let candidate = Path::new(r"C:\Temp\preview.mp4");
        let args = remux_args(source, candidate, "mp4", true);
        assert!(args.windows(2).any(|w| w == ["-c", "copy"]));
        assert!(args.contains(&"0:a:0?".to_string()));
        assert!(args.windows(2).any(|w| w == ["-movflags", "+faststart"]));
        assert!(!args.iter().any(|arg| arg.contains("libx264")));
        assert!(!args.iter().any(|arg| arg.contains("libx265")));
        let silent = remux_args(source, candidate, "mp4", false);
        assert!(!silent.contains(&"0:a:0?".to_string()));
        let webm = remux_args(source, Path::new("preview.webm"), "webm", true);
        assert!(webm.windows(2).any(|w| w == ["-f", "webm"]));
    }

    #[test]
    fn range_parser_handles_open_ended_suffix_and_invalid_ranges() {
        assert_eq!(parse_byte_range("bytes=0-", 100), Ok((0, 99)));
        assert_eq!(parse_byte_range("bytes=10-19", 100), Ok((10, 19)));
        assert_eq!(parse_byte_range("bytes=90-", 100), Ok((90, 99)));
        assert_eq!(parse_byte_range("bytes=-10", 100), Ok((90, 99)));
        assert_eq!(parse_byte_range("bytes=200-", 100), Err(()));
        assert_eq!(parse_byte_range("bytes=20-10", 100), Err(()));
        assert_eq!(parse_byte_range("bytes=0-1,2-3", 100), Err(()));
        assert_eq!(parse_byte_range("items=0-", 100), Err(()));
        assert_eq!(parse_byte_range("bytes=-0", 100), Err(()));
    }

    #[test]
    fn protocol_serves_registered_token_with_range_and_rejects_unknown() {
        let root = temp_root("protocol");
        let file = root.join("video.mp4");
        let data: Vec<u8> = (0..100u8).collect();
        fs::write(&file, &data).unwrap();
        let token = format!(
            "m-test-{}",
            TEST_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        );
        lock_media().insert(
            token.clone(),
            PreviewEntry {
                served_path: file.clone(),
                content_type: "video/mp4",
                temp_dir: None,
            },
        );
        let req = tauri::http::Request::builder()
            .method("GET")
            .uri(format!("http://subsyncmedia.localhost/{token}"))
            .header("range", "bytes=10-19")
            .body(Vec::new())
            .unwrap();
        let response = serve_protocol_request(&req);
        assert_eq!(response.status(), 206);
        assert_eq!(response.body(), &data[10..=19]);
        assert_eq!(
            response
                .headers()
                .get("content-range")
                .unwrap()
                .to_str()
                .unwrap(),
            "bytes 10-19/100"
        );
        assert_eq!(
            response
                .headers()
                .get("accept-ranges")
                .unwrap()
                .to_str()
                .unwrap(),
            "bytes"
        );

        // بدون Range و فایل کوچک → 200 کامل.
        let req_full = tauri::http::Request::builder()
            .method("GET")
            .uri(format!("http://subsyncmedia.localhost/{token}"))
            .body(Vec::new())
            .unwrap();
        let full = serve_protocol_request(&req_full);
        assert_eq!(full.status(), 200);
        assert_eq!(full.body(), &data);

        // توکن ناشناخته و تلاش مسیر traversal رد می‌شوند.
        let unknown = tauri::http::Request::builder()
            .method("GET")
            .uri("http://subsyncmedia.localhost/not-a-token")
            .body(Vec::new())
            .unwrap();
        assert_eq!(serve_protocol_request(&unknown).status(), 404);
        let traversal = tauri::http::Request::builder()
            .method("GET")
            .uri("http://subsyncmedia.localhost/..%2Fvideo.mp4")
            .body(Vec::new())
            .unwrap();
        assert_eq!(serve_protocol_request(&traversal).status(), 400);
        let bad_range = tauri::http::Request::builder()
            .method("GET")
            .uri(format!("http://subsyncmedia.localhost/{token}"))
            .header("range", "bytes=500-")
            .body(Vec::new())
            .unwrap();
        assert_eq!(serve_protocol_request(&bad_range).status(), 416);

        assert!(release_preview_media(&token));
        assert!(!release_preview_media(&token));
        let after = tauri::http::Request::builder()
            .method("GET")
            .uri(format!("http://subsyncmedia.localhost/{token}"))
            .body(Vec::new())
            .unwrap();
        assert_eq!(serve_protocol_request(&after).status(), 404);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn protocol_caps_large_open_range_and_reports_content_range() {
        let root = temp_root("cap");
        let file = root.join("big.mp4");
        // فقط هدر را با طول کوچک‌تر شبیه‌سازی نمی‌کنیم؛ تست با فایل ۹ مگابایتی واقعی.
        let size = MAX_RANGE_RESPONSE_BYTES as usize + 1024;
        fs::write(&file, vec![0x5au8; size]).unwrap();
        let token = format!(
            "m-cap-{}",
            TEST_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        );
        lock_media().insert(
            token.clone(),
            PreviewEntry {
                served_path: file.clone(),
                content_type: "video/mp4",
                temp_dir: None,
            },
        );
        let req = tauri::http::Request::builder()
            .method("GET")
            .uri(format!("http://subsyncmedia.localhost/{token}"))
            .header("range", "bytes=0-")
            .body(Vec::new())
            .unwrap();
        let response = serve_protocol_request(&req);
        assert_eq!(response.status(), 206);
        assert_eq!(response.body().len() as u64, MAX_RANGE_RESPONSE_BYTES);
        let content_range = response
            .headers()
            .get("content-range")
            .unwrap()
            .to_str()
            .unwrap();
        assert!(content_range.starts_with("bytes 0-"));
        assert!(content_range.ends_with(&format!("/{size}")));
        assert!(release_preview_media(&token));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn release_removes_owned_temp_dir_and_is_poison_safe() {
        let dir = temp_workspace::create_dir(PREVIEW_TEMP_PREFIX).unwrap();
        let token = format!(
            "m-temp-{}",
            TEST_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        );
        lock_media().insert(
            token.clone(),
            PreviewEntry {
                served_path: dir.join("preview.mp4"),
                content_type: "video/mp4",
                temp_dir: Some(dir.clone()),
            },
        );
        assert!(dir.is_dir());
        assert!(release_preview_media(&token));
        assert!(!dir.exists());

        // قفل مسموم نباید مانع پاک‌سازی شود.
        let _ = std::panic::catch_unwind(|| {
            let _guard = PREVIEW_MEDIA.lock().unwrap();
            panic!("poison preview registry");
        });
        let dir2 = temp_workspace::create_dir(PREVIEW_TEMP_PREFIX).unwrap();
        let token2 = format!(
            "m-temp2-{}",
            TEST_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        );
        // قفل مسموم با recover ادامه می‌دهد.
        {
            let mut map = PREVIEW_MEDIA.lock().unwrap_or_else(PoisonError::into_inner);
            map.insert(
                token2.clone(),
                PreviewEntry {
                    served_path: dir2.join("preview.mp4"),
                    content_type: "video/mp4",
                    temp_dir: Some(dir2.clone()),
                },
            );
        }
        assert!(release_preview_media(&token2));
        assert!(!dir2.exists());
    }

    #[test]
    fn missing_font_family_gets_no_token() {
        assert!(preview_font_token_for_family("Definitely Missing Font Family 12345").is_none());
        assert!(preview_font_token_for_family("").is_none());
    }
}
