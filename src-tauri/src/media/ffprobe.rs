//! اجرای FFprobe و استخراج مشخصات Subtitle Streamها از خروجی JSON.

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::models::SubtitleStream;
use crate::scanner::naming::text_suggests_fa;

use super::codec::classify_codec;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const PROBE_TIMEOUT: Duration = Duration::from_secs(20);

// ---------- ساختار خام JSON خروجی ffprobe ----------

#[derive(Debug, Deserialize)]
struct FfprobeOutput {
    #[serde(default)]
    streams: Vec<FfprobeStream>,
    #[serde(default)]
    format: Option<FfprobeFormat>,
}

#[derive(Debug, Deserialize)]
struct FfprobeFormat {
    #[serde(default)]
    duration: Option<String>,
}

/// خلاصهٔ کدک‌های ویدیو/صدا برای تصمیم‌گیری پیش‌نمایش WebView2.
#[derive(Debug, Clone, PartialEq)]
pub struct PreviewMediaStreams {
    pub video_codec: Option<String>,
    /// قالب پیکسل ویدیو (مثلاً `yuv420p` یا `yuv420p10le`) — برای رد کردن
    /// نسخه‌های ۱۰/۱۲بیتی که WebView2/Media Foundation تصویرشان را پخش نمی‌کند.
    pub video_pix_fmt: Option<String>,
    pub audio_codec: Option<String>,
    pub duration_seconds: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct FfprobeStream {
    #[serde(default)]
    index: Option<u32>,
    #[serde(default)]
    codec_name: Option<String>,
    #[serde(default)]
    pix_fmt: Option<String>,
    #[serde(default)]
    codec_type: Option<String>,
    #[serde(default)]
    width: Option<u32>,
    #[serde(default)]
    height: Option<u32>,
    #[serde(default)]
    disposition: Option<FfprobeDisposition>,
    #[serde(default)]
    tags: Option<FfprobeTags>,
}

/// اثر انگشت فنی ویدیو — برای هویت گروه در تصمیم سطح گروه هاردساب.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoFingerprint {
    pub width: u32,
    pub height: u32,
    pub codec: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VideoHardsubMetadata {
    pub duration_seconds: Option<f64>,
    pub fingerprint: Option<VideoFingerprint>,
}

#[derive(Debug, Deserialize)]
struct FfprobeDisposition {
    #[serde(default)]
    default: Option<i64>,
    #[serde(default)]
    forced: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct FfprobeTags {
    #[serde(default)]
    language: Option<String>,
    #[serde(default)]
    language_ietf: Option<String>,
    #[serde(default)]
    title: Option<String>,
}

// ---------- اجرا و تبدیل ----------

/// خطای پروب — لغو از شکست واقعی FFprobe تفکیک می‌شود.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProbeError {
    /// کاربر عملیات را لغو کرد؛ فرایند kill و wait شده است
    Cancelled,
    Failed(String),
}

impl ProbeError {
    pub fn message(&self) -> String {
        match self {
            Self::Cancelled => "عملیات تحلیل توسط کاربر لغو شد".into(),
            Self::Failed(m) => m.clone(),
        }
    }
}

/// مشخصات همهٔ Subtitle Streamهای ویدیو را برمی‌گرداند.
///
/// `cancel` در طول انتظار برای FFprobe بررسی می‌شود؛ در صورت لغو، فرایند
/// kill و wait شده و Threadهای خواندن pipe هم Join می‌شوند. فایل ویدیو فقط
/// خوانده می‌شود (Read-only).
pub fn probe_subtitle_streams(
    ffprobe: &Path,
    video: &Path,
    cancel: &AtomicBool,
) -> Result<Vec<SubtitleStream>, ProbeError> {
    let stdout = run_ffprobe_capture(
        ffprobe,
        &[
            "-v",
            "error",
            "-select_streams",
            "s",
            "-show_entries",
            "stream=index,codec_name,codec_type:stream_disposition=default,forced:stream_tags=language,language_ietf,title",
            "-of",
            "json",
        ],
        video,
        cancel,
        PROBE_TIMEOUT,
    )?;
    parse_ffprobe_json(&stdout).map_err(ProbeError::Failed)
}

/// مدت‌زمان ویدیو به ثانیه — برای timeout و درصد پیشرفت واقعی هاردساب.
/// `None` یعنی مدت قابل اعتماد نیست (فایل خراب، N/A)؛ در این حالت هیچ
/// درصدی ساخته نمی‌شود و timeout سخاوتمندانهٔ ثابت استفاده می‌شود.
pub fn probe_duration(
    ffprobe: &Path,
    video: &Path,
    cancel: &AtomicBool,
) -> Result<Option<f64>, ProbeError> {
    let stdout = run_ffprobe_capture(
        ffprobe,
        &[
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
        ],
        video,
        cancel,
        PROBE_TIMEOUT,
    )?;
    Ok(parse_duration_output(&stdout))
}

/// اثر انگشت ویدیوی اصلی (اولین stream تصویری): عرض، ارتفاع و کدک.
///
/// فقط برای هویت گروه استفاده می‌شود؛ خطا/نبود stream = None تا تصمیم
/// گروهی هرگز روی دادهٔ نامعلوم ساخته نشود.
pub fn probe_video_fingerprint(
    ffprobe: &Path,
    video: &Path,
    cancel: &AtomicBool,
) -> Result<Option<VideoFingerprint>, ProbeError> {
    let stdout = run_ffprobe_capture(
        ffprobe,
        &[
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height,codec_name",
            "-of",
            "json",
        ],
        video,
        cancel,
        PROBE_TIMEOUT,
    )?;
    Ok(parse_video_fingerprint(&stdout))
}

/// مدت و اثر انگشت ویدیو را در یک اجرای FFprobe می‌خواند.
pub fn probe_video_hardsub_metadata(
    ffprobe: &Path,
    video: &Path,
    cancel: &AtomicBool,
) -> Result<VideoHardsubMetadata, ProbeError> {
    let stdout = run_ffprobe_capture(
        ffprobe,
        &[
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height,codec_name:format=duration",
            "-of",
            "json",
        ],
        video,
        cancel,
        PROBE_TIMEOUT,
    )?;
    parse_video_hardsub_metadata(&stdout).map_err(ProbeError::Failed)
}

/// خواندن کدک ویدیو/صدا و مدت — فقط برای انتخاب مسیر پیش‌نمایش داخلی.
pub fn probe_preview_streams(
    ffprobe: &Path,
    video: &Path,
    cancel: &AtomicBool,
) -> Result<PreviewMediaStreams, ProbeError> {
    let stdout = run_ffprobe_capture(
        ffprobe,
        &[
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type,codec_name,pix_fmt:format=duration",
            "-of",
            "json",
        ],
        video,
        cancel,
        PROBE_TIMEOUT,
    )?;
    parse_preview_streams(&stdout).map_err(ProbeError::Failed)
}

pub fn parse_preview_streams(json: &str) -> Result<PreviewMediaStreams, String> {
    let parsed: FfprobeOutput =
        serde_json::from_str(json).map_err(|error| format!("پاسخ FFprobe نامعتبر بود: {error}"))?;
    let mut video_codec = None;
    let mut video_pix_fmt = None;
    let mut audio_codec = None;
    for stream in parsed.streams {
        let Some(codec) = stream.codec_name.filter(|codec| !codec.trim().is_empty()) else {
            continue;
        };
        match stream.codec_type.as_deref() {
            Some("video") if video_codec.is_none() => {
                video_codec = Some(codec.to_lowercase());
                video_pix_fmt = stream
                    .pix_fmt
                    .map(|value| value.trim().to_lowercase())
                    .filter(|value| !value.is_empty());
            }
            Some("audio") if audio_codec.is_none() => audio_codec = Some(codec.to_lowercase()),
            _ => {}
        }
    }
    let duration_seconds = parsed
        .format
        .and_then(|format| format.duration)
        .and_then(|raw| raw.trim().parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value > 0.0);
    Ok(PreviewMediaStreams {
        video_codec,
        video_pix_fmt,
        audio_codec,
        duration_seconds,
    })
}

#[cfg(test)]
mod preview_probe_tests {
    use super::*;

    #[test]
    fn parses_preview_streams_from_ffprobe_json() {
        let json = r#"{
            "streams": [
                {"codec_name": "h264", "codec_type": "video", "pix_fmt": "yuv420p"},
                {"codec_name": "aac", "codec_type": "audio"},
                {"codec_name": "ass", "codec_type": "subtitle"}
            ],
            "format": {"duration": "24.500000"}
        }"#;
        let parsed = parse_preview_streams(json).unwrap();
        assert_eq!(parsed.video_codec.as_deref(), Some("h264"));
        assert_eq!(parsed.video_pix_fmt.as_deref(), Some("yuv420p"));
        assert_eq!(parsed.audio_codec.as_deref(), Some("aac"));
        assert_eq!(parsed.duration_seconds, Some(24.5));
    }

    #[test]
    fn parses_missing_audio_and_invalid_duration_safely() {
        let json = r#"{"streams":[{"codec_name":"HEVC","codec_type":"video"}],"format":{"duration":"N/A"}}"#;
        let parsed = parse_preview_streams(json).unwrap();
        assert_eq!(parsed.video_codec.as_deref(), Some("hevc"));
        assert_eq!(parsed.video_pix_fmt, None);
        assert_eq!(parsed.audio_codec, None);
        assert_eq!(parsed.duration_seconds, None);
        assert!(parse_preview_streams("not json").is_err());
    }
}

/// استخراج اثر انگشت از JSON خروجی ffprobe — مستقل از فرایند، قابل تست.
pub fn parse_video_fingerprint(json: &str) -> Option<VideoFingerprint> {
    let parsed: FfprobeOutput = serde_json::from_str(json).ok()?;
    parse_video_fingerprint_from_stream(parsed.streams.into_iter().next()?)
}

pub fn parse_video_hardsub_metadata(json: &str) -> Result<VideoHardsubMetadata, String> {
    let parsed: FfprobeOutput =
        serde_json::from_str(json).map_err(|error| format!("پاسخ FFprobe نامعتبر بود: {error}"))?;
    let duration_seconds = parsed
        .format
        .and_then(|format| format.duration)
        .and_then(|duration| parse_duration_output(&duration));
    let fingerprint = parsed
        .streams
        .into_iter()
        .next()
        .and_then(parse_video_fingerprint_from_stream);
    Ok(VideoHardsubMetadata {
        duration_seconds,
        fingerprint,
    })
}

fn parse_video_fingerprint_from_stream(stream: FfprobeStream) -> Option<VideoFingerprint> {
    let width = stream.width?;
    let height = stream.height?;
    if width == 0 || height == 0 {
        return None;
    }
    Some(VideoFingerprint {
        width,
        height,
        codec: stream.codec_name.unwrap_or_else(|| "unknown".into()),
    })
}

/// تبدیل خروجی `duration` خام ffprobe به ثانیه — مستقل از فرایند، قابل تست.
/// «N/A»، خالی و مقدار غیرمثبت → None (هیچ تخمین ساختگی‌ای ساخته نمی‌شود).
pub fn parse_duration_output(text: &str) -> Option<f64> {
    let value: f64 = text.trim().parse().ok()?;
    if value.is_finite() && value > 0.0 {
        Some(value)
    } else {
        None
    }
}

#[cfg(test)]
mod video_hardsub_metadata_tests {
    use super::*;

    #[test]
    fn parses_duration_and_fingerprint_from_one_probe_response() {
        let metadata = parse_video_hardsub_metadata(
            r#"{
                "streams": [{"codec_name":"hevc","width":1920,"height":1080}],
                "format": {"duration":"1324.500000"}
            }"#,
        )
        .unwrap();

        assert_eq!(metadata.duration_seconds, Some(1324.5));
        assert_eq!(
            metadata.fingerprint,
            Some(VideoFingerprint {
                width: 1920,
                height: 1080,
                codec: "hevc".into()
            })
        );
    }

    #[test]
    fn keeps_missing_or_invalid_metadata_unknown() {
        let metadata = parse_video_hardsub_metadata(
            r#"{"streams":[{"codec_name":"h264","width":0,"height":720}],"format":{"duration":"N/A"}}"#,
        )
        .unwrap();

        assert_eq!(metadata.duration_seconds, None);
        assert_eq!(metadata.fingerprint, None);
        assert!(parse_video_hardsub_metadata("not json").is_err());
    }
}

/// هستهٔ مشترک اجرای FFprobe — ساخت args کامل (ویدیو آخرین arg)، اجرا با
/// CREATE_NO_WINDOW، polling با لغو/timeout، و خواندن کامل stdout.
/// در لغو و خطا، فرایند kill+wait (جمع‌آوری کامل) و خواننده‌های pipe
/// detached می‌شوند (درس فرایند نوه‌ای در ویندوز).
fn run_ffprobe_capture(
    ffprobe: &Path,
    args: &[&str],
    video: &Path,
    cancel: &AtomicBool,
    timeout: Duration,
) -> Result<String, ProbeError> {
    let mut cmd = Command::new(ffprobe);
    cmd.args(args);
    cmd.arg(video);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| ProbeError::Failed(format!("اجرای FFprobe: {e}")))?;

    let mut stdout_pipe = child.stdout.take().expect("stdout piped");
    let mut stderr_pipe = child.stderr.take().expect("stderr piped");
    let t_out = std::thread::spawn(move || {
        use std::io::Read;
        let mut s = String::new();
        let _ = stdout_pipe.read_to_string(&mut s);
        s
    });
    let t_err = std::thread::spawn(move || {
        use std::io::Read;
        let mut s = String::new();
        let _ = stderr_pipe.read_to_string(&mut s);
        s
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        // لغو در طول انتظار: فرایند فرزند kill و wait می‌شود (جمع‌آوری کامل)
        if cancel.load(std::sync::atomic::Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            // Threadهای خواندن pipe: برای ffprobe واقعی لوله با مرگ فرایند
            // بسته می‌شود و join بلافاصله برمی‌گردد؛ join مستقیم اینجا انجام
            // نمی‌شود چون در ویندوز اگر فرایند نوه‌ای هندل لوله را به ارث
            // برده باشد، join تا خروج نوه مسدود می‌ماند. Threadها detached
            // می‌شوند و تا بسته‌شدن همهٔ هندل‌های نوشتنِ لوله زنده می‌مانند —
            // برای ffprobe واقعی یعنی لحظه‌ای؛ «همیشه بلافاصله» ادعا نمی‌کنیم.
            drop(t_out);
            drop(t_err);
            return Err(ProbeError::Cancelled);
        }
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) => {
                if Instant::now() >= deadline {
                    // جمع‌آوری کامل در مسیر Timeout هم تضمین می‌شود
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(e) => {
                // جمع‌آوری کامل فرایند (kill + wait) — خطای اصلی حفظ می‌شود
                let _ = child.kill();
                let _ = child.wait();
                // خواننده‌های pipe مثل مسیر لغو detached می‌شوند (ایمن: فقط
                // خواندن در بافر خودشان) و با بسته‌شدن لوله خاتمه می‌یابند
                drop(t_out);
                drop(t_err);
                return Err(ProbeError::Failed(format!("انتظار برای FFprobe: {e}")));
            }
        }
    };

    let stdout = t_out.join().unwrap_or_default();
    let stderr = t_err.join().unwrap_or_default();

    let Some(st) = status else {
        return Err(ProbeError::Failed(
            "FFprobe در زمان مشخص پاسخ نداد (Timeout)".into(),
        ));
    };
    if !st.success() {
        let detail = stderr
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("");
        return Err(ProbeError::Failed(format!(
            "FFprobe با کد خروج {} شکست خورد{}",
            st.code().unwrap_or(-1),
            if detail.is_empty() {
                String::new()
            } else {
                format!(": {detail}")
            }
        )));
    }

    Ok(stdout)
}

/// تبدیل JSON خام FFprobe به مدل برنامه — مستقل از فرایند، قابل تست.
pub fn parse_ffprobe_json(json: &str) -> Result<Vec<SubtitleStream>, String> {
    let parsed: FfprobeOutput =
        serde_json::from_str(json).map_err(|e| format!("پارس JSON خروجی FFprobe: {e}"))?;

    let mut out = Vec::new();
    for s in parsed.streams {
        // فقط زیرنویس‌ها (_ffprobe خودش select s می‌کند اما محافظت اضافه منطقی است)
        if s.codec_type.as_deref() != Some("subtitle") {
            continue;
        }
        let Some(index) = s.index else {
            continue;
        };
        let codec_name = s.codec_name.unwrap_or_else(|| "unknown".to_string());
        let (language, language_ietf, title) = s
            .tags
            .map(|t| (t.language, t.language_ietf, t.title))
            .unwrap_or((None, None, None));
        let (default, forced) = s
            .disposition
            .map(|d| (d.default.unwrap_or(0) != 0, d.forced.unwrap_or(0) != 0))
            .unwrap_or((false, false));

        let persian_candidate = [
            language.as_deref(),
            language_ietf.as_deref(),
            title.as_deref(),
        ]
        .into_iter()
        .flatten()
        .any(text_suggests_fa);

        out.push(SubtitleStream {
            stream_index: index,
            kind: classify_codec(&codec_name),
            codec_name,
            language,
            language_ietf,
            title,
            default_disposition: default,
            forced_disposition: forced,
            persian_candidate,
            persian_confirmed: false,
        });
    }
    out.sort_by_key(|s| s.stream_index);
    Ok(out)
}

/// ابزار تست: «ffprobe» جعلی به‌شکل batch — برای تست لغو بدون وابستگی به
/// سرعت واقعی ffprobe و بدون سنجش زمان‌بندی با sleep.
#[cfg(test)]
pub(crate) mod test_support {
    use std::path::{Path, PathBuf};

    fn batch_path(dir: &Path, tag: &str) -> PathBuf {
        dir.join(format!("fake-probe-{tag}.cmd"))
    }

    /// ffprobe جعلی که ~sleep_secs صبر می‌کند و سپس JSON می‌دهد.
    /// خواب با ping است (یک فرایند فرزند کوتاه که قبل از پایان batch خودش
    /// تمام می‌شود) — فقط برای مسیرهای موفق تست استفاده شود، نه لغو.
    pub fn write_fake_probe(dir: &Path, tag: &str, sleep_secs: u32, json: &str) -> PathBuf {
        let path = batch_path(dir, tag);
        // ping هر ثانیه یک بار تیک می‌خورد → n = sleep+1 ≈ sleep ثانیه
        std::fs::write(
            &path,
            format!(
                "@echo off\r\nping -n {} 127.0.0.1 > nul\r\necho {}\r\n",
                sleep_secs + 1,
                json
            ),
        )
        .unwrap();
        path
    }

    /// ffprobe جعلی «در جریان» بدون هیچ فرایند فرزند:
    /// ۱) بلافاصله فایل marker را می‌نویسد (دست‌دادن شروع با تست)
    /// ۲) حلقهٔ محاسباتی خالص cmd اجرا می‌کند — kill کردن فرایند، کل حلقه را
    ///    فوراً می‌کشد و **هیچ نوه‌ای باقی نمی‌گذارد**
    /// ۳) اگر تا آخر حلقه زنده بماند، در انتها JSON می‌دهد
    pub fn write_fake_probe_busy_loop(
        dir: &Path,
        tag: &str,
        iterations: u64,
        json: &str,
        marker: &Path,
    ) -> PathBuf {
        let path = batch_path(dir, tag);
        std::fs::write(
            &path,
            format!(
                "@echo off\r\necho started > \"{}\"\r\nfor /l %%i in (1,1,{}) do @set /a x=%%i >nul\r\necho {}\r\n",
                marker.display(),
                iterations,
                json
            ),
        )
        .unwrap();
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::SubtitleKind;
    use std::sync::atomic::Ordering;
    use std::sync::Arc;
    use std::time::Instant;
    use test_support::{write_fake_probe, write_fake_probe_busy_loop};

    /// JSON معتبر با یک Track متنی فارسی — برای ffprobe جعلی
    const FAKE_JSON_ONE_FA: &str = r#"{"streams": [{"index": 2, "codec_name": "subrip", "codec_type": "subtitle", "tags": {"language": "fas", "title": "فارسی"}}]}"#;

    const SAMPLE: &str = r#"{
        "streams": [
            {
                "index": 0,
                "codec_name": "h264",
                "codec_type": "video",
                "disposition": {"default": 1}
            },
            {
                "index": 1,
                "codec_name": "aac",
                "codec_type": "audio"
            },
            {
                "index": 2,
                "codec_name": "subrip",
                "codec_type": "subtitle",
                "disposition": {"default": 1, "forced": 0},
                "tags": {"language": "fas", "title": "فارسی", "language_ietf": "fas"}
            },
            {
                "index": 5,
                "codec_name": "hdmv_pgs_subtitle",
                "codec_type": "subtitle",
                "disposition": {"default": 0, "forced": 1},
                "tags": {"language": "eng", "title": "English PGS"}
            },
            {
                "index": 7,
                "codec_name": "subrip",
                "codec_type": "subtitle",
                "tags": {"language": "eng"}
            },
            {
                "index": 9,
                "codec_name": "weird_codec",
                "codec_type": "subtitle",
                "tags": {"language": "fa", "title": "Persian"}
            }
        ]
    }"#;

    #[test]
    fn parses_streams_with_global_indexes() {
        let streams = parse_ffprobe_json(SAMPLE).unwrap();
        // video/audio فیلتر شده‌اند
        assert_eq!(streams.len(), 4);
        // Global index حفظ شده — نه شماره‌گذاری مجدد 0,1,2
        assert_eq!(
            streams.iter().map(|s| s.stream_index).collect::<Vec<_>>(),
            vec![2, 5, 7, 9]
        );
    }

    #[test]
    fn detects_persian_by_tag_and_title() {
        let streams = parse_ffprobe_json(SAMPLE).unwrap();

        let fa = &streams[0]; // index 2 — language fas + عنوان فارسی
        assert!(fa.persian_candidate);
        assert_eq!(fa.kind, SubtitleKind::Text);
        assert_eq!(fa.language.as_deref(), Some("fas"));
        assert_eq!(fa.title.as_deref(), Some("فارسی"));
        assert!(fa.default_disposition);
        assert!(!fa.forced_disposition);

        let pgs = &streams[1]; // index 5 — eng، تصویری
        assert!(!pgs.persian_candidate);
        assert_eq!(pgs.kind, SubtitleKind::Image);
        assert!(pgs.forced_disposition);

        let eng = &streams[2]; // index 7 — فقط language دارد، بدون title
        assert!(!eng.persian_candidate);
        assert_eq!(eng.kind, SubtitleKind::Text);
        assert_eq!(eng.language.as_deref(), Some("eng"));
        assert!(eng.title.is_none());

        let unknown = &streams[3]; // index 9 — کدک ناشناخته ولی کاندید فارسی
        assert!(unknown.persian_candidate);
        assert_eq!(unknown.kind, SubtitleKind::Unknown);
    }

    #[test]
    fn tolerates_empty_and_malformed_tag_structures() {
        let streams = parse_ffprobe_json(r#"{"streams": []}"#).unwrap();
        assert!(streams.is_empty());

        // stream بدون tags و بدون disposition
        let streams = parse_ffprobe_json(
            r#"{"streams": [{"index": 3, "codec_name": "subrip", "codec_type": "subtitle"}]}"#,
        )
        .unwrap();
        assert_eq!(streams.len(), 1);
        assert!(!streams[0].persian_candidate);
        assert!(!streams[0].default_disposition);

        // JSON کاملاً خراب → خطای واضح
        assert!(parse_ffprobe_json("not json").is_err());
    }

    #[test]
    fn persian_detection_variants() {
        for tag in [
            "fa",
            "fas",
            "per",
            "farsi",
            "persian",
            "فارسی",
            "Persian",
            "FARSI",
        ] {
            let json = format!(
                r#"{{"streams": [{{"index": 0, "codec_name": "subrip", "codec_type": "subtitle", "tags": {{"language": "{tag}"}}}}]}}"#
            );
            let streams = parse_ffprobe_json(&json).unwrap();
            assert!(streams[0].persian_candidate, "tag={tag}");
        }
        for tag in ["en", "eng", "ara", "ger", "chi", "SPA"] {
            let json = format!(
                r#"{{"streams": [{{"index": 0, "codec_name": "subrip", "codec_type": "subtitle", "tags": {{"language": "{tag}"}}}}]}}"#
            );
            let streams = parse_ffprobe_json(&json).unwrap();
            assert!(!streams[0].persian_candidate, "tag={tag}");
        }
    }

    /// ffprobe جعلی کوتاه — چرخهٔ عادی پروب با فرایند کنترل‌شده
    #[test]
    #[ignore]
    fn fake_probe_completes_and_parses() {
        let dir = std::env::temp_dir().join(format!(
            "subsync-fakeprobe-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let fake = write_fake_probe(&dir, "short", 1, FAKE_JSON_ONE_FA);
        let no_cancel = AtomicBool::new(false);

        let started = Instant::now();
        let streams =
            probe_subtitle_streams(&fake, Path::new("ignored.mkv"), &no_cancel).expect("پروب موفق");
        let elapsed = started.elapsed();

        assert_eq!(streams.len(), 1);
        assert_eq!(streams[0].stream_index, 2);
        assert_eq!(streams[0].kind, SubtitleKind::Text);
        assert!(streams[0].persian_candidate);
        // واقعاً به فرایند فرزند منتظر مانده (حداقل ~۱ ثانیه)
        assert!(elapsed >= Duration::from_millis(900), "{elapsed:?}");
        // و خیلی قبل از timeout برگشته
        assert!(elapsed < PROBE_TIMEOUT);

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// لغو حین پروب با **دست‌دادن قطعی شروع**: فیک جعلی اول فایل marker را
    /// می‌نویسد و تست فقط بعد از مشاهدهٔ آن پرچم را می‌گذارد (poll محدود —
    /// timeout فقط محدودیت ایمنی تست است، نه اثبات شروع). فیک از حلقهٔ محاسباتی
    /// خالص cmd استفاده می‌کند؛ kill کردن آن هیچ فرایند نوه‌ای باقی نمی‌گذارد.
    /// فرایند فرزند kill و wait (جمع‌آوری) می‌شود و خطا Cancelled است —
    /// نه Timeout و نه شکست FFprobe. پرچم تازه بعدی باید سالم کار کند.
    #[test]
    #[ignore]
    fn cancel_kills_probe_child_and_returns_cancelled() {
        let dir = std::env::temp_dir().join(format!(
            "subsync-fakeprobe-cancel-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();

        // حلقهٔ بزرگ: اگر kill نشود تا timeout ۲۰ ثانیه‌ای زنده می‌ماند
        let marker = dir.join("probe-started.marker");
        let fake = write_fake_probe_busy_loop(&dir, "long", 100_000_000, FAKE_JSON_ONE_FA, &marker);
        assert!(
            !marker.is_file(),
            "قبل از اجرا نباید marker وجود داشته باشد"
        );

        let cancel = Arc::new(AtomicBool::new(false));
        let t_fake = fake.clone();
        let t_marker = marker.clone();
        let t_cancel = cancel.clone();
        let worker = std::thread::spawn(move || {
            probe_subtitle_streams(&t_fake, Path::new("ignored.mkv"), &t_cancel)
        });

        // دست‌دادن شروع: انتظار محدود برای نوشته‌شدن marker توسط خود فرایند فرزند
        let deadline = Instant::now() + Duration::from_secs(10);
        while !t_marker.is_file() {
            assert!(
                Instant::now() < deadline,
                "فرایند جعلی تا ۱۰ ثانیه شروع نشد"
            );
            std::thread::sleep(Duration::from_millis(25));
        }

        // فرایند واقعاً شروع کرده — حالا لغو
        let started_cancel = Instant::now();
        cancel.store(true, Ordering::SeqCst);

        let result = worker
            .join()
            .unwrap_or_else(|e| std::panic::resume_unwind(e));
        assert!(
            started_cancel.elapsed() < Duration::from_secs(15),
            "باید بلافاصله پس از لغو برگردد: {:?}",
            started_cancel.elapsed()
        );
        assert_eq!(result, Err(ProbeError::Cancelled));

        // پرچم تازه → پروب بعدی سالم کار می‌کند
        let fresh = AtomicBool::new(false);
        let fake_short = write_fake_probe(&dir, "short-after-cancel", 1, FAKE_JSON_ONE_FA);
        let streams = probe_subtitle_streams(&fake_short, Path::new("ignored.mkv"), &fresh)
            .expect("پروب بعدی با پرچم تازه باید موفق شود");
        assert_eq!(streams.len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_video_fingerprint_from_ffprobe_json() {
        let json = r#"{"streams":[{"width":1920,"height":1080,"codec_name":"h264"}]}"#;
        assert_eq!(
            parse_video_fingerprint(json),
            Some(VideoFingerprint {
                width: 1920,
                height: 1080,
                codec: "h264".into()
            })
        );
        assert!(parse_video_fingerprint(r#"{"streams":[]}"#).is_none());
        assert!(parse_video_fingerprint(r#"{"streams":[{"width":0,"height":1080}]}"#).is_none());
        assert!(parse_video_fingerprint("not-json").is_none());
    }

    #[test]
    fn probes_hardsub_duration_and_fingerprint_together() {
        let dir = std::env::temp_dir().join(format!(
            "subsync-hardsub-probe-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let json = r#"{"streams":[{"width":1920,"height":1080,"codec_name":"h264"}],"format":{"duration":"600.0"}}"#;
        let fake = write_fake_probe(&dir, "metadata", 0, json);
        let cancel = AtomicBool::new(false);

        let metadata =
            probe_video_hardsub_metadata(&fake, Path::new("ignored.mkv"), &cancel).unwrap();

        assert_eq!(metadata.duration_seconds, Some(600.0));
        assert_eq!(
            metadata.fingerprint,
            Some(VideoFingerprint {
                width: 1920,
                height: 1080,
                codec: "h264".into()
            })
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
