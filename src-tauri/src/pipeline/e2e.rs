//! تست‌های انتها-به-انتهای pipeline (Task 6) — پوشش سناریوهای واقعی با
//! فیکسچرهای موقت و ابزارهای جعلی (ffprobe/ffmpeg/ffsubsync/subsource/7-Zip).
//!
//! هیچ رسانه واقعی استفاده نمی‌شود؛ هر تست در پوشهٔ موقت یکتا اجرا می‌شود و
//! کلید API هیچ‌گاه به مخزن کلید واقعی دست نمی‌زند (تزریق از طریق PipelineIo).
//!
//! اجرا: `cargo test --lib pipeline::e2e`

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::engine::{run_worker, HistoryIo, PipelineIo};
use super::types::{
    ItemArtifacts, ItemOutcome, PendingDecision, PipelineEvent, PipelineInput,
    PipelineItemSnapshot, PipelineSnapshot, PipelineStage, PipelineStatus, PipelineSummary,
    StageStatus,
};
use super::{cancel_active_pipeline, resolve_decision_core, PipelineControl, WorkerCleanup};
use crate::archive::provenance::ProvenanceRegistry;
use crate::settings::{ProcessingPreset, Settings};
use crate::state::{acquire_batch_op, acquire_single_op, AppState, OpsRegistry};

// ---------------------------------------------------------------------------
// فیکسچرها
// ---------------------------------------------------------------------------

/// زیرنویس فارسی معتبر (نسخهٔ اول) — CRLF مثل خروجی واقعی
const SRT_FA_A: &str = "1\r\n00:00:01,000 --> 00:00:04,000\r\nسلام دنیا از نسخهٔ اول\r\n";

/// زیرنویس فارسی معتبر (نسخهٔ دوم — برای سناریوی انتخاب کاربر)
const SRT_FA_B: &str = "1\r\n00:00:01,000 --> 00:00:04,000\r\nسلام دنیا از نسخهٔ دوم\r\n";

const SRT_TOO_LATE: &str = "1\r\n00:00:59,000 --> 00:01:01,000\r\nسلام پس از پایان\r\n";

/// زیرنویس غیرفارسی — برای مسیر review تأییدنشده
const SRT_LATIN: &str = "1\r\n00:00:01,000 --> 00:00:04,000\r\nOnly latin text here\r\n";

/// زیرنویس دیالوگ غنی — ۱۲ cue متنوع؛ کاندیدای قوی برای امتیازدهی Track
const SRT_DIALOGUE: &str = "1\r\n00:00:01,000 --> 00:00:04,000\r\nجملهٔ گفتگوی طبیعی شمارهٔ ۱ با متن کامل فارسی\r\n\r\n2\r\n00:00:05,000 --> 00:00:08,000\r\nخط دوم گفتگوی طبیعی فیلم با ادامهٔ متن\r\n\r\n3\r\n00:00:09,000 --> 00:00:12,000\r\nسطر سوم گفتگو با جملهٔ کامل فارسی\r\n\r\n4\r\n00:00:13,000 --> 00:00:16,000\r\nادامهٔ صحنه با دیالوگ طبیعی و کامل\r\n\r\n5\r\n00:00:17,000 --> 00:00:20,000\r\nجملهٔ پنجم گفتگوی طولانی و طبیعی\r\n\r\n6\r\n00:00:21,000 --> 00:00:24,000\r\nخط شش با متن کامل و معنادار فارسی\r\n\r\n7\r\n00:00:25,000 --> 00:00:28,000\r\nادامهٔ فیلم با جملهٔ هفتم گفتگو\r\n\r\n8\r\n00:00:29,000 --> 00:00:32,000\r\nجملهٔ هشتم دیالوگ طبیعی شخصیت اصلی\r\n\r\n9\r\n00:00:33,000 --> 00:00:36,000\r\nخط نهم گفتگو با متن کامل فارسی\r\n\r\n10\r\n00:00:37,000 --> 00:00:40,000\r\nجملهٔ دهم صحنه با معنای روشن\r\n\r\n11\r\n00:00:41,000 --> 00:00:44,000\r\nخط یازدهم گفتگوی کامل و طبیعی\r\n\r\n12\r\n00:00:45,000 --> 00:00:48,000\r\nپایان صحنه با جملهٔ دوازدهم فارسی\r\n\r\n";

/// زیرنویس تبلیغاتی — cueهای کوتاه تکراری؛ کاندیدای ضعیف برای امتیازدهی Track
const SRT_ADS: &str = "1\r\n00:00:01,000 --> 00:00:02,000\r\nt.me/xyz Ads\r\n\r\n2\r\n00:00:03,000 --> 00:00:04,000\r\nt.me/xyz Ads\r\n";

/// sidecar خراب — بایت‌های غیرمتنِ معتبر
const GARBAGE: &[u8] = &[0xFF, 0xFE, 0x00, 0xC3, 0x28, 0xE2, 0x80, 0x8B, 0x01, 0x02];

/// محتوای عضو آرشیو در fake_subsource — دقیقاً همان SRT_FA_MEMBER آن (LF)
const ARCHIVE_MEMBER_FA: &str = "1\n00:00:01,000 --> 00:00:04,000\nسلام دنیا\n\n2\n00:00:05,000 --> 00:00:08,000\nخط دوم فارسی\n";

/// JSON پروب: دقیقاً یک Track متنی فارسی → استخراج خودکار (بدون تصمیم)
const JSON_ONE_FA: &str = r#"{"streams": [{"index": 2, "codec_name": "subrip", "codec_type": "subtitle", "tags": {"language": "fas", "title": "Persian"}}]}"#;

/// JSON پروب: دو Track متنی فارسی → تصمیم صریح کاربر
const JSON_TWO_FA: &str = r#"{"streams": [{"index": 2, "codec_name": "subrip", "codec_type": "subtitle", "tags": {"language": "fas"}}, {"index": 3, "codec_name": "subrip", "codec_type": "subtitle", "tags": {"language": "fas", "title": "second"}}]}"#;

/// JSON پروب: Track متنی بدون هیچ نشانهٔ فارسی → مسیر review
const JSON_UNTAGGED: &str =
    r#"{"streams": [{"index": 2, "codec_name": "subrip", "codec_type": "subtitle"}]}"#;

/// JSON پروب: بدون زیرنویس داخلی → مسیر sidecar/دانلود
const JSON_NONE: &str = r#"{"streams": []}"#;

/// ffsubsync جعلی — مود از فایل کنارش خوانده می‌شود (کپی اسکریپت تست‌های سینک).
/// پارسر shift-based بدون `for %%A in (%*)` — مسیرهای دارای فاصله را سالم نگه می‌دارد.
const FAKE_FFS_SCRIPT: &str = "@echo off\r\nsetlocal enabledelayedexpansion\r\nset \"MODE=\"\r\nif exist \"%~dp0.fake_ffs_mode\" set /p MODE=<\"%~dp0.fake_ffs_mode\"\r\nset \"OUT=\"\r\nset \"IN=\"\r\nset \"VIDEO=\"\r\n:loop\r\nif \"%~1\"==\"\" goto run\r\nif /i \"%~1\"==\"-i\" goto capi\r\nif /i \"%~1\"==\"-o\" goto capo\r\nif \"%VIDEO%\"==\"\" set \"VIDEO=%~1\"\r\nshift\r\ngoto loop\r\n:capi\r\nshift\r\nset \"IN=%~1\"\r\nshift\r\ngoto loop\r\n:capo\r\nshift\r\nset \"OUT=%~1\"\r\nshift\r\ngoto loop\r\n:run\r\nif \"%MODE%\"==\"success\" goto success\r\nif \"%MODE%\"==\"lowquality\" goto lowquality\r\nif \"%MODE%\"==\"fail\" goto fail\r\nif \"%MODE%\"==\"slow\" goto slow\r\nexit /b 9\r\n\r\n:success\r\ncopy /y \"%IN%\" \"%OUT%\" >nul\r\necho score: 4.20 1>&2\r\necho offset seconds: 1.234 1>&2\r\nexit /b 0\r\n\r\n:lowquality\r\ncopy /y \"%IN%\" \"%OUT%\" >nul\r\necho low-quality alignment (score too low); leaving subtitles unmodified 1>&2\r\necho writing original (unsynced) output to \"%OUT%\" 1>&2\r\nexit /b 0\r\n\r\n:fail\r\necho ffmpeg crashed badly 1>&2\r\nexit /b 3\r\n\r\n:slow\r\ncopy /y \"%IN%\" \"%OUT%\" >nul\r\necho offset seconds: 1.234 1>&2\r\nping -n 31 127.0.0.1 >nul\r\nexit /b 0\r\n";

/// ffprobe جعلی: خروجی هر ویدیو از `<tools>/<stem>.probe.json` خوانده می‌شود.
/// درخواست `format=duration` از `<tools>/<stem>.duration` خوانده می‌شود (اگر
/// موجود باشد) — برای تست گیت طول کشف بین‌فایلی. نبودِ فایل مدت = خروجی خالی
/// (مدت نامعلوم، همان رفتار fail-closed واقعی).
/// توجه: `shift` در cmd مقدار %0 را هم جابه‌جا می‌کند — پس `%~dp0` باید
/// **قبل از حلقه** در متغیر ثبت شود، وگرنه به پوشهٔ ویدیو اشاره می‌کند!
const FAKE_PROBE_SCRIPT: &str = "@echo off\r\nsetlocal\r\nset \"TOOLS=%~dp0\"\r\nset \"VID=\"\r\n:loop\r\nif \"%~1\"==\"\" goto done\r\nif /i \"%~x1\"==\".mkv\" set \"VID=%~n1\"\r\nif /i \"%~x1\"==\".mp4\" set \"VID=%~n1\"\r\nshift\r\ngoto loop\r\n:done\r\necho %* | findstr /C:\"format=duration\" >nul\r\nif errorlevel 1 goto notduration\r\necho %* | findstr /C:\"width,height,codec_name\" >nul\r\nif errorlevel 1 goto duration\r\ngoto metadata\r\n:notduration\r\necho %* | findstr /C:\".subsync-softsub-\" >nul\r\nif not errorlevel 1 goto postprobe\r\necho %* | findstr /C:\"width,height,codec_name\" >nul\r\nif not errorlevel 1 goto fingerprint\r\ntype \"%TOOLS%%VID%.probe.json\"\r\ngoto :eof\r\n:fingerprint\r\necho {\"streams\":[{\"width\":1920,\"height\":1080,\"codec_name\":\"h264\"}]}\r\ngoto :eof\r\n:metadata\r\nif exist \"%TOOLS%%VID%.duration\" goto metadata_duration\r\necho {\"streams\":[{\"width\":1920,\"height\":1080,\"codec_name\":\"h264\"}]}\r\ngoto :eof\r\n:metadata_duration\r\nset /p DURATION=<\"%TOOLS%%VID%.duration\"\r\necho {\"streams\":[{\"width\":1920,\"height\":1080,\"codec_name\":\"h264\"}],\"format\":{\"duration\":\"%DURATION%\"}}\r\ngoto :eof\r\n:postprobe\r\nif exist \"%TOOLS%%VID%.postprobe.json\" type \"%TOOLS%%VID%.postprobe.json\"\r\ngoto :eof\r\n:duration\r\nif exist \"%TOOLS%%VID%.duration\" type \"%TOOLS%%VID%.duration\"\r\nexit /b 0\r\n";

/// ffprobe شمارنده — هر فراخوانی را در `probe_calls.txt` ثبت و به probe اصلی
/// واگذار می‌کند؛ برای سنجش تعداد کاندیداهای بررسی‌شده در کشف بین‌فایلی.
const FAKE_PROBE_COUNT_SCRIPT: &str =
    "@echo off\r\necho call>>\"%~dp0probe_calls.txt\"\r\ncall \"%~dp0fake-ffprobe.cmd\" %*\r\n";

/// ffprobe جعلی کند: ابتدا marker شروع، سپس حلقهٔ محاسباتی kill-able، در پایان JSON.
const FAKE_PROBE_SLOW_SCRIPT: &str = "@echo off\r\nsetlocal\r\nset \"TOOLS=%~dp0\"\r\necho started > \"%TOOLS%probe_started.marker\"\r\nfor /l %%i in (1,1,15000000) do @set /a x=%%i >nul\r\ntype \"%TOOLS%all.probe.json\"\r\n";

/// ffmpeg جعلی: آخرین آرگومان = مقصد؛ محتوا بر اساس mode.
/// توجه: capture ورودی‌ها بدون `call` انجام می‌شود — `shift` داخل زیرروتین
/// `call`-شده آرگومان‌های caller را نمی‌بیند و FIRST خالی می‌ماند.
const FAKE_FFMPEG_SCRIPT: &str = "@echo off\r\nsetlocal EnableDelayedExpansion\r\nset \"TOOLS=%~dp0\"\r\nset \"MODE=success\"\r\nif exist \"%TOOLS%.fake_ffmpeg_mode\" set /p MODE=<\"%TOOLS%.fake_ffmpeg_mode\"\r\nset \"LAST=\"\r\nset \"PNG1=\"\r\nset \"PNG2=\"\r\nset \"PNG3=\"\r\nset \"FIRST=\"\r\nset \"INPUTS=0\"\r\n:loop\r\nif \"%~1\"==\"\" goto run\r\nif /i not \"%~1\"==\"-i\" goto store\r\nshift\r\nset /a INPUTS+=1\r\nif \"%INPUTS%\"==\"1\" set \"FIRST=%~1\"\r\n:store\r\nif /i \"%~x1\"==\".png\" (\r\n  if not defined PNG1 (\r\n    set \"PNG1=%~1\"\r\n  ) else (\r\n    if not \"%~1\"==\"%PNG1%\" (\r\n      if not defined PNG2 (\r\n        set \"PNG2=%~1\"\r\n      ) else (\r\n        if not \"%~1\"==\"%PNG2%\" set \"PNG3=%~1\"\r\n      )\r\n    )\r\n  )\r\n)\r\nset \"LAST=%~1\"\r\nshift\r\ngoto loop\r\n:run\r\nif \"%INPUTS%\"==\"2\" goto mux\r\nif /i \"%MODE%\"==\"fail\" exit /b 3\r\nif /i \"%MODE%\"==\"hardsub\" if defined PNG1 goto hardsub\r\nif /i \"%MODE%\"==\"latin\" goto latin\r\nif /i \"%MODE%\"==\"by-stream\" goto by-stream\r\nif /i \"%MODE%\"==\"dialogue\" goto dialogue\r\ncopy /y \"%TOOLS%fixture_fa.srt\" \"%LAST%\" >nul\r\nexit /b 0\r\n:hardsub\r\nif defined PNG1 copy /y \"%TOOLS%fixture_frame.png\" \"%PNG1%\" >nul\r\nif defined PNG2 copy /y \"%TOOLS%fixture_frame.png\" \"%PNG2%\" >nul\r\nif defined PNG3 copy /y \"%TOOLS%fixture_frame.png\" \"%PNG3%\" >nul\r\nexit /b 0\r\n:latin\r\ncopy /y \"%TOOLS%fixture_latin.srt\" \"%LAST%\" >nul\r\nexit /b 0\r\n:dialogue\r\ncopy /y \"%TOOLS%fixture_dialogue.srt\" \"%LAST%\" >nul\r\nexit /b 0\r\n:by-stream\r\necho %* | findstr /C:\"0:3\" >nul\r\nif not errorlevel 1 (\r\n  copy /y \"%TOOLS%fixture_ads.srt\" \"%LAST%\" >nul\r\n) else (\r\n  copy /y \"%TOOLS%fixture_dialogue.srt\" \"%LAST%\" >nul\r\n)\r\nexit /b 0\r\n:mux\r\necho %* > \"%TOOLS%mux_args.txt\"\r\nif /i \"%MODE%\"==\"mux-fail\" exit /b 9\r\nif /i \"%MODE%\"==\"mux-slow\" (\r\n  echo started > \"%TOOLS%mux_started.marker\"\r\n  ping -n 12 127.0.0.1 >nul\r\n)\r\ncopy /y \"%FIRST%\" \"%LAST%\" >nul\r\n>>\"%LAST%\" echo SOFTSUB-REMUX-MARKER\r\nexit /b 0\r\n";

/// ffmpeg جعلی شمارنده — تعداد فراخوانی‌ها را در `ffmpeg_calls.txt` ثبت می‌کند
/// و محتوای دیالوگ فارسی می‌نویسد. فقط برای تست کش کشف بین‌فایلی.
const FAKE_FFMPEG_COUNT_SCRIPT: &str = "@echo off\r\nsetlocal\r\nset \"TOOLS=%~dp0\"\r\nset \"LAST=\"\r\n:loop\r\nif \"%~1\"==\"\" goto run\r\nset \"LAST=%~1\"\r\nshift\r\ngoto loop\r\n:run\r\necho call>>\"%TOOLS%ffmpeg_calls.txt\"\r\ncopy /y \"%TOOLS%fixture_dialogue.srt\" \"%LAST%\" >nul\r\nexit /b 0\r\n";

// ---------------------------------------------------------------------------
// زیرساخت هارنس
// ---------------------------------------------------------------------------

fn unique_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "subsync-pipeline-e2e-{tag}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// کامپایل یک fake executable از سورس مستقل (الگوی تست‌های آرشیو) — با
/// بازسازی در صورت کهنه‌بودن.
fn compile_fake(src_name: &str, exe_name: &str) -> PathBuf {
    static FAKE_7Z: OnceLock<PathBuf> = OnceLock::new();
    static FAKE_SUB: OnceLock<PathBuf> = OnceLock::new();
    static FAKE_TESS: OnceLock<PathBuf> = OnceLock::new();
    let slot = if src_name.contains("7z") {
        &FAKE_7Z
    } else if src_name.contains("tesseract") {
        &FAKE_TESS
    } else {
        &FAKE_SUB
    };
    slot.get_or_init(|| {
        let manifest_dir = env!("CARGO_MANIFEST_DIR");
        let target_dir = PathBuf::from(manifest_dir).join("target").join("debug");
        fs::create_dir_all(&target_dir).unwrap();
        let exe_path = target_dir.join(exe_name);
        let source_path = PathBuf::from(manifest_dir).join("tests").join(src_name);
        let stale = match (fs::metadata(&exe_path), fs::metadata(&source_path)) {
            (Ok(exe), Ok(src)) => match (exe.modified(), src.modified()) {
                (Ok(exe_time), Ok(src_time)) => src_time > exe_time,
                _ => true,
            },
            _ => true,
        };
        if stale {
            let status = std::process::Command::new("rustc")
                .arg(&source_path)
                .arg("-o")
                .arg(&exe_path)
                .arg("--edition")
                .arg("2021")
                .status();
            assert!(
                status.map(|s| s.success()).unwrap_or(false) && exe_path.exists(),
                "fake executable not found at {exe_path:?}"
            );
        }
        exe_path
    })
    .clone()
}

/// انتخاب کلید API برای تست — هرگز مخزن کلید واقعی لمس نمی‌شود.
enum KeyChoice {
    Missing,
    Present(&'static str),
    StoreError(&'static str),
}

type Resolver = Arc<dyn Fn(&PendingDecision) + Send + Sync>;

/// هارنس هر تست — پوشهٔ موقت + AppState با ابزارهای جعلی.
/// پایان تست (حتی با panic) → پاک‌سازی پوشهٔ فیکسچر (Drop).
struct Harness {
    state: Arc<AppState>,
    /// ریشهٔ فیکسچر (کتابخانهٔ ویدیو در `lib/`)
    dir: PathBuf,
    tools: PathBuf,
}

impl Drop for Harness {
    fn drop(&mut self) {
        // پوشهٔ موقت خودِ تست — هرگز مسیر بیرونی نیست
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Harness {
    fn new(tag: &str) -> Self {
        let dir = unique_dir(tag);
        let tools = dir.join("tools");
        fs::create_dir_all(&tools).unwrap();
        fs::create_dir_all(dir.join("lib")).unwrap();

        let mut settings = Settings::default();

        // ffprobe جعلی per-video + ffmpeg جعلی
        let probe = tools.join("fake-ffprobe.cmd");
        fs::write(&probe, FAKE_PROBE_SCRIPT).unwrap();
        let ffmpeg = tools.join("fake-ffmpeg.cmd");
        fs::write(&ffmpeg, FAKE_FFMPEG_SCRIPT).unwrap();
        fs::write(tools.join("fixture_fa.srt"), SRT_FA_A).unwrap();
        fs::write(tools.join("fixture_latin.srt"), SRT_LATIN).unwrap();
        fs::write(tools.join("fixture_ads.srt"), SRT_ADS).unwrap();
        fs::write(tools.join("fixture_dialogue.srt"), SRT_DIALOGUE).unwrap();
        let frame_fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join("hardsub")
            .join("persian.png");
        let _ = fs::copy(frame_fixture, tools.join("fixture_frame.png"));

        settings.tool_paths.ffprobe = Some(probe.to_string_lossy().into_owned());
        settings.tool_paths.ffmpeg = Some(ffmpeg.to_string_lossy().into_owned());

        let state = Arc::new(AppState {
            settings: Mutex::new(settings),
            library: Mutex::new(Vec::new()),
            last_scan: Mutex::new(None),
            ops: Arc::new(Mutex::new(OpsRegistry::default())),
            archive_provenance: Mutex::new(ProvenanceRegistry::default()),
            pipeline: Mutex::new(None),
            hardsub: Mutex::new(None),
            hardsub_encoder_cache: Mutex::new(None),
            setup_cancel: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            sync_attempts: Mutex::new(std::collections::HashMap::new()),
            watch_status: Arc::new(Mutex::new(crate::watch::WatchStatus::default())),
            watch_handle: Mutex::new(None),
        });
        Harness { state, dir, tools }
    }

    /// تمام سناریوهای قدیمی برای حفظ قرارداد قبلی در حالت sidecar اجرا می‌شوند.
    fn sidecar_mode(tag: &str) -> Self {
        let harness = Self::new(tag);
        harness
            .state
            .settings
            .lock()
            .unwrap()
            .processing
            .subtitle_output_mode = crate::settings::SubtitleOutputMode::Sidecar;
        harness
    }

    /// ffsubsync جعلی با mode مشخص
    fn set_ffs(&self, mode: &str) {
        let ffs = self.tools.join("fake-ffsubsync.cmd");
        fs::write(&ffs, FAKE_FFS_SCRIPT).unwrap();
        fs::write(self.tools.join(".fake_ffs_mode"), mode).unwrap();
        self.state.settings.lock().unwrap().tool_paths.ffsubsync =
            Some(ffs.to_string_lossy().into_owned());
    }

    /// mode استخراج ffmpeg (success | latin | fail)
    fn set_ffmpeg_mode(&self, mode: &str) {
        fs::write(self.tools.join(".fake_ffmpeg_mode"), mode).unwrap();
    }

    /// ffmpeg جعلی شمارنده — هر فراخوانی را می‌شمارد و محتوای دیالوگ می‌نویسد.
    /// برای اثبات «هر ویدیوی کاندیدا در یک run فقط یک‌بار استخراج می‌شود».
    fn set_counting_ffmpeg(&self) {
        let ffmpeg = self.tools.join("counting-ffmpeg.cmd");
        fs::write(&ffmpeg, FAKE_FFMPEG_COUNT_SCRIPT).unwrap();
        self.state.settings.lock().unwrap().tool_paths.ffmpeg =
            Some(ffmpeg.to_string_lossy().into_owned());
    }

    /// ffprobe جعلی شمارنده — تعداد probeها را برای سنجش پوشش کشف می‌شمارد.
    fn set_counting_probe(&self) {
        let probe = self.tools.join("counting-ffprobe.cmd");
        fs::write(&probe, FAKE_PROBE_COUNT_SCRIPT).unwrap();
        self.state.settings.lock().unwrap().tool_paths.ffprobe =
            Some(probe.to_string_lossy().into_owned());
    }

    /// تعداد فراخوانی‌های ffprobe شمارنده در این تست.
    fn probe_calls(&self) -> usize {
        fs::read_to_string(self.tools.join("probe_calls.txt"))
            .map(|s| s.lines().filter(|l| !l.trim().is_empty()).count())
            .unwrap_or(0)
    }

    /// تعداد فراخوانی‌های ffmpeg شمارنده در این تست.
    fn ffmpeg_calls(&self) -> usize {
        fs::read_to_string(self.tools.join("ffmpeg_calls.txt"))
            .map(|s| s.lines().filter(|l| !l.trim().is_empty()).count())
            .unwrap_or(0)
    }

    /// تعداد فراخوانی‌های واقعی Tesseract جعلی — برای اثبات رد شدن OCR.
    fn ocr_calls(&self) -> usize {
        fs::read_dir(self.tools.join("ocr_calls"))
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .filter(|entry| entry.file_name().to_string_lossy().starts_with("ocr-"))
                    .count()
            })
            .unwrap_or(0)
    }

    /// آرگومان‌های ثبت‌شدهٔ آخرین فراخوانی mux جعلی — برای ادعای شکل invocation
    /// (حفظ استریم‌ها / حذف فقط Track جایگزین‌شده).
    fn mux_args(&self) -> Option<String> {
        fs::read_to_string(self.tools.join("mux_args.txt")).ok()
    }

    /// ابزار subsource جعلی + marker mode در ریشهٔ فیکسچر (در مسیر ancestor
    /// staging قرار می‌گیرد تا fake آن را بخواند)
    fn set_subsource_tool(&self, mode: &str) {
        let exe = compile_fake("fake_subsource.rs", "fake_subsource_e2e.exe");
        fs::write(self.dir.join(".fake_mode"), mode).unwrap();
        self.state.settings.lock().unwrap().tool_paths.subsource =
            Some(exe.to_string_lossy().into_owned());
    }

    fn set_seven_zip_tool(&self) {
        let exe = compile_fake("fake_7z.rs", "fake_7z_e2e.exe");
        self.state.settings.lock().unwrap().tool_paths.seven_zip =
            Some(exe.to_string_lossy().into_owned());
    }

    /// فعال‌کردن تشخیص HardSub با Tesseract جعلی؛ فریم‌ها هم از PNG ثابت
    /// ساخته می‌شوند تا wiring خط لوله مستقل از OCR واقعی تست شود.
    fn set_hardsub_detection(&self, mode: &str) {
        let base = compile_fake("fake_tesseract.rs", "fake_tesseract_e2e.exe");
        let exe = self.tools.join("fake_tesseract.exe");
        fs::copy(&base, &exe).unwrap();
        fs::write(self.tools.join(".fake_tesseract_mode"), mode).unwrap();
        let tessdata = self.tools.join("tessdata");
        let _ = fs::create_dir_all(&tessdata);
        let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join("tools")
            .join("tesseract")
            .join("tessdata");
        for model in ["fas.traineddata", "eng.traineddata"] {
            let target = tessdata.join(model);
            if !target.is_file() {
                let _ = fs::copy(source.join(model), &target);
            }
        }
        fs::write(self.tools.join(".fake_ffmpeg_mode"), "hardsub").unwrap();
        self.state.settings.lock().unwrap().tool_paths.tesseract =
            Some(exe.to_string_lossy().into_owned());
    }

    /// ffprobe جعلی کند با marker شروع
    fn set_slow_probe(&self, json: &str) {
        let probe = self.tools.join("fake-ffprobe-slow.cmd");
        fs::write(&probe, FAKE_PROBE_SLOW_SCRIPT).unwrap();
        fs::write(self.tools.join("all.probe.json"), json).unwrap();
        self.state.settings.lock().unwrap().tool_paths.ffprobe =
            Some(probe.to_string_lossy().into_owned());
    }

    /// JSON پروب برای یک ویدیو (بر اساس stem). خروجی postprobe برای بازبینی
    /// اجباری پس از mux نیز نوشته می‌شود: جایگزینی یک Track تعداد را حفظ
    /// می‌کند، افزودن به ویدیوی بدون زیرنویس یک Track جدید می‌دهد.
    fn probe_json(&self, video_path: &Path, json: &str) {
        let stem = video_path.file_stem().unwrap().to_string_lossy();
        fs::write(self.tools.join(format!("{stem}.probe.json")), json).unwrap();
        let post = if json.contains("\"index\": 3") {
            json
        } else {
            JSON_ONE_FA
        };
        self.postprobe_json(video_path, post);
    }

    /// override خروجی ffprobe پس از mux — برای سناریوهای چند Track/شکست بازبینی.
    fn postprobe_json(&self, video_path: &Path, json: &str) {
        let stem = video_path.file_stem().unwrap().to_string_lossy();
        fs::write(self.tools.join(format!("{stem}.postprobe.json")), json).unwrap();
    }

    /// مدت ویدیو برای ffprobe جعلی (بر اساس stem) — لازمهٔ گیت طول کشف.
    fn probe_duration(&self, video_path: &Path, secs: f64) {
        let stem = video_path.file_stem().unwrap().to_string_lossy();
        fs::write(
            self.tools.join(format!("{stem}.duration")),
            format!("{secs}"),
        )
        .unwrap();
    }

    /// ویدیوی جعلی در کتابخانه
    fn video(&self, name: &str) -> PathBuf {
        let path = self.dir.join("lib").join(name);
        fs::write(&path, b"FAKE-VIDEO-BYTES-DO-NOT-TOUCH").unwrap();
        path
    }

    /// sidecar کنار یک ویدیو با محتوای دلخواه
    fn sidecar(&self, video: &Path, suffix: &str, content: &str) -> PathBuf {
        let path = self.sidecar_path(video, suffix);
        fs::write(&path, content).unwrap();
        path
    }

    fn sidecar_path(&self, video: &Path, suffix: &str) -> PathBuf {
        let stem = video.file_stem().unwrap().to_string_lossy();
        video.parent().unwrap().join(format!("{stem}{suffix}"))
    }

    /// sidecar با بایت‌های خراب
    fn sidecar_garbage(&self, video: &Path, suffix: &str) -> PathBuf {
        let stem = video.file_stem().unwrap().to_string_lossy();
        let path = video.parent().unwrap().join(format!("{stem}{suffix}"));
        fs::write(&path, GARBAGE).unwrap();
        path
    }

    fn video_bytes(&self, video: &Path) -> Vec<u8> {
        fs::read(video).unwrap()
    }
}

/// نتیجهٔ یک اجرا
struct Run {
    summary: PipelineSummary,
    /// تصمیم‌های منتشرشده (برای ادعاهای «هیچ تصمیمی نبود» / «دقیقاً یک تصمیم»)
    decisions: Vec<PendingDecision>,
    /// همهٔ رویدادهای منتشرشده به‌ترتیب — برای ادعاهای پیشرفت زنده
    events: Vec<PipelineEvent>,
}

impl Run {
    /// outcome نهایی یک ویدیو
    fn outcome(&self, video: &Path) -> &ItemOutcome {
        let path = video.to_string_lossy();
        self.summary
            .items
            .iter()
            .find(|i| i.video_path == path)
            .unwrap_or_else(|| panic!("آیتم {path} در خلاصه نیست"))
            .outcome
            .as_ref()
            .unwrap_or_else(|| {
                panic!(
                    "آیتم {path} outcome ندارد — counts={:?} stage_status={:?} sync_input={:?}",
                    self.summary.counts,
                    self.summary
                        .items
                        .iter()
                        .find(|i| i.video_path == path)
                        .map(|i| i.stage_status.clone()),
                    self.summary
                        .items
                        .iter()
                        .find(|i| i.video_path == path)
                        .and_then(|i| i.artifacts.sync_input_path.clone()),
                )
            })
    }

    fn artifacts(&self, video: &Path) -> &ItemArtifacts {
        let path = video.to_string_lossy();
        &self
            .summary
            .items
            .iter()
            .find(|i| i.video_path == path)
            .expect("آیتم در خلاصه نیست")
            .artifacts
    }
}

/// انتظار برای برآورده‌شدن شرط روی snapshotِ control منتشرشده.
fn wait_for_snapshot(
    state: &AppState,
    timeout: Duration,
    pred: impl Fn(&PipelineSnapshot) -> bool,
) -> bool {
    let start = Instant::now();
    while start.elapsed() < timeout {
        let snap = state
            .pipeline
            .lock()
            .unwrap()
            .as_ref()
            .map(|c| c.snapshot());
        if let Some(snap) = snap {
            if pred(&snap) {
                return true;
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

/// اجرای کامل pipeline مثل command layer — admission، publish، worker thread،
/// capture رویدادها و resolve تصمیم‌ها. پس از پایان: بدون نشتی رزرو/کنترل.
fn run_pipeline(
    state: Arc<AppState>,
    paths: Vec<String>,
    resolver: Option<Resolver>,
    key: KeyChoice,
    staging_base: Option<PathBuf>,
) -> Run {
    run_pipeline_core(
        state,
        paths,
        Vec::new(),
        resolver,
        key,
        staging_base,
        false,
        None,
        None,
        Vec::new(),
    )
}

/// اجرای pipeline با «زمینهٔ library» اضافی — فقط برای تست کشف بین‌فایلی
/// بدون پردازش خودِ فایل‌های زمینه.
fn run_pipeline_with_context(
    state: Arc<AppState>,
    paths: Vec<String>,
    context_paths: Vec<String>,
    resolver: Option<Resolver>,
    key: KeyChoice,
    staging_base: Option<PathBuf>,
) -> Run {
    run_pipeline_core(
        state,
        paths,
        context_paths,
        resolver,
        key,
        staging_base,
        false,
        None,
        None,
        Vec::new(),
    )
}

/// اجرای pipeline با زیرنویس ارائه‌شده توسط کاربر (فایل/پوشه/ZIP).
fn run_pipeline_with_import(
    state: Arc<AppState>,
    paths: Vec<String>,
    user_subtitles: Vec<String>,
) -> Run {
    run_pipeline_core(
        state,
        paths,
        Vec::new(),
        None,
        KeyChoice::Missing,
        None,
        false,
        None,
        None,
        user_subtitles,
    )
}

/// نسخهٔ کامل — حالت خودکار و مقصد گزارش batch برای سناریوهای فاز اتوماسیون.
/// هارنس تست است؛ تعداد آرگومان‌ها عمداً صریح نگه داشته می‌شود.
#[allow(clippy::too_many_arguments)]
fn run_pipeline_core(
    state: Arc<AppState>,
    paths: Vec<String>,
    context_paths: Vec<String>,
    resolver: Option<Resolver>,
    key: KeyChoice,
    staging_base: Option<PathBuf>,
    auto_mode: bool,
    report_dir: Option<PathBuf>,
    history: Option<(PathBuf, Option<String>)>,
    user_subtitles: Vec<String>,
) -> Run {
    // admission اتمیک — همان مسیر start_pipeline
    let guard = acquire_batch_op(&state.ops).expect("admission باید موفق باشد");
    let run_id = format!("run-e2e-{}", std::process::id());
    let control = Arc::new(PipelineControl::from_guard(
        &guard,
        run_id.clone(),
        "تست e2e",
    ));
    {
        let mut published = state.pipeline.lock().unwrap();
        *published = Some(Arc::clone(&control));
    }

    let events: Arc<Mutex<Vec<PipelineEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let input = PipelineInput::Files {
        paths,
        context_paths,
        user_subtitles,
    };

    // تصمیم باز فقط داخل snapshotِ رویداد State می‌آید (بدون رویداد Decision
    // جداگانه) — resolver با dedup روی تصمیم‌های قبلاً پاسخ‌داده صدا زده می‌شود.
    let seen_decisions: Arc<Mutex<std::collections::HashSet<String>>> =
        Arc::new(Mutex::new(std::collections::HashSet::new()));

    let events_for_sink = Arc::clone(&events);
    let seen_for_sink = Arc::clone(&seen_decisions);
    let sink = Arc::new(Mutex::new(Box::new(move |event: PipelineEvent| {
        let pending = match &event {
            PipelineEvent::State { snapshot } => snapshot.pending_decision.clone(),
            _ => None,
        };
        events_for_sink.lock().unwrap().push(event);
        // resolve تصمیم از داخل مسیر رویداد — مثل فرانت واقعی
        if let (Some(res), Some(dec)) = (&resolver, pending) {
            let fresh = seen_for_sink
                .lock()
                .unwrap()
                .insert(dec.decision_id.clone());
            if fresh {
                res(&dec);
            }
        }
    }) as Box<dyn FnMut(PipelineEvent) + Send>));

    let key_fn: Arc<dyn Fn() -> Result<Option<String>, String> + Send + Sync> = match key {
        KeyChoice::Missing => Arc::new(|| Ok(None)),
        KeyChoice::Present(k) => Arc::new(move || Ok(Some(k.to_string()))),
        KeyChoice::StoreError(e) => Arc::new(move || Err(e.to_string())),
    };

    let state_for_worker = Arc::clone(&state);
    let handle = std::thread::spawn(move || {
        let io = PipelineIo {
            key_provider: &*key_fn,
            staging_base: staging_base.as_deref(),
            report_dir: report_dir.as_deref(),
            auto_mode,
            provider_search: None,
            history: history.as_ref().map(|(dir, retry_of)| HistoryIo {
                dir,
                retry_of: retry_of.clone(),
            }),
        };
        let cleanup = WorkerCleanup::new(&state_for_worker, run_id, guard);
        run_worker(&state_for_worker, &control, cleanup, input, &sink, &io);
    });
    handle.join().expect("worker نباید panic کند");

    // تضمین‌های سطح هارنس در هر سناریو: بدون نشتی رزرو و بدون control باقی‌مانده
    assert!(
        acquire_batch_op(&state.ops).is_ok(),
        "رزرو pipeline باید پس از پایان آزاد شده باشد"
    );
    assert!(
        state.pipeline.lock().unwrap().is_none(),
        "control باید پس از پایان حذف شده باشد"
    );

    let mut decisions = Vec::new();
    let (summary, captured) = {
        let evs = events.lock().unwrap();
        let mut seen_ids = std::collections::HashSet::new();
        for e in evs.iter() {
            if let PipelineEvent::State { snapshot } = e {
                if let Some(dec) = &snapshot.pending_decision {
                    if seen_ids.insert(dec.decision_id.clone()) {
                        decisions.push(dec.clone());
                    }
                }
            }
        }
        let summary = evs
            .iter()
            .find_map(|e| match e {
                PipelineEvent::Done { summary } => Some(summary.clone()),
                _ => None,
            })
            .expect("رویداد Done باید صادر شده باشد");
        (summary, evs.clone())
    };
    Run {
        summary,
        decisions,
        events: captured,
    }
}

fn placed_path(video: &Path) -> PathBuf {
    video.parent().unwrap().join(format!(
        "{}.srt",
        video.file_stem().unwrap().to_string_lossy()
    ))
}

fn extracted_path(video: &Path) -> PathBuf {
    video.parent().unwrap().join(format!(
        "{}.fa.srt",
        video.file_stem().unwrap().to_string_lossy()
    ))
}

/// عکس‌برداری کامل از فایل‌های یک پوشه (نام نسبی → بایت‌ها) برای اثبات
/// دست‌نخورده ماندن فایل‌ها و نبود خروجی تکراری.
fn file_tree(root: &Path) -> std::collections::BTreeMap<String, Vec<u8>> {
    fn visit(root: &Path, dir: &Path, out: &mut std::collections::BTreeMap<String, Vec<u8>>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_dir() {
                visit(root, &path, out);
            } else if file_type.is_file() {
                let rel = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .into_owned();
                out.insert(rel, fs::read(&path).unwrap_or_default());
            }
        }
    }
    let mut out = std::collections::BTreeMap::new();
    visit(root, root, &mut out);
    out
}

fn assert_no_softsub_workspace(video: &Path) {
    let leftovers: Vec<String> = fs::read_dir(video.parent().unwrap())
        .unwrap()
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.starts_with(".subsync-softsub-").then_some(name)
        })
        .collect();
    assert!(
        leftovers.is_empty(),
        "پوشهٔ موقت SoftSub نباید باقی بماند: {leftovers:?}"
    );
}

// ---------------------------------------------------------------------------
// سناریوهای جدید خروجی SoftSub (حالت پیش‌فرض)
// ---------------------------------------------------------------------------

#[test]
fn default_mode_embedded_persian_track_becomes_softsub_without_sidecars() {
    let h = Harness::new("softsub-embedded");
    h.set_ffs("success");
    h.set_ffmpeg_mode("success");
    let video = h.video("Show.S01E01.mkv");
    h.probe_json(&video, JSON_ONE_FA);
    let before = h.video_bytes(&video);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Missing,
        None,
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    match run.outcome(&video) {
        ItemOutcome::SoftSubbed { video_path } => {
            assert_eq!(Path::new(video_path), video.as_path());
        }
        other => panic!("انتظار SoftSubbed، دریافت: {other:?}"),
    }
    let after = h.video_bytes(&video);
    assert_ne!(after, before, "خروجی SoftSub باید جایگزین فایل اصلی شود");
    assert!(
        after
            .windows(b"SOFTSUB-REMUX-MARKER".len())
            .any(|window| window == b"SOFTSUB-REMUX-MARKER"),
        "نشانگر remux باید داخل فایل نهایی باشد"
    );
    assert!(
        !placed_path(&video).exists(),
        "نباید sidecar سینک‌شده ساخته شود"
    );
    assert!(
        !extracted_path(&video).exists(),
        "فایل استخراج موقت پس از mux موفق پاک می‌شود"
    );
    assert_eq!(run.summary.counts.softsubbed, 1);
    assert!(run.decisions.is_empty());
    // Track داخلی (index 2) باید حذف و نسخهٔ سینک‌شده جایگزین شود — بدون Track فارسی تکراری
    let args = h.mux_args().expect("mux جعلی باید فراخوانی شود");
    assert!(
        args.contains("-0:2"),
        "mux باید فقط Track داخلی فارسی را حذف کند: {args}"
    );
    assert!(
        args.contains("1:0"),
        "زیرنویس سینک‌شده باید ورودی دوم باشد: {args}"
    );
}

#[test]
fn default_mode_downloads_missing_persian_subtitle_and_softsubs_mp4() {
    let h = Harness::new("softsub-download");
    h.set_ffs("success");
    h.set_ffmpeg_mode("success");
    h.set_subsource_tool("write-manifest-archives");
    h.set_seven_zip_tool();
    let video = h.video("Show.S01E02.mp4");
    h.probe_json(&video, JSON_NONE);
    let before = h.video_bytes(&video);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Present("k-test"),
        Some(h.dir.clone()),
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert!(matches!(
        run.outcome(&video),
        ItemOutcome::SoftSubbed { .. }
    ));
    let after = h.video_bytes(&video);
    assert_ne!(after, before);
    assert!(after
        .windows(b"SOFTSUB-REMUX-MARKER".len())
        .any(|window| window == b"SOFTSUB-REMUX-MARKER"));
    assert!(!placed_path(&video).exists());
    assert!(!extracted_path(&video).exists());
    assert_eq!(run.summary.counts.downloaded, 1);
    assert_eq!(run.summary.counts.archives_placed, 1);
    assert_eq!(run.summary.counts.softsubbed, 1);
    // بدون Track داخلی فارسی، همهٔ استریم‌های قبلی حفظ می‌شوند — هیچ حذفی نباید
    let args = h.mux_args().expect("mux جعلی باید فراخوانی شود");
    assert!(
        !args.contains("-0:"),
        "بدون Track داخلی هیچ استریمی نباید حذف شود: {args}"
    );
    assert!(args.contains("1:0"), "زیرنویس باید ورودی دوم باشد: {args}");
}

#[test]
fn failed_softsub_remux_preserves_original_video_and_recovery_inputs() {
    let h = Harness::new("softsub-fail");
    h.set_ffs("success");
    h.set_ffmpeg_mode("mux-fail");
    let video = h.video("Show.S01E03.mkv");
    h.probe_json(&video, JSON_ONE_FA);
    let before = h.video_bytes(&video);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Missing,
        None,
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    match run.outcome(&video) {
        ItemOutcome::Failed { reason } => assert!(reason.contains("SoftSub")),
        other => panic!("انتظار شکست SoftSub، دریافت: {other:?}"),
    }
    assert_eq!(
        h.video_bytes(&video),
        before,
        "فایل اصلی در شکست mux باید دست‌نخورده بماند"
    );
    assert!(
        extracted_path(&video).exists(),
        "ورودی استخراج‌شده برای بازیابی حفظ می‌شود"
    );
    assert!(run.artifacts(&video).sync_candidate_path.is_some());
}

/// حتی اگر FFmpeg با کد صفر برگردد، خروجی بدون زیرنویس فارسی نباید نصب شود.
#[test]
fn failed_post_mux_validation_preserves_original_video() {
    let h = Harness::new("softsub-postprobe-fail");
    h.set_ffs("success");
    h.set_ffmpeg_mode("success");
    let video = h.video("Show.S01E10.mkv");
    h.probe_json(&video, JSON_ONE_FA);
    h.postprobe_json(&video, JSON_NONE);
    let before = h.video_bytes(&video);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Missing,
        None,
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    match run.outcome(&video) {
        ItemOutcome::Failed { reason } => {
            assert!(reason.contains("بازبینی خروجی SoftSub"), "{reason}");
        }
        other => panic!("انتظار شکست بازبینی SoftSub، دریافت: {other:?}"),
    }
    assert_eq!(
        h.video_bytes(&video),
        before,
        "خروجی تأییدنشده هرگز نباید جای فایل اصلی را بگیرد"
    );
    assert!(!placed_path(&video).exists());
    assert_no_softsub_workspace(&video);
}

#[test]
fn cancel_during_softsub_mux_leaves_original_video_untouched() {
    let h = Harness::new("softsub-cancel");
    h.set_ffs("success");
    h.set_ffmpeg_mode("mux-slow");
    let video = h.video("Show.S01E04.mkv");
    h.probe_json(&video, JSON_ONE_FA);
    let before = h.video_bytes(&video);

    let st = Arc::clone(&h.state);
    let marker = h.tools.join("mux_started.marker");
    let watcher = std::thread::spawn(move || {
        let start = Instant::now();
        while !marker.exists() && start.elapsed() < Duration::from_secs(30) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(marker.exists(), "فرایند remux باید شروع شده باشد");
        assert!(cancel_active_pipeline(&st).expect("لغو"));
    });

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Missing,
        None,
    );
    watcher.join().expect("watcher");

    assert_eq!(run.summary.status, PipelineStatus::Cancelled);
    assert!(matches!(run.outcome(&video), ItemOutcome::Cancelled));
    assert_eq!(
        h.video_bytes(&video),
        before,
        "لغو حین mux نباید فایل اصلی را تغییر دهد"
    );
    assert!(!placed_path(&video).exists());
}

/// SoftSub با sidecar از قبل سینک‌شده: در تضاد با حالت sidecar (AlreadySynced)،
/// نسخهٔ سینک‌شدهٔ موجود به‌عنوان ورودی سینک استفاده و داخل ویدیو قرار می‌گیرد؛
/// فایل کاربر حفظ می‌شود و هیچ Track داخلی‌ای حذف نمی‌شود (ویدیو Track ندارد).
#[test]
fn softsub_with_already_synced_sidecar_muxes_it_without_sidecar_outcome() {
    let h = Harness::new("softsub-presynced");
    h.set_ffs("success");
    h.set_ffmpeg_mode("success");
    let video = h.video("Show.S01E08.mkv");
    h.probe_json(&video, JSON_NONE);
    let sub = h.sidecar(&video, ".fa.synced.srt", SRT_FA_A);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Missing,
        None,
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert!(matches!(
        run.outcome(&video),
        ItemOutcome::SoftSubbed { .. }
    ));
    assert_eq!(
        run.summary.counts.already_synced, 0,
        "در SoftSub نباید AlreadySynced بماند"
    );
    assert_eq!(
        fs::read(&sub).unwrap(),
        SRT_FA_A.as_bytes(),
        "sidecar کاربر حفظ شود"
    );
    let after = h.video_bytes(&video);
    assert!(after
        .windows(b"SOFTSUB-REMUX-MARKER".len())
        .any(|w| w == b"SOFTSUB-REMUX-MARKER"));
    let args = h.mux_args().expect("mux جعلی باید فراخوانی شود");
    assert!(
        !args.contains("-0:"),
        "بدون Track داخلی هیچ استریمی حذف نمی‌شود: {args}"
    );
    assert_eq!(run.summary.counts.softsubbed, 1);
    assert!(run.decisions.is_empty());
}

/// سناریوی مسیرهای ویندوز با فاصله و نویسه‌های فارسی — کل چرخهٔ SoftSub باید
/// بدون هیچ خطای مسیری کار کند (آرگومان‌ها هرگز از shell عبور نمی‌کنند).
#[test]
fn softsub_handles_windows_paths_with_spaces_and_persian_characters() {
    let h = Harness::new("softsub-persian-path");
    h.set_ffs("success");
    h.set_ffmpeg_mode("success");
    let subdir = h.dir.join("lib").join("نمونه نمایش فصل ۱ - HD");
    fs::create_dir_all(&subdir).unwrap();
    let video = subdir.join("Show.S01E09.mkv");
    fs::write(&video, b"FAKE-VIDEO-BYTES-DO-NOT-TOUCH").unwrap();
    h.probe_json(&video, JSON_ONE_FA);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Missing,
        None,
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    match run.outcome(&video) {
        ItemOutcome::SoftSubbed { video_path } => {
            assert_eq!(Path::new(video_path), video.as_path());
        }
        other => panic!("انتظار SoftSubbed، دریافت: {other:?}"),
    }
    let after = h.video_bytes(&video);
    assert!(
        after
            .windows(b"SOFTSUB-REMUX-MARKER".len())
            .any(|w| w == b"SOFTSUB-REMUX-MARKER"),
        "نشانگر remux باید داخل فایل نهایی باشد"
    );
    assert!(!placed_path(&video).exists());
    assert!(!extracted_path(&video).exists());
    assert_eq!(run.summary.counts.softsubbed, 1);
}

/// SoftSub با sidecar موجود کاربر: sidecar حفظ می‌شود (هرگز حذف نمی‌شود)،
/// ویدیو remux می‌شود و Track داخلی فارسی یکتا جایگزین می‌شود — بدون Track تکراری.
#[test]
fn softsub_with_existing_sidecar_preserves_user_file_and_replaces_embedded_track() {
    let h = Harness::new("softsub-sidecar");
    h.set_ffs("success");
    h.set_ffmpeg_mode("success");
    let video = h.video("Show.S01E05.mkv");
    h.probe_json(&video, JSON_ONE_FA);
    let sub = h.sidecar(&video, ".fa.srt", SRT_FA_A);
    let before = h.video_bytes(&video);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Missing,
        None,
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert!(matches!(
        run.outcome(&video),
        ItemOutcome::SoftSubbed { .. }
    ));
    // فایل کاربر دست‌نخورده می‌ماند — حتی پس از mux موفق
    assert_eq!(
        fs::read(&sub).unwrap(),
        SRT_FA_A.as_bytes(),
        "sidecar کاربر حفظ شود"
    );
    let after = h.video_bytes(&video);
    assert_ne!(after, before, "ویدیو باید با نسخهٔ remux جایگزین شود");
    assert!(after
        .windows(b"SOFTSUB-REMUX-MARKER".len())
        .any(|w| w == b"SOFTSUB-REMUX-MARKER"));
    // Track داخلی یکتا (index 2) جایگزین می‌شود — بدون Track فارسی تکراری
    let args = h.mux_args().expect("mux جعلی باید فراخوانی شود");
    assert!(
        args.contains("-0:2"),
        "Track داخلی باید جایگزین شود: {args}"
    );
    assert_eq!(run.summary.counts.softsubbed, 1);
    assert!(
        run.decisions.is_empty(),
        "با sidecar موجود هیچ تصمیمی لازم نیست"
    );
}

/// چند Track داخلی فارسی هم‌امتیاز + sidecar موجود: سیاست خودکار حدس نمی‌زند —
/// آیتم صادقانه «نیازمند بررسی» می‌شود؛ ویدیو و sidecar دست‌نخورده می‌مانند.
#[test]
fn softsub_with_ambiguous_embedded_tracks_becomes_needs_review() {
    let h = Harness::new("softsub-ambiguous");
    h.set_ffs("success");
    h.set_ffmpeg_mode("success");
    let video = h.video("Show.S01E06.mkv");
    h.probe_json(&video, JSON_TWO_FA);
    let sub = h.sidecar(&video, ".fa.srt", SRT_FA_A);
    let before = h.video_bytes(&video);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Missing,
        None,
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert!(run.decisions.is_empty(), "سیاست خودکار مانع تصمیم نمی‌سازد");
    assert!(matches!(
        run.outcome(&video),
        ItemOutcome::NeedsReview { .. }
    ));
    assert_eq!(
        fs::read(&sub).unwrap(),
        SRT_FA_A.as_bytes(),
        "sidecar کاربر حفظ شود"
    );
    assert_eq!(
        h.video_bytes(&video),
        before,
        "ویدیو بدون انتخاب قطعی دست‌نخورده می‌ماند"
    );
    assert!(
        h.mux_args().is_none(),
        "بدون انتخاب قطعی mux نباید اجرا شود"
    );
    assert_eq!(run.summary.counts.needs_review, 1);
}

/// SoftSub برای Track بدون تگ با محتوای فارسی قطعی — سیاست خودکار همان Track را
/// با امتیازدهی محتوا انتخاب و جایگزین می‌کند (تنها کاندیدای با شواهد فارسی).
#[test]
fn softsub_untagged_track_with_persian_content_is_auto_picked() {
    let h = Harness::new("softsub-untagged");
    h.set_ffs("success");
    // محتوای استخراج باید cue کافی برای گیت کیفیت امتیازدهی داشته باشد
    h.set_ffmpeg_mode("dialogue");
    let video = h.video("Show.S01E07.mkv");
    h.probe_json(&video, JSON_UNTAGGED);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Missing,
        None,
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert!(run.decisions.is_empty(), "انتخاب قطعی بدون مانع تصمیم");
    assert!(matches!(
        run.outcome(&video),
        ItemOutcome::SoftSubbed { .. }
    ));
    // Track بدون تگ (index 2) به‌صورت خودکار جایگزین می‌شود
    let args = h.mux_args().expect("mux جعلی باید فراخوانی شود");
    assert!(
        args.contains("-0:2"),
        "Track با محتوای فارسی تأییدشده باید جایگزین شود: {args}"
    );
    // فایل استخراجِ موقتِ همین اجرا پس از mux موفق پاک می‌شود
    assert!(!extracted_path(&video).exists());
    assert_eq!(run.summary.counts.softsubbed, 1);
}

// ---------------------------------------------------------------------------
// سناریوهای محتوایی (۱ تا ۱۳، ۱۸ تا ۲۲)
// ---------------------------------------------------------------------------

/// سناریو ۱+۱۲: ویدیو با Track فارسی معتبر → استخراج خودکار → سینک → جانمایی.
#[test]
fn embedded_valid_persian_track_is_extracted_synced_and_placed() {
    let h = Harness::sidecar_mode("embedded-fa");
    h.set_ffs("success");
    h.set_ffmpeg_mode("success");
    let video = h.video("Show.S01E01.mkv");
    h.probe_json(&video, JSON_ONE_FA);
    let before = h.video_bytes(&video);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Missing,
        None,
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    match run.outcome(&video) {
        ItemOutcome::Synced { output_path } => {
            assert_eq!(
                Path::new(output_path),
                placed_path(&video),
                "مسیر جانمایی باید کنار ویدیو باشد"
            );
        }
        other => panic!("انتظار Synced، دریافت: {other:?}"),
    }
    // جانمایی واقعی + محتوای سینک‌شده = محتوای زیرنویس منبع
    assert_eq!(fs::read(placed_path(&video)).unwrap(), SRT_FA_A.as_bytes());
    // ویدیوی اصلی دست‌نخورده
    assert_eq!(h.video_bytes(&video), before, "ویدیوی اصلی نباید تغییر کند");
    // ورودی موقت استخراج‌شده (`<stem>.fa.srt`) پس از جانمایی موفق پاک شده
    // و فقط خروجی نهایی `<stem>.srt` باقی می‌ماند.
    assert!(
        !extracted_path(&video).exists(),
        "ورودی موقت .fa.srt نباید کنار خروجی نهایی باقی بماند"
    );
    assert_eq!(run.summary.counts.synced, 1);
    assert!(run.summary.counts.extracted >= 1);
    // هیچ تصمیمی لازم نبوده
    assert!(run.decisions.is_empty(), "سناریوی تک‌تراک نباید تصمیم بگیرد");
}

/// سناریو ۲: Track بدون نشانه با محتوای فارسی → امتیازدهی محتوا، انتخاب خودکار.
#[test]
fn untagged_track_with_persian_content_is_auto_selected() {
    let h = Harness::sidecar_mode("untagged-review");
    h.set_ffs("success");
    // محتوای استخراج باید cue کافی برای گیت کیفیت امتیازدهی داشته باشد
    h.set_ffmpeg_mode("dialogue");
    let video = h.video("Show.S01E02.mkv");
    h.probe_json(&video, JSON_UNTAGGED);
    let before = h.video_bytes(&video);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Missing,
        None,
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert!(run.decisions.is_empty(), "انتخاب قطعی بدون مانع تصمیم");
    assert!(matches!(run.outcome(&video), ItemOutcome::Synced { .. }));
    // ورودی موقت `.fa.srt` پس از سینک موفق حذف و فقط `<stem>.srt` جانمایی می‌شود.
    assert!(
        !extracted_path(&video).exists(),
        "ورودی موقت .fa.srt نباید باقی بماند"
    );
    assert_eq!(
        fs::read(placed_path(&video)).unwrap(),
        SRT_DIALOGUE.as_bytes()
    );
    assert_eq!(h.video_bytes(&video), before);
}

/// سناریو ۳: دقیقاً یک sidecar معتبر → بدون هیچ تصمیم، سینک خودکار.
#[test]
fn single_valid_sidecar_syncs_without_any_decision() {
    let h = Harness::sidecar_mode("single-sidecar");
    h.set_ffs("success");
    h.set_ffmpeg_mode("success");
    let video = h.video("Show.S01E03.mkv");
    h.probe_json(&video, JSON_NONE);
    let sub = h.sidecar(&video, ".fa.srt", SRT_FA_A);
    let before = h.video_bytes(&video);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Missing,
        None,
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert!(run.decisions.is_empty(), "یک کاندیدا نباید تصمیم بگیرد");
    assert!(matches!(run.outcome(&video), ItemOutcome::Synced { .. }));
    assert_eq!(fs::read(placed_path(&video)).unwrap(), SRT_FA_A.as_bytes());
    assert_eq!(
        fs::read(&sub).unwrap(),
        SRT_FA_A.as_bytes(),
        "sidecar اصلی دست‌نخورده"
    );
    assert_eq!(h.video_bytes(&video), before);
    assert_eq!(
        run.summary.counts.needs_api_key, 0,
        "با sidecar معتبر دانلودی نباید رخ دهد"
    );
}

/// خروجی نهایی جدید `<stem>.srt` با محتوای فارسی معتبر در اجرای بعدی باید
/// به‌عنوان «از قبل آماده» شناخته شود و بازنویسی/سینک دوباره رخ ندهد.
#[test]
fn existing_exact_srt_sidecar_is_already_synced_and_preserved() {
    let h = Harness::sidecar_mode("exact-srt-already");
    h.set_ffs("success");
    h.set_ffmpeg_mode("success");
    let video = h.video("Show.S01E31.mkv");
    h.probe_json(&video, JSON_NONE);
    h.probe_duration(&video, 40.0);
    let existing = video.parent().unwrap().join("Show.S01E31.srt");
    fs::write(&existing, SRT_FA_A).unwrap();
    let before_video = h.video_bytes(&video);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Missing,
        None,
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert!(matches!(run.outcome(&video), ItemOutcome::AlreadySynced));
    assert_eq!(run.summary.counts.already_synced, 1);
    assert_eq!(run.summary.counts.synced, 0);
    assert_eq!(fs::read_to_string(&existing).unwrap(), SRT_FA_A);
    assert_eq!(h.video_bytes(&video), before_video);
}

#[test]
fn existing_synced_sidecar_past_duration_needs_review_without_overwrite() {
    let h = Harness::sidecar_mode("existing-sidecar-past-duration");
    let video = h.video("Show.S01E32.mkv");
    h.probe_json(&video, JSON_NONE);
    h.probe_duration(&video, 40.0);
    let original = h.sidecar(&video, ".fa.srt", SRT_FA_A);
    let suspicious = h.sidecar(&video, ".fa.synced.srt", SRT_TOO_LATE);
    let original_before = fs::read(&original).unwrap();
    let suspicious_before = fs::read(&suspicious).unwrap();
    let video_before = h.video_bytes(&video);
    let output = h.sidecar_path(&video, ".srt");

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Missing,
        None,
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert!(matches!(
        run.outcome(&video),
        ItemOutcome::NeedsReview { reason } if reason.contains("فراتر می‌رود")
    ));
    assert_eq!(run.summary.counts.already_synced, 0);
    assert_eq!(run.summary.counts.needs_review, 1);
    assert_eq!(run.summary.counts.synced, 0);
    assert_eq!(fs::read(&original).unwrap(), original_before);
    assert_eq!(fs::read(&suspicious).unwrap(), suspicious_before);
    assert_eq!(h.video_bytes(&video), video_before);
    assert!(!output.exists(), "suspicious output must not be replaced");
}

/// سناریو ۴: دو sidecar معتبر → تصمیم صریح؛ انتخاب کاربر سینک می‌شود.
#[test]
fn multiple_equal_sidecars_become_needs_review() {
    let h = Harness::sidecar_mode("multi-sidecar");
    h.set_ffs("success");
    h.set_ffmpeg_mode("success");
    let video = h.video("Show.S01E04.mkv");
    h.probe_json(&video, JSON_NONE);
    let first = h.sidecar(&video, ".fa.srt", SRT_FA_A);
    let second = h.sidecar(&video, ".fa.1.srt", SRT_FA_B);
    let before = h.video_bytes(&video);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Missing,
        None,
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert!(run.decisions.is_empty(), "سیاست خودکار مانع تصمیم نمی‌سازد");
    assert!(matches!(
        run.outcome(&video),
        ItemOutcome::NeedsReview { .. }
    ));
    // دو کاندیدای هم‌امتیاز → هیچ‌کدام استفاده و هیچ‌کدام بازنویسی نمی‌شوند
    assert_eq!(fs::read(&first).unwrap(), SRT_FA_A.as_bytes());
    assert_eq!(fs::read(&second).unwrap(), SRT_FA_B.as_bytes());
    assert!(!placed_path(&video).exists());
    assert_eq!(h.video_bytes(&video), before);
    assert_eq!(run.summary.counts.needs_review, 1);
}

/// سناریو ۵: sidecar خراب → تعارض تایپ‌شده؛ هرگز استفاده و هرگز بازنویسی نمی‌شود.
#[test]
fn corrupted_sidecar_is_reported_as_conflict_and_never_used() {
    let h = Harness::new("corrupt-sidecar");
    h.set_ffs("success");
    h.set_subsource_tool("write-manifest-archives");
    let video = h.video("Show.S01E05.mkv");
    h.probe_json(&video, JSON_NONE);
    let bad = h.sidecar_garbage(&video, ".fa.srt");
    let before = h.video_bytes(&video);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Present("k-test"),
        Some(h.dir.clone()),
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert!(matches!(run.outcome(&video), ItemOutcome::Skipped { .. }));
    assert!(
        !run.artifacts(&video).sidecar_conflicts.is_empty(),
        "تعارض sidecar باید ساختاریافته گزارش شود"
    );
    assert_eq!(
        fs::read(&bad).unwrap(),
        GARBAGE,
        "فایل خراب باید دست‌نخورده بماند"
    );
    assert_eq!(h.video_bytes(&video), before);
    assert_eq!(
        run.summary.counts.downloaded, 0,
        "با تعارض sidecar دانلود نباید رخ دهد"
    );
}

/// سناریو ۶+۹: دانلود موفق → آرشیو با یک عضو منطبق → استخراج → سینک → جانمایی.
#[test]
fn download_success_flows_through_archive_to_placed_sync() {
    let h = Harness::sidecar_mode("download-ok");
    h.set_ffs("success");
    h.set_subsource_tool("write-manifest-archives");
    h.set_seven_zip_tool();
    let video = h.video("Show.S01E06.mkv");
    h.probe_json(&video, JSON_NONE);
    let before = h.video_bytes(&video);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Present("k-test"),
        Some(h.dir.clone()),
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert_eq!(run.summary.counts.downloaded, 1);
    assert_eq!(run.summary.counts.archives_placed, 1);
    assert_eq!(run.summary.counts.synced, 1);
    assert!(matches!(run.outcome(&video), ItemOutcome::Synced { .. }));
    // محتوای جانمایی‌شده از عضو آرشیو آمده (همان محتوای fake_subsource)
    assert_eq!(
        fs::read(placed_path(&video)).unwrap(),
        ARCHIVE_MEMBER_FA.as_bytes()
    );
    // هیچ فایلی دور ریخته نشده: مسیرهای staging گزارش شده‌اند
    assert!(
        !run.summary.staged_paths.is_empty(),
        "ریشه‌های staging باید برای بازیابی گزارش شوند"
    );
    assert_eq!(h.video_bytes(&video), before);
}

/// سناریو ۷: بدون API key → دانلود ناشناس با sub-rs → آرشیو → سینک → جانمایی.
/// کلید دیگر گِیت نیست؛ نبود آن مسیر دانلود را نمی‌بندد.
#[test]
fn missing_api_key_downloads_anonymously_and_syncs() {
    let h = Harness::sidecar_mode("no-key-anonymous");
    h.set_ffs("success");
    h.set_subsource_tool("write-manifest-archives");
    h.set_seven_zip_tool();
    let video = h.video("Show.S01E07.mkv");
    h.probe_json(&video, JSON_NONE);
    let before = h.video_bytes(&video);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Missing,
        Some(h.dir.clone()),
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert_eq!(
        run.summary.counts.needs_api_key, 0,
        "با دانلود ناشناس دیگر نباید NeedsApiKey تولید شود"
    );
    assert_eq!(run.summary.counts.downloaded, 1);
    assert_eq!(run.summary.counts.synced, 1);
    assert!(matches!(run.outcome(&video), ItemOutcome::Synced { .. }));
    assert!(
        !run.summary.staged_paths.is_empty(),
        "ریشه‌های staging باید برای بازیابی گزارش شوند"
    );
    assert_eq!(h.video_bytes(&video), before);
}

/// سناریو ۷c: نام فایل/گروه رلیز به‌تنهایی نباید حکم هاردساب بدهد.
/// detector تصویری در این نسخه در دسترس نیست؛ آیتم باید مسیر معمول را
/// طی کند و صرفاً به‌خاطر نام Hardsubbed نشود.
#[test]
fn hardsub_name_hint_alone_does_not_skip_video() {
    let h = Harness::new("hardsub-name-only");
    h.set_ffs("success");
    h.set_subsource_tool("fail-only");
    h.set_seven_zip_tool();
    let video = h.video("Show.S01E09.1080p.WEB-DL.Farsi.Sub.Film2Media.mkv");
    h.probe_json(&video, JSON_NONE);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Missing,
        Some(h.dir.clone()),
    );

    assert_eq!(run.summary.counts.hardsubbed, 0);
    assert!(
        !matches!(run.outcome(&video), ItemOutcome::Hardsubbed),
        "نام فایل شاهد تصویری هاردساب نیست"
    );
}

/// نام فایل قابل‌اعتماد HardSub/Hardsubbed باید بدون هیچ فراخوانی OCR
/// هاردساب را تأیید کند — حتی وقتی detector در دسترس است.
#[test]
fn hardsub_filename_indicator_skips_ocr() {
    let h = Harness::new("hardsub-name-hint");
    h.set_ffs("success");
    h.set_subsource_tool("fail-only");
    h.set_seven_zip_tool();
    h.set_hardsub_detection("persian");
    let video = h.video("Fight.Club.1999.1080p.HardSub.ZarFilm.mp4");
    h.probe_json(&video, JSON_NONE);
    h.probe_duration(&video, 40.0);
    let before = h.video_bytes(&video);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Present("k-test"),
        Some(h.dir.clone()),
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert_eq!(run.summary.counts.hardsubbed, 1);
    assert!(matches!(run.outcome(&video), ItemOutcome::Hardsubbed));
    assert_eq!(
        run.artifacts(&video).hardsub_provenance.as_deref(),
        Some("filename")
    );
    assert_eq!(run.summary.counts.downloaded, 0);
    assert_eq!(
        h.ocr_calls(),
        0,
        "نام HardSub باید بدون هیچ فراخوانی Tesseract کافی باشد"
    );
    assert_eq!(h.video_bytes(&video), before);
}

/// Force Hardsub میان‌بر نام فایل را دور می‌زند و مسیر عادی تشخیص/پردازش
/// (شامل OCR واقعی) را اجرا می‌کند.
#[test]
fn force_hardsub_bypasses_filename_shortcut_and_runs_detection() {
    let h = Harness::new("force-hardsub-off");
    h.set_ffs("success");
    h.set_subsource_tool("write-manifest-archives");
    h.set_seven_zip_tool();
    h.set_hardsub_detection("none");
    h.state.settings.lock().unwrap().hardsub.force_hardsub = true;
    let video = h.video("Show.S01E30.HardSub.mkv");
    h.probe_json(&video, JSON_NONE);
    h.probe_duration(&video, 40.0);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Present("k-test"),
        Some(h.dir.clone()),
    );

    assert_eq!(run.summary.counts.hardsubbed, 0, "detector منفی بود");
    assert!(!matches!(run.outcome(&video), ItemOutcome::Hardsubbed));
    assert!(
        h.ocr_calls() > 0,
        "Force Hardsub باید تشخیص کامل OCR را اجرا کند"
    );

    let positive = Harness::new("force-hardsub-on");
    positive.set_ffs("success");
    positive.set_subsource_tool("write-manifest-archives");
    positive.set_seven_zip_tool();
    positive.set_hardsub_detection("persian");
    positive
        .state
        .settings
        .lock()
        .unwrap()
        .hardsub
        .force_hardsub = true;
    let video = positive.video("Show.S01E31.HardSub.mkv");
    positive.probe_json(&video, JSON_NONE);
    positive.probe_duration(&video, 40.0);

    let run = run_pipeline(
        Arc::clone(&positive.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Present("k-test"),
        Some(positive.dir.clone()),
    );

    assert_eq!(run.summary.counts.hardsubbed, 1);
    assert_eq!(
        run.artifacts(&video).hardsub_provenance.as_deref(),
        Some("ocr"),
        "با Force Hardsub نتیجه باید از OCR واقعی بیاید نه نام فایل"
    );
    assert!(positive.ocr_calls() > 0);
}

/// سناریو ۷b: خطای مخزن کلید ≠ «کلید تنظیم نشده» — جدا و صادقانه.
#[test]
fn hardsub_confirmed_skips_download_and_preserves_source() {
    let h = Harness::new("hardsub-confirmed");
    h.set_ffs("success");
    h.set_subsource_tool("write-manifest-archives");
    h.set_seven_zip_tool();
    h.set_hardsub_detection("persian");
    let video = h.video("Show.S01E10.mkv");
    h.probe_json(&video, JSON_NONE);
    h.probe_duration(&video, 40.0);
    let before = h.video_bytes(&video);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Present("k-test"),
        Some(h.dir.clone()),
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert!(matches!(run.outcome(&video), ItemOutcome::Hardsubbed));
    assert_eq!(run.summary.counts.hardsubbed, 1);
    assert_eq!(run.summary.counts.downloaded, 0);
    assert_eq!(run.summary.counts.provider_downloaded, 0);
    assert!(run.summary.staged_paths.is_empty());
    assert_eq!(h.video_bytes(&video), before);
}

/// بهینه‌سازی گروهی: پس از سه تأیید مستقل در یک گروه انتشارِ قطعی،
/// آیتم‌های بعدی همان گروه از تصمیم گروهی استفاده می‌کنند و provenance آن‌ها
/// `group` است — نه ادعای OCR مستقل.
#[test]
fn hardsub_confirmed_group_skips_repeated_ocr_for_later_episodes() {
    let h = Harness::new("hardsub-group-opt");
    h.set_ffs("success");
    h.set_subsource_tool("write-manifest-archives");
    h.set_seven_zip_tool();
    h.set_hardsub_detection("persian");

    let names = [
        "Show.S01E01.1080p.WEB-DL.x264-GalaxyRG.mkv",
        "Show.S01E02.1080p.WEB-DL.x264-GalaxyRG.mkv",
        "Show.S01E03.1080p.WEB-DL.x264-GalaxyRG.mkv",
        "Show.S01E04.1080p.WEB-DL.x264-GalaxyRG.mkv",
    ];
    let mut videos = Vec::new();
    for name in names {
        let video = h.video(name);
        h.probe_json(&video, JSON_NONE);
        h.probe_duration(&video, 40.0);
        videos.push(video);
    }
    let before: Vec<Vec<u8>> = videos.iter().map(|v| h.video_bytes(v)).collect();

    let run = run_pipeline(
        Arc::clone(&h.state),
        videos
            .iter()
            .map(|v| v.to_string_lossy().into_owned())
            .collect(),
        None,
        KeyChoice::Present("k-test"),
        Some(h.dir.clone()),
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert_eq!(run.summary.counts.hardsubbed, 4);
    assert_eq!(run.summary.counts.downloaded, 0);
    for (index, video) in videos.iter().enumerate() {
        assert!(matches!(run.outcome(video), ItemOutcome::Hardsubbed));
        let provenance = run.artifacts(video).hardsub_provenance.as_deref();
        if index < 3 {
            assert_eq!(provenance, Some("ocr"), "سه نمونهٔ اول باید مستقل باشند");
        } else {
            assert_eq!(
                provenance,
                Some("group"),
                "آیتم‌های بعدی باید با تصمیم گروهی و بدون ادعای OCR جدا ثبت شوند"
            );
        }
        assert_eq!(&h.video_bytes(video), &before[index]);
    }

    // مقایسه با اجرای فقط دو قسمت اول: قسمت‌های سوم و چهارم نباید هیچ
    // فراخوانی OCR اضافه‌ای ایجاد کرده باشند.
    let baseline = Harness::new("hardsub-group-opt-baseline");
    baseline.set_ffs("success");
    baseline.set_subsource_tool("write-manifest-archives");
    baseline.set_seven_zip_tool();
    baseline.set_hardsub_detection("persian");
    let mut two_videos = Vec::new();
    for name in &names[..3] {
        let video = baseline.video(name);
        baseline.probe_json(&video, JSON_NONE);
        baseline.probe_duration(&video, 40.0);
        two_videos.push(video);
    }
    let baseline_run = run_pipeline(
        Arc::clone(&baseline.state),
        two_videos
            .iter()
            .map(|v| v.to_string_lossy().into_owned())
            .collect(),
        None,
        KeyChoice::Present("k-test"),
        Some(baseline.dir.clone()),
    );
    assert_eq!(baseline_run.summary.counts.hardsubbed, 3);
    let baseline_calls = baseline.ocr_calls();
    assert!(baseline_calls > 0);
    assert_eq!(
        h.ocr_calls(),
        baseline_calls,
        "قسمت‌های گروه‌شده نباید فراخوانی OCR اضافه‌ای داشته باشند"
    );
}

/// گروه دیگر (برچسب انتشار متفاوت) هرگز از تصمیم گروه اول استفاده نمی‌کند.
#[test]
fn hardsub_group_decision_does_not_cross_release_groups() {
    let h = Harness::new("hardsub-group-cross");
    h.set_ffs("success");
    h.set_subsource_tool("write-manifest-archives");
    h.set_seven_zip_tool();
    h.set_hardsub_detection("persian");

    let names = [
        "Show.S01E01.1080p.WEB-DL.x264-GalaxyRG.mkv",
        "Show.S01E02.1080p.WEB-DL.x264-GalaxyRG.mkv",
        "Show.S01E03.1080p.WEB-DL.x264-OtherGroup.mkv",
    ];
    let mut videos = Vec::new();
    for name in names {
        let video = h.video(name);
        h.probe_json(&video, JSON_NONE);
        h.probe_duration(&video, 40.0);
        videos.push(video);
    }

    let run = run_pipeline(
        Arc::clone(&h.state),
        videos
            .iter()
            .map(|v| v.to_string_lossy().into_owned())
            .collect(),
        None,
        KeyChoice::Present("k-test"),
        Some(h.dir.clone()),
    );

    assert_eq!(run.summary.counts.hardsubbed, 3);
    assert_eq!(
        run.artifacts(&videos[2]).hardsub_provenance.as_deref(),
        Some("ocr"),
        "گروه انتشار متفاوت باید مستقلاً OCR شود"
    );
}

/// سریال با هویت مطمئن (نام سریال + فصل + اثر انگشت فنی) حتی بدون برچسب
/// گروه انتشار، پس از سه تأیید مستقل بقیهٔ قسمت‌های همان گروه را بدون OCR
/// گروهی می‌کند؛ ویدیوهای سریال دیگر هرگز از این تصمیم ارث نمی‌برند.
#[test]
fn hardsub_confident_show_group_propagates_without_release_tags() {
    let h = Harness::new("hardsub-group-plain-show");
    h.set_ffs("success");
    h.set_subsource_tool("write-manifest-archives");
    h.set_seven_zip_tool();
    h.set_hardsub_detection("persian");

    let names = [
        "Show.S01E10.mkv",
        "Show.S01E11.mkv",
        "Show.S01E12.mkv",
        "Show.S01E13.mkv",
        "Other.S01E01.mkv",
    ];
    let mut videos = Vec::new();
    for name in names {
        let video = h.video(name);
        h.probe_json(&video, JSON_NONE);
        h.probe_duration(&video, 40.0);
        videos.push(video);
    }

    let run = run_pipeline(
        Arc::clone(&h.state),
        videos
            .iter()
            .map(|v| v.to_string_lossy().into_owned())
            .collect(),
        None,
        KeyChoice::Present("k-test"),
        Some(h.dir.clone()),
    );

    assert_eq!(run.summary.counts.hardsubbed, 5);
    for (index, video) in videos.iter().enumerate() {
        if index < 3 {
            assert_eq!(
                run.artifacts(video).hardsub_provenance.as_deref(),
                Some("ocr"),
                "سه قسمت اول باید با OCR مستقل تأیید شوند"
            );
        } else if index == 3 {
            assert_eq!(
                run.artifacts(video).hardsub_provenance.as_deref(),
                Some("group"),
                "چهارمین قسمت همان سریال باید از تصمیم گروه استفاده کند"
            );
        } else {
            assert_eq!(
                run.artifacts(video).hardsub_provenance.as_deref(),
                Some("ocr"),
                "سریال دیگر هرگز نباید تصمیم گروه این سریال را به ارث ببرد"
            );
        }
    }
}

#[test]
fn hardsub_overlord_roman_release_requires_three_then_propagates() {
    let h = Harness::new("hardsub-overlord-group");
    h.set_ffs("success");
    h.set_subsource_tool("write-manifest-archives");
    h.set_seven_zip_tool();
    h.set_hardsub_detection("persian");
    let names = [
        "Overlord.II.S02E01.1080p.WEB-DL.Farsi.Sub.Film2Media.mkv",
        "Overlord.II.S02E02.1080p.WEB-DL.Farsi.Sub.Film2Media.mkv",
        "Overlord.II.S02E03.1080p.WEB-DL.Farsi.Sub.Film2Media.mkv",
        "Overlord.II.S02E04.1080p.WEB-DL.Farsi.Sub.Film2Media.mkv",
    ];
    let mut videos = Vec::new();
    for name in names {
        let video = h.video(name);
        h.probe_json(&video, JSON_NONE);
        h.probe_duration(&video, 40.0);
        videos.push(video);
    }
    let run = run_pipeline(
        Arc::clone(&h.state),
        videos
            .iter()
            .map(|v| v.to_string_lossy().into_owned())
            .collect(),
        None,
        KeyChoice::Present("k-test"),
        Some(h.dir.clone()),
    );
    assert_eq!(run.summary.counts.hardsubbed, 4);
    for (index, video) in videos.iter().enumerate() {
        assert_eq!(
            run.artifacts(video).hardsub_provenance.as_deref(),
            Some(if index < 3 { "ocr" } else { "group" }),
            "Overlord II episode {index}"
        );
    }
}

#[test]
fn hardsub_mixed_group_evidence_never_propagates_positive() {
    let h = Harness::new("hardsub-group-mixed");
    h.set_ffs("success");
    h.set_ffmpeg_mode("success");
    h.set_hardsub_detection("mixed-group");
    let names = [
        "Show.S01E01.mkv",
        "Show.S01E02.mkv",
        "Show.S01E03.mkv",
        "Show.S01E04.mkv",
    ];
    let mut videos = Vec::new();
    for name in names {
        let video = h.video(name);
        h.probe_json(&video, JSON_NONE);
        h.probe_duration(&video, 40.0);
        videos.push(video);
    }
    let run = run_pipeline(
        Arc::clone(&h.state),
        videos
            .iter()
            .map(|v| v.to_string_lossy().into_owned())
            .collect(),
        None,
        KeyChoice::Missing,
        None,
    );
    assert!(matches!(run.outcome(&videos[0]), ItemOutcome::Hardsubbed));
    assert!(matches!(run.outcome(&videos[1]), ItemOutcome::Hardsubbed));
    assert!(!matches!(run.outcome(&videos[2]), ItemOutcome::Hardsubbed));
    assert_eq!(
        run.artifacts(&videos[3]).hardsub_provenance.as_deref(),
        Some("ocr"),
        "پس از یک شاهد نامطمئن در گروه، قسمت چهارم باید OCR مستقل داشته باشد"
    );
}

/// عدم انتشار مثبت گروهی در برابر دو مثبت + یک نامطمئن یا خطای OCR:
/// نتیجهٔ غیرمثبت گروه را برای همیشه رد می‌کند و قسمت چهارم باید OCR مستقل
/// داشته باشد (provenance=`ocr`، نه group).
#[test]
fn hardsub_group_with_uncertain_or_ocr_error_never_propagates() {
    for mode in ["mixed-group-uncertain", "mixed-group-error"] {
        let h = Harness::new(&format!("hardsub-group-{mode}"));
        h.set_ffs("success");
        h.set_hardsub_detection(mode);
        let names = [
            "Show.S01E01.1080p.WEB-DL.x264-GalaxyRG.mkv",
            "Show.S01E02.1080p.WEB-DL.x264-GalaxyRG.mkv",
            "Show.S01E03.1080p.WEB-DL.x264-GalaxyRG.mkv",
            "Show.S01E04.1080p.WEB-DL.x264-GalaxyRG.mkv",
        ];
        let mut videos = Vec::new();
        for name in names {
            let video = h.video(name);
            h.probe_json(&video, JSON_NONE);
            h.probe_duration(&video, 40.0);
            videos.push(video);
        }
        let run = run_pipeline(
            Arc::clone(&h.state),
            videos
                .iter()
                .map(|v| v.to_string_lossy().into_owned())
                .collect(),
            None,
            KeyChoice::Missing,
            None,
        );
        assert_eq!(run.summary.status, PipelineStatus::Completed, "{mode}");
        assert!(
            matches!(run.outcome(&videos[0]), ItemOutcome::Hardsubbed),
            "{mode}: {0:?}",
            run.outcome(&videos[0])
        );
        assert!(
            matches!(run.outcome(&videos[1]), ItemOutcome::Hardsubbed),
            "{mode}: {0:?}",
            run.outcome(&videos[1])
        );
        assert!(
            !matches!(run.outcome(&videos[2]), ItemOutcome::Hardsubbed),
            "{mode}: نتیجهٔ غیرمثبت/خطا نباید هاردساب شود"
        );
        assert_eq!(
            run.artifacts(&videos[0]).hardsub_provenance.as_deref(),
            Some("ocr"),
            "{mode}"
        );
        assert_eq!(
            run.artifacts(&videos[1]).hardsub_provenance.as_deref(),
            Some("ocr"),
            "{mode}"
        );
        assert!(
            run.artifacts(&videos[2]).hardsub_provenance.is_none(),
            "{mode}"
        );
        assert!(
            matches!(run.outcome(&videos[3]), ItemOutcome::Hardsubbed),
            "{mode}"
        );
        assert_eq!(
            run.artifacts(&videos[3]).hardsub_provenance.as_deref(),
            Some("ocr"),
            "{mode}: پس از شاهد نامطمئن/خطا قسمت چهارم باید OCR مستقل داشته باشد"
        );
        assert_eq!(run.summary.counts.hardsubbed, 3, "{mode}");
    }
}

/// وجود sidecarهای فارسی (fa.srt / srt آماده) یا خروجی قبلی نباید مانع
/// تشخیص تصویری هاردساب شود؛ اگر تصویر حک‌شده باشد آیتم Hardsubbed می‌شود و
/// همهٔ SRTها دست‌نخورده می‌مانند و هیچ فایل/خروجی تازه‌ای ساخته نمی‌شود.
/// اجرای دوباره روی همان پوشه هم نباید فایل تکراری بسازد یا چیزی را بازنویسی کند.
#[test]
fn hardsub_existing_sidecars_and_outputs_do_not_hide_burned_picture() {
    let h = Harness::sidecar_mode("hardsub-existing-sidecars");
    h.set_ffs("success");
    h.set_subsource_tool("write-manifest-archives");
    h.set_seven_zip_tool();
    h.set_hardsub_detection("persian");
    let names = [
        "Overlord.II.S02E01.1080p.WEB-DL.Farsi.Sub.Film2Media.mkv",
        "Overlord.II.S02E02.1080p.WEB-DL.Farsi.Sub.Film2Media.mkv",
        "Overlord.II.S02E03.1080p.WEB-DL.Farsi.Sub.Film2Media.mkv",
        "Overlord.II.S02E04.1080p.WEB-DL.Farsi.Sub.Film2Media.mkv",
    ];
    let mut videos = Vec::new();
    for name in names {
        let video = h.video(name);
        h.probe_json(&video, JSON_NONE);
        h.probe_duration(&video, 40.0);
        videos.push(video);
    }
    // E01: فقط sidecar خام fa.srt (بدون سینک)؛ E02/E03: خروجی نهایی .srt
    // (AlreadySynced)؛ E04: fa.srt برای گروه‌شدهٔ بعد از سه نمونه.
    h.sidecar(&videos[0], ".fa.srt", SRT_FA_A);
    h.sidecar(&videos[1], ".srt", SRT_FA_B);
    h.sidecar(&videos[2], ".fa.srt", SRT_FA_A);
    h.sidecar(&videos[2], ".srt", SRT_FA_B);
    h.sidecar(&videos[3], ".fa.srt", SRT_FA_B);
    let lib = h.dir.join("lib");
    let before = file_tree(&lib);
    assert_eq!(before.len(), 9, "چهار MKV + پنج sidecar");
    let paths: Vec<String> = videos
        .iter()
        .map(|v| v.to_string_lossy().into_owned())
        .collect();

    for pass in 1..=2 {
        let run = run_pipeline(
            Arc::clone(&h.state),
            paths.clone(),
            None,
            KeyChoice::Present("k-test"),
            Some(h.dir.clone()),
        );
        assert_eq!(run.summary.status, PipelineStatus::Completed, "pass {pass}");
        assert_eq!(run.summary.counts.hardsubbed, 4, "pass {pass}");
        assert_eq!(
            run.summary.counts.already_synced, 0,
            "pass {pass}: شمارندهٔ AlreadySynced باید به Hardsubbed منتقل شود"
        );
        assert_eq!(run.summary.counts.downloaded, 0, "pass {pass}");
        assert_eq!(run.summary.counts.extracted, 0, "pass {pass}");
        assert_eq!(run.summary.counts.synced, 0, "pass {pass}");
        assert_eq!(run.summary.counts.conflicts, 0, "pass {pass}");
        for (index, video) in videos.iter().enumerate() {
            assert!(
                matches!(run.outcome(video), ItemOutcome::Hardsubbed),
                "pass {pass} video {index}: {:?}",
                run.outcome(video)
            );
            let provenance = run.artifacts(video).hardsub_provenance.as_deref();
            assert_eq!(
                provenance,
                Some(if index < 3 { "ocr" } else { "group" }),
                "pass {pass} video {index}"
            );
        }
        assert_eq!(
            file_tree(&lib),
            before,
            "pass {pass}: sidecar/ویدیوها باید بایت‌به‌بایت دست‌نخورده بمانند و فایل تازه‌ای ساخته نشود"
        );
    }
}

/// وجود Track زیرنویس داخلی فارسی + تصویر هاردساب: تصمیم بر اساس تصویر است،
/// آیتم Hardsubbed می‌شود و هیچ استخراج/خروجی زیرنویس تازه‌ای رخ نمی‌دهد.
#[test]
fn hardsub_with_embedded_subtitle_stream_never_extracts_when_burned() {
    let h = Harness::sidecar_mode("hardsub-with-embedded-stream");
    h.set_ffs("success");
    h.set_subsource_tool("write-manifest-archives");
    h.set_seven_zip_tool();
    h.set_hardsub_detection("persian");
    let names = [
        "Show.S01E01.1080p.WEB-DL.x264-GalaxyRG.mkv",
        "Show.S01E02.1080p.WEB-DL.x264-GalaxyRG.mkv",
        "Show.S01E03.1080p.WEB-DL.x264-GalaxyRG.mkv",
        "Show.S01E04.1080p.WEB-DL.x264-GalaxyRG.mkv",
    ];
    let mut videos = Vec::new();
    for name in names {
        let video = h.video(name);
        h.probe_json(&video, JSON_ONE_FA);
        h.probe_duration(&video, 40.0);
        videos.push(video);
    }
    let lib = h.dir.join("lib");
    let before = file_tree(&lib);

    let run = run_pipeline(
        Arc::clone(&h.state),
        videos
            .iter()
            .map(|v| v.to_string_lossy().into_owned())
            .collect(),
        None,
        KeyChoice::Present("k-test"),
        Some(h.dir.clone()),
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert_eq!(run.summary.counts.hardsubbed, 4);
    assert_eq!(
        run.summary.counts.extracted, 0,
        "هیچ Track داخلی نباید استخراج شود"
    );
    assert_eq!(run.summary.counts.downloaded, 0);
    for (index, video) in videos.iter().enumerate() {
        assert!(matches!(run.outcome(video), ItemOutcome::Hardsubbed));
        assert_eq!(
            run.artifacts(video).hardsub_provenance.as_deref(),
            Some(if index < 3 { "ocr" } else { "group" })
        );
        assert!(!extracted_path(video).exists(), "video {index}");
        assert!(!placed_path(video).exists(), "video {index}");
    }
    assert_eq!(
        file_tree(&lib),
        before,
        "فقط چهار MKV اصلی باید بمانند؛ نه استخراجی و نه خروجی تازه‌ای"
    );
}

/// Force Hardsub میان‌بر گروهی سه‌نمونه‌ای را هم دور می‌زند و برای همهٔ قسمت‌ها
/// OCR مستقل اجرا می‌کند (provenance همه `ocr` است).
#[test]
fn force_hardsub_bypasses_three_sample_group_shortcut() {
    let h = Harness::new("force-hardsub-group");
    h.set_ffs("success");
    h.set_subsource_tool("write-manifest-archives");
    h.set_seven_zip_tool();
    h.set_hardsub_detection("persian");
    h.state.settings.lock().unwrap().hardsub.force_hardsub = true;
    let names = [
        "Overlord.II.S02E01.1080p.WEB-DL.Farsi.Sub.Film2Media.mkv",
        "Overlord.II.S02E02.1080p.WEB-DL.Farsi.Sub.Film2Media.mkv",
        "Overlord.II.S02E03.1080p.WEB-DL.Farsi.Sub.Film2Media.mkv",
        "Overlord.II.S02E04.1080p.WEB-DL.Farsi.Sub.Film2Media.mkv",
    ];
    let mut videos = Vec::new();
    for name in names {
        let video = h.video(name);
        h.probe_json(&video, JSON_NONE);
        h.probe_duration(&video, 40.0);
        videos.push(video);
    }
    let run = run_pipeline(
        Arc::clone(&h.state),
        videos
            .iter()
            .map(|v| v.to_string_lossy().into_owned())
            .collect(),
        None,
        KeyChoice::Missing,
        None,
    );
    assert_eq!(run.summary.counts.hardsubbed, 4);
    for video in &videos {
        assert!(matches!(run.outcome(video), ItemOutcome::Hardsubbed));
        assert_eq!(
            run.artifacts(video).hardsub_provenance.as_deref(),
            Some("ocr"),
            "Force Hardsub نباید برای هیچ قسمتی از تصمیم گروهی استفاده کند"
        );
    }

    // هر چهار ویدیو باید کامل OCR شوند؛ مبنا: یک ویدیوی تنها با همان موتور.
    let baseline = Harness::new("force-hardsub-group-baseline");
    baseline.set_ffs("success");
    baseline.set_subsource_tool("write-manifest-archives");
    baseline.set_seven_zip_tool();
    baseline.set_hardsub_detection("persian");
    let single = baseline.video("Overlord.II.S02E01.1080p.WEB-DL.Farsi.Sub.Film2Media.mkv");
    baseline.probe_json(&single, JSON_NONE);
    baseline.probe_duration(&single, 40.0);
    let baseline_run = run_pipeline(
        Arc::clone(&baseline.state),
        vec![single.to_string_lossy().into_owned()],
        None,
        KeyChoice::Missing,
        None,
    );
    assert_eq!(baseline_run.summary.counts.hardsubbed, 1);
    let per_video = baseline.ocr_calls();
    assert!(per_video > 0);
    assert_eq!(
        h.ocr_calls(),
        per_video * 4,
        "Force Hardsub باید برای هر چهار قسمت OCR مستقل اجرا کند"
    );
}

#[test]
fn hardsub_static_scene_text_does_not_skip_video() {
    let h = Harness::new("hardsub-static");
    h.set_ffs("success");
    h.set_subsource_tool("write-manifest-archives");
    h.set_seven_zip_tool();
    h.set_hardsub_detection("static");
    let video = h.video("Show.S01E11.mkv");
    h.probe_json(&video, JSON_NONE);
    h.probe_duration(&video, 40.0);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Present("k-test"),
        Some(h.dir.clone()),
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert_eq!(run.summary.counts.hardsubbed, 0);
    assert!(!matches!(run.outcome(&video), ItemOutcome::Hardsubbed));
}

#[test]
fn hardsub_low_confidence_does_not_skip_video() {
    let h = Harness::new("hardsub-low");
    h.set_ffs("success");
    h.set_subsource_tool("write-manifest-archives");
    h.set_seven_zip_tool();
    h.set_hardsub_detection("low");
    let video = h.video("Show.S01E12.mkv");
    h.probe_json(&video, JSON_NONE);
    h.probe_duration(&video, 40.0);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Present("k-test"),
        Some(h.dir.clone()),
    );

    assert_eq!(run.summary.counts.hardsubbed, 0);
    assert!(!matches!(run.outcome(&video), ItemOutcome::Hardsubbed));
}

#[test]
fn hardsub_one_cluster_does_not_skip_video() {
    let h = Harness::new("hardsub-one-cluster");
    h.set_ffs("success");
    h.set_subsource_tool("write-manifest-archives");
    h.set_seven_zip_tool();
    h.set_hardsub_detection("one-cluster");
    let video = h.video("Show.S01E13.mkv");
    h.probe_json(&video, JSON_NONE);
    h.probe_duration(&video, 40.0);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Present("k-test"),
        Some(h.dir.clone()),
    );

    assert_eq!(run.summary.counts.hardsubbed, 0);
    assert!(!matches!(run.outcome(&video), ItemOutcome::Hardsubbed));
}

#[test]
fn hardsub_batch_mixes_hardsub_and_clean_sidecars() {
    let h = Harness::sidecar_mode("hardsub-batch");
    h.set_ffs("success");
    h.set_subsource_tool("write-manifest-archives");
    h.set_seven_zip_tool();
    // فقط ویدیوی اول پیکسل هاردساب دارد؛ دو ویدیوی دیگر با وجود sidecar
    // واقعاً پاک‌اند و باید AlreadySynced بمانند.
    h.set_hardsub_detection("first-only");

    let burned = h.video("Show.S01E20.mkv");
    h.probe_json(&burned, JSON_NONE);
    h.probe_duration(&burned, 40.0);
    let clean_a = h.video("Show.S01E21.mkv");
    h.probe_json(&clean_a, JSON_NONE);
    h.probe_duration(&clean_a, 40.0);
    h.sidecar(&clean_a, ".fa.synced.srt", SRT_FA_A);
    let clean_b = h.video("Show.S01E22.mkv");
    h.probe_json(&clean_b, JSON_NONE);
    h.probe_duration(&clean_b, 40.0);
    h.sidecar(&clean_b, ".fa.synced.srt", SRT_FA_A);
    let before_burned = h.video_bytes(&burned);
    let before_clean_a = fs::read(h.sidecar_path(&clean_a, ".fa.synced.srt")).unwrap();
    let before_clean_b = fs::read(h.sidecar_path(&clean_b, ".fa.synced.srt")).unwrap();

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![
            burned.to_string_lossy().into_owned(),
            clean_a.to_string_lossy().into_owned(),
            clean_b.to_string_lossy().into_owned(),
        ],
        None,
        KeyChoice::Missing,
        Some(h.dir.clone()),
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert_eq!(run.summary.counts.hardsubbed, 1);
    assert_eq!(run.summary.counts.already_synced, 2);
    assert_eq!(run.summary.counts.downloaded, 0);
    assert!(matches!(run.outcome(&burned), ItemOutcome::Hardsubbed));
    assert!(matches!(run.outcome(&clean_a), ItemOutcome::AlreadySynced));
    assert!(matches!(run.outcome(&clean_b), ItemOutcome::AlreadySynced));
    assert_eq!(h.video_bytes(&burned), before_burned);
    assert_eq!(
        fs::read(h.sidecar_path(&clean_a, ".fa.synced.srt")).unwrap(),
        before_clean_a
    );
    assert_eq!(
        fs::read(h.sidecar_path(&clean_b, ".fa.synced.srt")).unwrap(),
        before_clean_b
    );
    assert!(
        h.ocr_calls() > 0,
        "sidecar موجود نباید تشخیص تصویری را رد کند"
    );

    // ویدیوی تنها (مبنا): تعداد فراخوانی OCR ویدیوی پاک+سایدکار صفر نیست؛
    // یعنی ویدیوهای AlreadySynced هم واقعاً برای تشخیص هاردساب بررسی شدند.
    let baseline = Harness::sidecar_mode("hardsub-batch-baseline");
    baseline.set_ffs("success");
    baseline.set_subsource_tool("write-manifest-archives");
    baseline.set_seven_zip_tool();
    baseline.set_hardsub_detection("first-only");
    let only = baseline.video("Show.S01E20.mkv");
    baseline.probe_json(&only, JSON_NONE);
    baseline.probe_duration(&only, 40.0);
    let baseline_run = run_pipeline(
        Arc::clone(&baseline.state),
        vec![only.to_string_lossy().into_owned()],
        None,
        KeyChoice::Missing,
        Some(baseline.dir.clone()),
    );
    assert_eq!(baseline_run.summary.counts.hardsubbed, 1);
    assert!(
        h.ocr_calls() > baseline.ocr_calls(),
        "OCR ویدیوهای دارای sidecar باید انجام شده باشد ({} > {})",
        h.ocr_calls(),
        baseline.ocr_calls()
    );
}
#[test]
fn hardsub_ocr_failure_continues_normal_pipeline() {
    let h = Harness::new("hardsub-ocr-fail");
    h.set_ffs("success");
    h.set_subsource_tool("write-manifest-archives");
    h.set_seven_zip_tool();
    h.set_hardsub_detection("fail");
    let video = h.video("Show.S01E15.mkv");
    h.probe_json(&video, JSON_NONE);
    h.probe_duration(&video, 40.0);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Present("k-test"),
        Some(h.dir.clone()),
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert_eq!(run.summary.counts.hardsubbed, 0);
    assert!(!matches!(run.outcome(&video), ItemOutcome::Hardsubbed));
    assert!(run.summary.counts.downloaded > 0);
}
#[test]
fn hardsub_missing_detector_continues_normal_pipeline() {
    let h = Harness::new("hardsub-missing");
    h.set_ffs("success");
    h.set_subsource_tool("write-manifest-archives");
    h.set_seven_zip_tool();
    let video = h.video("Show.S01E14.mkv");
    h.probe_json(&video, JSON_NONE);
    h.probe_duration(&video, 40.0);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Present("k-test"),
        Some(h.dir.clone()),
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert_eq!(run.summary.counts.hardsubbed, 0);
    assert!(!matches!(run.outcome(&video), ItemOutcome::Hardsubbed));
    assert!(run.summary.counts.downloaded > 0);
}
#[test]
fn keystore_failure_is_reported_separately_from_missing_key() {
    let h = Harness::new("keystore-err");
    h.set_ffs("success");
    let video = h.video("Show.S01E08.mkv");
    h.probe_json(&video, JSON_NONE);
    let before = h.video_bytes(&video);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::StoreError("مخزن کلید قفل است"),
        None,
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    match run.outcome(&video) {
        ItemOutcome::KeyStoreUnavailable { reason } => {
            assert_eq!(reason, "مخزن کلید قفل است");
        }
        other => panic!("انتظار KeyStoreUnavailable، دریافت: {other:?}"),
    }
    assert_eq!(
        run.summary.key_store_error.as_deref(),
        Some("مخزن کلید قفل است"),
        "خطای مخزن کلید باید در خلاصه هم بیاید"
    );
    assert_eq!(h.video_bytes(&video), before);
}

/// سناریو ۸: شکست دانلود → Failed تایپ‌شده با دلیل واقعی، نه Skipped عمومی.
#[test]
fn download_failure_is_typed_not_masked() {
    let h = Harness::new("download-fail");
    h.set_ffs("success");
    h.set_subsource_tool("fail-only");
    let video = h.video("Show.S01E09.mkv");
    h.probe_json(&video, JSON_NONE);
    let before = h.video_bytes(&video);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Present("k-test"),
        Some(h.dir.clone()),
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    match run.outcome(&video) {
        ItemOutcome::Failed { reason } => {
            assert!(
                reason.contains("دانلود ناموفق"),
                "دلیل باید شکست دانلود را بگوید: {reason}"
            );
        }
        other => panic!("انتظار Failed، دریافت: {other:?}"),
    }
    assert_eq!(h.video_bytes(&video), before);
    assert!(run.summary.counts.failed >= 1);
}

/// سناریو ۱۰: آرشیو با ابهام → تصمیم صریح کاربر → عضو انتخابی سینک می‌شود.
#[test]
fn ambiguous_archive_tier_tie_becomes_needs_review() {
    let h = Harness::sidecar_mode("archive-ambiguous");
    h.set_ffs("success");
    h.set_subsource_tool("write-manifest-archives-ambiguous");
    h.set_seven_zip_tool();
    let video = h.video("Show.S01E10.mkv");
    h.probe_json(&video, JSON_NONE);
    let before = h.video_bytes(&video);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Present("k-test"),
        Some(h.dir.clone()),
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert!(run.decisions.is_empty(), "سیاست خودکار مانع تصمیم نمی‌سازد");
    // دو عضو هم‌سطح کیفیت → انتخاب خودکار معنا ندارد؛ هیچ عضوی استفاده نمی‌شود
    match run.outcome(&video) {
        ItemOutcome::NeedsReview { .. } => {}
        other => panic!("انتظار NeedsReview، دریافت: {other:?}"),
    }
    assert!(!placed_path(&video).exists());
    assert_eq!(h.video_bytes(&video), before);
    assert_eq!(run.summary.counts.needs_review, 1);
}

/// سناریو ۱۱: آرشیو خراب/غیرقابل‌فهم → نتیجهٔ صادقانهٔ پایانی (طبق قرارداد
/// موتور آرشیو: محتوای بدون magic = بدون تطبیق)؛ ویدیو و هیچ فایلی
/// دست‌نخورده نمی‌ماند و staging برای بازیابی حفظ می‌شود.
#[test]
fn corrupted_archive_fails_without_touching_anything() {
    let h = Harness::new("archive-corrupt");
    h.set_ffs("success");
    // آرشیو با بایت‌های بی‌معنی (بدون magic) — قرارداد موتور آرشیو:
    // فهرست خالی → بدون تطبیق؛ تشخیص خرابیِ magic خودش در تست‌های موتور پوشش دارد
    h.set_subsource_tool("write-archives");
    h.set_seven_zip_tool();
    let video = h.video("Show.S01E11.mkv");
    h.probe_json(&video, JSON_NONE);
    let before = h.video_bytes(&video);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Present("k-test"),
        Some(h.dir.clone()),
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    match run.outcome(&video) {
        ItemOutcome::Skipped { reason } => {
            assert!(!reason.is_empty(), "دلیل باید صادقانه گزارش شود");
        }
        other => panic!("انتظار Skipped، دریافت: {other:?}"),
    }
    assert!(!placed_path(&video).exists());
    assert!(!extracted_path(&video).exists());
    assert_eq!(h.video_bytes(&video), before);
    // staging دور ریخته نشده — قابل بازیابی برای بررسی دستی
    assert!(
        !run.summary.staged_paths.is_empty(),
        "ریشه‌های staging باید حفظ و گزارش شوند"
    );
}

/// سناریو ۱۳: شکست ffsubsync → Failed؛ ورودی‌ها دست‌نخورده؛ هیچ جانمایی.
#[test]
fn ffsubsync_failure_keeps_inputs_untouched() {
    let h = Harness::new("ffs-fail");
    h.set_ffs("fail");
    h.set_ffmpeg_mode("success");
    let video = h.video("Show.S01E13.mkv");
    h.probe_json(&video, JSON_NONE);
    let sub = h.sidecar(&video, ".fa.srt", SRT_FA_A);
    let before = h.video_bytes(&video);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Missing,
        None,
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    match run.outcome(&video) {
        ItemOutcome::Failed { reason } => assert!(!reason.is_empty()),
        other => panic!("انتظار Failed، دریافت: {other:?}"),
    }
    assert!(
        !placed_path(&video).exists(),
        "با شکست سینک جانمایی نباید رخ دهد"
    );
    assert_eq!(
        fs::read(&sub).unwrap(),
        SRT_FA_A.as_bytes(),
        "sidecar دست‌نخورده"
    );
    assert_eq!(h.video_bytes(&video), before);
}

/// سناریو ۱۸+۲۲: تعارض نام خروجی → هیچ بازنویسی؛ هر دو فایل حفظ؛
/// workspace موفق اما بی‌جانمایی برای بازیابی حفظ می‌شود.
#[test]
fn output_collision_preserves_both_files_and_recovers_workspace() {
    let h = Harness::sidecar_mode("collision");
    h.set_ffs("success");
    h.set_ffmpeg_mode("success");
    let video = h.video("Show.S01E14.mkv");
    h.probe_json(&video, JSON_NONE);
    h.sidecar(&video, ".fa.srt", SRT_FA_A);
    let existing = placed_path(&video);
    fs::write(&existing, b"EXISTING SYNCED SUBTITLE").unwrap();
    let before = h.video_bytes(&video);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Missing,
        None,
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    match run.outcome(&video) {
        ItemOutcome::OutputConflict { preserved_path } => {
            assert_eq!(Path::new(preserved_path), existing);
        }
        other => panic!("انتظار OutputConflict، دریافت: {other:?}"),
    }
    // فایل موجود بازنویسی نشده
    assert_eq!(
        fs::read(&existing).unwrap(),
        b"EXISTING SYNCED SUBTITLE".to_vec()
    );
    // کاندیدای سینک‌شده در workspace برای بازیابی دستی حفظ شده
    let ws = run
        .artifacts(&video)
        .sync_candidate_path
        .clone()
        .expect("مسیر workspace باید گزارش شود");
    let ws_root = PathBuf::from(&ws);
    assert!(ws_root.is_dir(), "workspace حفظ‌شده باید موجود باشد: {ws}");
    let candidate = ws_root.join("out").join(format!(
        "{}.fa.synced.srt",
        video.file_stem().unwrap().to_string_lossy()
    ));
    assert_eq!(
        fs::read(&candidate).unwrap(),
        SRT_FA_A.as_bytes(),
        "کاندیدای سینک‌شده باید در workspace قابل بازیابی باشد"
    );
    assert_eq!(run.summary.counts.conflicts, 1);
    assert_eq!(h.video_bytes(&video), before);
}

/// سناریو ۱۹+۲۰: حذف منبع در میانهٔ اجرا → فقط همان ویدیو Fail می‌شود؛
/// ویدیوی دیگر به کار خود ادامه می‌دهد.
#[test]
fn missing_source_midrun_fails_only_that_video() {
    let h = Harness::new("missing-midrun");
    // سینک کند → پنجرهٔ قطعی برای حذف Beta در میانهٔ اجرا (پیش از mux)
    h.set_ffs("slow");
    h.set_ffmpeg_mode("success");
    let alpha = h.video("Alpha.S01E01.mkv");
    h.probe_json(&alpha, JSON_ONE_FA);
    let beta = h.video("Beta.S01E01.mkv");
    h.probe_json(&beta, JSON_ONE_FA);

    let beta_path = beta.to_string_lossy().into_owned();
    let st = Arc::clone(&h.state);
    let watcher = std::thread::spawn(move || {
        // وقتی هر دو آیتم وارد سینک شدند، ویدیوی Beta حذف می‌شود —
        // mux پس از سینک برای Beta شکست می‌خورد، Alpha سالم می‌ماند
        assert!(
            wait_for_snapshot(&st, Duration::from_secs(60), |snap| {
                snap.stage == PipelineStage::Syncing && snap.active >= 2
            }),
            "هر دو ویدیو باید وارد سینک شوند"
        );
        let _ = fs::remove_file(&beta_path);
    });

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![
            alpha.to_string_lossy().into_owned(),
            beta.to_string_lossy().into_owned(),
        ],
        None,
        KeyChoice::Missing,
        None,
    );
    watcher.join().expect("watcher نباید panic کند");

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    // Alpha با وجود خطای همزمان، کامل SoftSub می‌شود
    assert!(matches!(
        run.outcome(&alpha),
        ItemOutcome::SoftSubbed { .. }
    ));
    assert!(
        String::from_utf8_lossy(&fs::read(&alpha).unwrap()).contains("SOFTSUB-REMUX-MARKER"),
        "Alpha باید با نسخهٔ remux جایگزین شده باشد"
    );
    // Beta شکست تایپ‌شده می‌گیرد — نه موفقیت بی‌صدا
    match run.outcome(&beta) {
        ItemOutcome::Failed { reason } => {
            assert!(!reason.is_empty());
            assert!(reason.contains("SoftSub"), "{reason}");
        }
        other => panic!("انتظار Failed برای ویدیوی حذف‌شده، دریافت: {other:?}"),
    }
    assert_eq!(run.summary.counts.softsubbed, 1);
    assert_eq!(run.summary.counts.failed, 1);
}

/// تضمین: مسیرهای تکراری در ورودی → یک آیتم (یک job سینک به ازای هر ویدیو).
#[test]
fn duplicate_input_paths_collapse_to_one_item() {
    let h = Harness::sidecar_mode("dup-paths");
    h.set_ffs("success");
    let video = h.video("Show.S01E15.mkv");
    h.probe_json(&video, JSON_NONE);
    h.sidecar(&video, ".fa.srt", SRT_FA_A);
    let path = video.to_string_lossy().into_owned();

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![path.clone(), path.clone()],
        None,
        KeyChoice::Missing,
        None,
    );

    assert_eq!(run.summary.items.len(), 1, "مسیر تکراری باید یکی شود");
    assert!(matches!(run.outcome(&video), ItemOutcome::Synced { .. }));
}

/// تضمین ۲۱: snapshot در میانهٔ اجرا (شبیه‌سازی reconnect فرانت) — control
/// منتشرشده وضعیت زنده و فایل جاری را می‌دهد؛ پس از پایان control حذف شده و
/// resolve هر تصمیمِ کهنه/ناشناس خطا می‌دهد.
#[test]
fn snapshot_midrun_supports_reconnect_and_stale_decision_is_rejected() {
    let h = Harness::sidecar_mode("reconnect");
    h.set_ffs("slow");
    let video = h.video("Show.S01E16.mkv");
    h.probe_json(&video, JSON_NONE);
    h.sidecar(&video, ".fa.srt", SRT_FA_A);

    let state_for_snapshot = Arc::clone(&h.state);
    let watcher = std::thread::spawn(move || {
        assert!(
            wait_for_snapshot(&state_for_snapshot, Duration::from_secs(60), |snap| {
                snap.stage == PipelineStage::Syncing && snap.active > 0
            }),
            "سینک کند باید شروع شود"
        );
        // شبیه‌سازی اتصال مجدد فرانت: snapshot از control منتشرشده
        let snap = state_for_snapshot
            .pipeline
            .lock()
            .unwrap()
            .as_ref()
            .map(|c| c.snapshot())
            .expect("control باید در میانهٔ اجرا منتشر باشد");
        assert_eq!(snap.status, PipelineStatus::Running);
        assert_eq!(snap.total, 1);
        assert_eq!(snap.current_file.as_deref(), Some("Show.S01E16.mkv"));
    });

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Missing,
        None,
    );
    watcher.join().expect("watcher نباید panic کند");

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert!(matches!(run.outcome(&video), ItemOutcome::Synced { .. }));
    // پس از پایان: control حذف شده (حالت پس از restart)
    assert!(h.state.pipeline.lock().unwrap().is_none());
    // تصمیمِ کهنه/ناشناس دیگر قابل resolve نیست — control ای برای آن نیست
    assert!(
        resolve_decision_core(&h.state, "stale-decision-id", "stale-opt-0").is_err(),
        "resolve تصمیم کهنه باید خطا بدهد"
    );
}

// ---------------------------------------------------------------------------
// سناریوهای لغو (۱۴ تا ۱۷)
// ---------------------------------------------------------------------------

/// سناریو ۱۴: لغو در میانهٔ تحلیل — هیچ حالت جزئی و هیچ فایلی باقی نمی‌ماند.
#[test]
fn cancel_during_analysis_leaves_no_partial_state() {
    let h = Harness::new("cancel-analysis");
    h.set_ffs("success");
    h.set_ffmpeg_mode("success");
    h.set_slow_probe(JSON_ONE_FA);

    let video = h.video("Show.S01E17.mkv");
    let before = h.video_bytes(&video);

    // watcher لغو: صبر برای marker شروع پروب، سپس لغو
    let st = Arc::clone(&h.state);
    let marker = h.tools.join("probe_started.marker");
    let watcher = std::thread::spawn(move || {
        let start = Instant::now();
        while !marker.exists() && start.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(marker.exists(), "پروب کند باید شروع شده باشد");
        assert!(
            wait_for_snapshot(&st, Duration::from_secs(10), |_| true),
            "control باید منتشر باشد"
        );
        let cancelled = cancel_active_pipeline(&st).expect("لغو باید موفق باشد");
        assert!(cancelled, "pipeline فعال باید لغو شود");
    });

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Missing,
        None,
    );
    watcher.join().expect("watcher نباید panic کند");

    assert_eq!(run.summary.status, PipelineStatus::Cancelled);
    assert!(run.summary.cancelled);
    assert!(
        matches!(run.outcome(&video), ItemOutcome::Cancelled),
        "آیتم باز باید Cancelled شود"
    );
    assert_eq!(run.summary.counts.decisions_pending, 0);
    assert!(!placed_path(&video).exists());
    assert!(!extracted_path(&video).exists());
    assert_eq!(h.video_bytes(&video), before);
}

/// سناریو ۱۵: لغو در میانهٔ دانلود — هیچ جانمایی؛ ویدیو دست‌نخورده.
#[test]
fn cancel_during_download_preserves_state() {
    let h = Harness::new("cancel-download");
    h.set_ffs("success");
    h.set_subsource_tool("write-then-slow");
    let video = h.video("Show.S01E18.mkv");
    h.probe_json(&video, JSON_NONE);
    let before = h.video_bytes(&video);

    let st = Arc::clone(&h.state);
    let watcher = std::thread::spawn(move || {
        // صبر تا ورود به مرحلهٔ دانلود، سپس لغو
        assert!(
            wait_for_snapshot(&st, Duration::from_secs(20), |snap| {
                snap.stage == PipelineStage::Downloading
            }),
            "باید به مرحلهٔ دانلود برسد"
        );
        let cancelled = cancel_active_pipeline(&st).expect("لغو");
        assert!(cancelled);
    });

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Present("k-test"),
        Some(h.dir.clone()),
    );
    watcher.join().expect("watcher");

    assert_eq!(run.summary.status, PipelineStatus::Cancelled);
    assert!(matches!(run.outcome(&video), ItemOutcome::Cancelled));
    assert!(!placed_path(&video).exists());
    assert_eq!(h.video_bytes(&video), before);
}

/// سناریو ۱۶: لغو در میانهٔ سینک — پرچم لغو به فرایند ffsubsync جعلی می‌رسد؛
/// هیچ جانمایی رخ نمی‌دهد؛ وضعیت Pending صفر می‌ماند و resolve تصمیم کهنه
/// پس از پایان خطا می‌دهد.
#[test]
fn cancel_while_syncing_cleans_state_and_stale_decision_is_rejected() {
    let h = Harness::new("cancel-decision");
    h.set_ffs("slow");
    let video = h.video("Show.S01E19.mkv");
    h.probe_json(&video, JSON_NONE);
    h.sidecar(&video, ".fa.srt", SRT_FA_A);
    let before = h.video_bytes(&video);

    let st = Arc::clone(&h.state);
    let watcher = std::thread::spawn(move || {
        assert!(
            wait_for_snapshot(&st, Duration::from_secs(60), |snap| {
                snap.stage == PipelineStage::Syncing && snap.active > 0
            }),
            "سینک کند باید شروع شود"
        );
        let cancelled = cancel_active_pipeline(&st).expect("لغو");
        assert!(cancelled);
    });

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Missing,
        None,
    );
    watcher.join().expect("watcher نباید panic کند");

    assert_eq!(run.summary.status, PipelineStatus::Cancelled);
    assert!(matches!(run.outcome(&video), ItemOutcome::Cancelled));
    assert_eq!(run.summary.counts.decisions_pending, 0);
    // هیچ جانمایی رخ نداده و ویدیو دست‌نخورده است
    assert!(!placed_path(&video).exists());
    assert_eq!(h.video_bytes(&video), before);
    // تصمیم کهنه/ناشناس پس از پایان run قابل resolve نیست
    assert!(
        resolve_decision_core(&h.state, "stale-decision-id", "stale-opt-0").is_err(),
        "resolve تصمیم کهنه باید خطا بدهد"
    );
}

/// هر تغییر واقعی stage_progress باید به‌صورت State منتشر شود؛ وگرنه ETA و
/// درصد مرحله در فرانت هیچ نمونه‌ای نمی‌گیرند.
#[test]
fn analyzing_publishes_real_stage_progress_for_eta() {
    let h = Harness::new("progress-eta");
    let first = h.video("Progress.One.mkv");
    let second = h.video("Progress.Two.mkv");
    h.probe_json(&first, JSON_NONE);
    h.probe_json(&second, JSON_NONE);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![
            first.to_string_lossy().into_owned(),
            second.to_string_lossy().into_owned(),
        ],
        None,
        KeyChoice::Missing,
        None,
    );

    let progress: Vec<(u32, u32)> = run
        .events
        .iter()
        .filter_map(|event| match event {
            PipelineEvent::State { snapshot } if snapshot.stage == PipelineStage::Analyzing => {
                snapshot.stage_progress.map(|p| (p.completed, p.total))
            }
            _ => None,
        })
        .collect();

    assert!(
        progress.contains(&(0, 2)) && progress.contains(&(1, 2)) && progress.contains(&(2, 2)),
        "پیشرفت واقعی تحلیل باید در State منتشر شود: {progress:?}"
    );
}

/// حین سینک، وضعیت زنده منتشر می‌شود: فایل جاری، تعداد فعال، پیام واقعی.
/// `completed` تا قبل از outcome نهایی صفر می‌ماند و seq یکنواست.
#[test]
fn sync_publishes_live_activity_before_completion() {
    let h = Harness::new("sync-live");
    h.set_ffs("success");
    let video = h.video("Show.S01E08.mkv");
    h.probe_json(&video, JSON_NONE);
    h.sidecar(&video, ".fa.srt", SRT_FA_A);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Missing,
        None,
    );
    assert_eq!(run.summary.status, PipelineStatus::Completed);

    let states: Vec<&PipelineSnapshot> = run
        .events
        .iter()
        .filter_map(|e| match e {
            PipelineEvent::State { snapshot } => Some(snapshot),
            _ => None,
        })
        .collect();
    assert!(
        states.iter().any(|s| s.stage == PipelineStage::Syncing),
        "حین سینک باید snapshot منتشر شود، نه فقط در پایان"
    );
    let started = states
        .iter()
        .find(|s| s.stage == PipelineStage::Syncing && s.active > 0)
        .expect("snapshot سینک باید فایل فعال را نشان دهد");
    assert_eq!(started.current_file.as_deref(), Some("Show.S01E08.mkv"));
    assert!(started.message.contains("همگام‌سازی"));
    assert_eq!(started.completed, 0, "completed فقط از outcome نهایی");
    assert!(!started.cancelling);

    let item_events: Vec<&PipelineItemSnapshot> = run
        .events
        .iter()
        .filter_map(|e| match e {
            PipelineEvent::Item { item } => Some(item),
            _ => None,
        })
        .collect();
    assert!(
        item_events.iter().any(|i| {
            i.stage == PipelineStage::Syncing && i.stage_status == StageStatus::InProgress
        }),
        "رویداد آیتم باید شروع سینک را نشان دهد"
    );

    let seqs: Vec<u64> = states.iter().map(|s| s.seq).collect();
    assert!(
        seqs.windows(2).all(|w| w[0] < w[1]),
        "seq باید اکیداً یکنوا باشد: {seqs:?}"
    );
}

/// سناریو ۱۷: لغو در میانهٔ سینک — هیچ جانمایی؛ sidecar دست‌نخورده.
#[test]
fn cancel_during_sync_places_nothing() {
    let h = Harness::new("cancel-sync");
    h.set_ffs("slow"); // ~۳۰ ثانیه
    h.set_ffmpeg_mode("success");
    let video = h.video("Show.S01E20.mkv");
    h.probe_json(&video, JSON_NONE);
    let sub = h.sidecar(&video, ".fa.srt", SRT_FA_A);
    let before = h.video_bytes(&video);

    let st = Arc::clone(&h.state);
    let watcher = std::thread::spawn(move || {
        // در حین سینک، UI باید فایل جاری و تعداد فعال را ببیند — نه فقط
        // پیام مرحله. این همان پلی است که قبلاً وجود نداشت.
        assert!(
            wait_for_snapshot(&st, Duration::from_secs(20), |snap| {
                snap.stage == PipelineStage::Syncing
                    && snap.active > 0
                    && snap.current_file.as_deref() == Some("Show.S01E20.mkv")
                    && snap.message.contains("Show.S01E20.mkv")
            }),
            "در حین سینک باید فایل جاری/تعداد فعال/پیام زنده منتشر شود"
        );
        let cancelled = cancel_active_pipeline(&st).expect("لغو");
        assert!(cancelled);
    });

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Missing,
        None,
    );
    watcher.join().expect("watcher");

    assert_eq!(run.summary.status, PipelineStatus::Cancelled);
    assert!(matches!(run.outcome(&video), ItemOutcome::Cancelled));
    assert!(
        !placed_path(&video).exists(),
        "با لغو هیچ جانمایی نباید رخ دهد"
    );
    assert_eq!(
        fs::read(&sub).unwrap(),
        SRT_FA_A.as_bytes(),
        "sidecar دست‌نخورده"
    );
    assert_eq!(h.video_bytes(&video), before);
}

// ---------------------------------------------------------------------------
// تضمین‌های ایمنی مستقل
// ---------------------------------------------------------------------------

/// تضمین: cancel_pipeline فقط control منتشرشده را هدف می‌گیرد. عملیات تکی
/// نامرتبط (در registry دیگر) هرگز پرچم لغو آن ست نمی‌شود؛ admission هم
/// در طول pipeline فعال، عملیات تکی دیگر را در همان registry رد می‌کند.
#[test]
fn cancel_pipeline_spares_unrelated_single_ops() {
    let h = Harness::new("cancel-scope");
    let guard = acquire_batch_op(&h.state.ops).expect("batch");
    let control = Arc::new(PipelineControl::from_guard(
        &guard,
        "run-scope".into(),
        "تست",
    ));
    {
        let mut published = h.state.pipeline.lock().unwrap();
        *published = Some(Arc::clone(&control));
    }
    // عملیات تکی نامرتبط روی registry مستقل (مثل کاربر دیگری که همان لحظه
    // عملیات تکی خودش را دارد)
    let other_state = Arc::new(AppState {
        settings: Mutex::new(Settings::default()),
        library: Mutex::new(Vec::new()),
        last_scan: Mutex::new(None),
        ops: Arc::new(Mutex::new(OpsRegistry::default())),
        archive_provenance: Mutex::new(ProvenanceRegistry::default()),
        pipeline: Mutex::new(None),
        hardsub: Mutex::new(None),
        hardsub_encoder_cache: Mutex::new(None),
        setup_cancel: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        sync_attempts: Mutex::new(std::collections::HashMap::new()),
        watch_status: Arc::new(Mutex::new(crate::watch::WatchStatus::default())),
        watch_handle: Mutex::new(None),
    });
    let single = acquire_single_op(&other_state.ops, "C:\\other\\video.mkv").expect("single");
    assert!(!single.cancel.load(Ordering::SeqCst));

    // admission: در حین pipeline فعال، عملیات تکی رد می‌شود؛ تسک گروهی دوم
    // اکنون مجاز است (تا سقف ۳ هم‌زمان) — گارد موقت بلافاصله رها می‌شود
    assert!(
        h.state.ops.lock().unwrap().has_active_batch(),
        "اسلات pipeline باید اشغال باشد"
    );
    let second = acquire_batch_op(&h.state.ops).expect("تسک گروهی دوم اکنون مجاز است");
    drop(second);
    assert!(
        acquire_single_op(&h.state.ops, "C:\\other\\video2.mkv").is_err(),
        "عملیات تکی در حین batch باید رد شود"
    );

    let cancelled = cancel_active_pipeline(&h.state).expect("لغو");
    assert!(cancelled);
    // پرچم batch ست شده (همان Arc پرچم control)
    assert!(control.is_cancelled());
    // پرچم عملیات تکیِ نامرتبط دست‌نخورده — لغو هرگز سرریز نمی‌شود
    assert!(
        !single.cancel.load(Ordering::SeqCst),
        "لغو pipeline نباید عملیات تکی نامرتبط را لغو کند"
    );
    // بدون pipeline منتشرشده، لغو بی‌اثر و بی‌خطر است
    drop(control);
    // control هنوز منتشر است (drop(control) فقط Arc محلی را کم می‌کند)
    let published = h.state.pipeline.lock().unwrap().as_ref().map(Arc::clone);
    if let Some(c) = published {
        assert!(cancel_active_pipeline(&h.state).expect("لغو دوباره"));
        assert!(c.is_cancelled());
    }
    drop(single);
    drop(guard);
}

// ---------------------------------------------------------------------------
// حالت خودکار (فاز ۱) — سیاست بک‌اند، NeedsReview و گزارش batch
// ---------------------------------------------------------------------------

#[test]
fn local_only_never_attempts_online_download_and_offers_local_import() {
    let h = Harness::new("preset-local-only");
    let video = h.video("Movie.mkv");
    h.probe_json(&video, JSON_NONE);
    h.state.settings.lock().unwrap().processing_preset = ProcessingPreset::LocalOnly;

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::StoreError("credential access must not occur"),
        Some(h.dir.clone()),
    );

    match run.outcome(&video) {
        ItemOutcome::Skipped { reason } => assert!(reason.contains("آنلاین")),
        other => panic!("انتظار رد امنِ بدون دانلود، دریافت: {other:?}"),
    }
    assert_eq!(run.summary.counts.downloaded, 0);
    assert_eq!(run.summary.counts.provider_downloaded, 0);
    let recovery = run
        .artifacts(&video)
        .recovery
        .as_ref()
        .expect("اقدام محلی باید در دسترس باشد");
    assert!(!recovery.internet_search);
    assert!(recovery.import_subtitle);
}

#[test]
fn complete_preset_uses_all_three_validated_sync_strategies() {
    let h = Harness::sidecar_mode("preset-complete-sync");
    h.set_ffs("success");
    let video = h.video("Movie.mkv");
    h.probe_json(&video, JSON_NONE);
    h.sidecar(&video, ".fa.srt", SRT_FA_A);
    h.state.settings.lock().unwrap().processing_preset = ProcessingPreset::Complete;

    let run = run_auto(&h, vec![video.clone()], None, None);

    assert!(matches!(run.outcome(&video), ItemOutcome::Synced { .. }));
    assert_eq!(run.artifacts(&video).sync_attempts.len(), 3);
}

/// اجرای pipeline در حالت خودکار — مثل فرانتِ دکمهٔ «پردازش کامل خودکار».
fn run_auto(
    h: &Harness,
    videos: Vec<PathBuf>,
    staging: Option<PathBuf>,
    report_dir: Option<PathBuf>,
) -> Run {
    // سیاست پردازش در موتور همیشه خودکار است؛ پرچم report فقط برای گزارش batch
    run_pipeline_core(
        Arc::clone(&h.state),
        videos
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect(),
        Vec::new(),
        None,
        KeyChoice::Missing,
        staging,
        true,
        report_dir,
        None,
        Vec::new(),
    )
}

/// دو Track فارسی با محتوای متفاوت (دیالوگ در برابر تبلیغ) — سیاست خودکار
/// باید بدون هیچ مانع تصمیم، Track دیالوگ را انتخاب کند و دلیلش را ثبت کند.
#[test]
fn auto_mode_scores_tracks_and_picks_best_without_decision() {
    let h = Harness::new("auto-track-best");
    h.set_ffs("success");
    h.set_ffmpeg_mode("by-stream");
    let video = h.video("Show.S01E06.mkv");
    h.probe_json(&video, JSON_TWO_FA);

    let run = run_auto(&h, vec![video.clone()], None, None);

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert!(
        run.decisions.is_empty(),
        "حالت خودکار نباید مانع تصمیم بسازد: {:?}",
        run.decisions
    );
    assert!(
        matches!(run.outcome(&video), ItemOutcome::SoftSubbed { .. }),
        "counts={:?} items={:?}",
        run.summary.counts,
        run.summary.items
    );
    let record = run
        .artifacts(&video)
        .auto_decision
        .as_ref()
        .expect("رکورد تصمیم خودکار باید ثبت شود");
    assert!(matches!(
        record.kind,
        super::types::DecisionKind::EmbeddedTrack
    ));
    assert!(
        record.chosen.starts_with("#2 "),
        "برنده باید Track دیالوگ (استریم ۲) باشد: {} — دلایل: {:?}",
        record.chosen,
        record.reasons
    );
    assert!(!record.reasons.is_empty());
}

/// دو Track فارسی با محتوای تقریباً یکسان — سیاست خودکار حدس نمی‌زند؛
/// آیتم NeedsReview می‌شود و گزارش batch ماندگار همان را نشان می‌دهد.
#[test]
fn auto_mode_equal_tracks_become_needs_review_with_report() {
    let h = Harness::new("auto-track-tie");
    h.set_ffs("success");
    h.set_ffmpeg_mode("success"); // هر دو Track خروجی یکسان می‌گیرند
    let video = h.video("Show.S01E07.mkv");
    h.probe_json(&video, JSON_TWO_FA);
    let runs_dir = h.dir.join("runs");

    let run = run_auto(&h, vec![video.clone()], None, Some(runs_dir.clone()));

    match run.outcome(&video) {
        ItemOutcome::NeedsReview { reason } => assert!(!reason.is_empty(), "{reason}"),
        other => panic!("انتظار NeedsReview، دریافت: {other:?}"),
    }
    assert_eq!(run.summary.counts.needs_review, 1);
    assert!(run.decisions.is_empty());

    // گزارش batch ماندگار — اتمیک، با autoMode و شمارش needsReview درست
    let report_path = runs_dir.join(format!("run-{}.json", run.summary.run_id));
    let value: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&report_path).expect("گزارش باید نوشته شده باشد"))
            .expect("گزارش باید JSON معتبر باشد");
    assert_eq!(value["autoMode"], true);
    assert_eq!(value["summary"]["counts"]["needsReview"], 1);
    assert_eq!(
        value["summary"]["items"][0]["outcome"]["kind"],
        "needsReview"
    );
}

/// آرشیو با دو tier کیفیت (1080p/720p) — سیاست خودکار تنها کاندیدای tier
/// برتر را انتخاب می‌کند؛ در حالت تعاملی همین سناریو مانع تصمیم می‌سازد.
#[test]
fn auto_mode_resolves_archive_tie_by_quality_tier() {
    let h = Harness::new("auto-archive-quality");
    h.set_ffs("success");
    h.set_ffmpeg_mode("success");
    h.set_subsource_tool("write-manifest-archives-quality");
    h.set_seven_zip_tool();
    let video = h.video("Show.S01E05.mkv");
    h.probe_json(&video, JSON_NONE);

    let run = run_auto(&h, vec![video.clone()], Some(h.dir.clone()), None);

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert!(run.decisions.is_empty());
    assert!(matches!(
        run.outcome(&video),
        ItemOutcome::SoftSubbed { .. }
    ));
    let record = run
        .artifacts(&video)
        .auto_decision
        .as_ref()
        .expect("رکورد تصمیم آرشیو");
    assert!(matches!(
        record.kind,
        super::types::DecisionKind::ArchiveCandidate
    ));
    assert!(
        record.chosen.contains("1080p"),
        "برنده باید tier 1080p باشد: {}",
        record.chosen
    );
}

/// Track متنی بدون tag — سیاست خودکار بهترین کاندیدا را ارتقا می‌دهد
/// (معادل تصمیم کاربر در مسیر review) و نتیجه مثل سابق سینک و SoftSub می‌شود.
#[test]
fn auto_mode_reviews_untagged_track_and_promotes_best() {
    let h = Harness::new("auto-review-best");
    h.set_ffs("success");
    h.set_ffmpeg_mode("dialogue");
    let video = h.video("Show.S01E08.mkv");
    h.probe_json(&video, JSON_UNTAGGED);

    let run = run_auto(&h, vec![video.clone()], None, None);

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert!(run.decisions.is_empty());
    assert!(
        matches!(run.outcome(&video), ItemOutcome::SoftSubbed { .. }),
        "counts={:?} items={:?}",
        run.summary.counts,
        run.summary.items
    );
    let record = run
        .artifacts(&video)
        .auto_decision
        .as_ref()
        .expect("رکورد تصمیم review");
    assert!(matches!(
        record.kind,
        super::types::DecisionKind::ReviewTrack
    ));
}

/// هیچ Track متنی شواهد فارسی ندارد — سیاست خودکار صادقانه skip می‌کند
/// (معادل «بررسی محتوا فارسی تأیید نکرد» مسیر تعاملی)، نه NeedsReview بی‌مورد.
#[test]
fn auto_mode_no_persian_evidence_skips_honestly() {
    let h = Harness::new("auto-review-latin");
    h.set_ffs("success");
    h.set_ffmpeg_mode("latin");
    let video = h.video("Show.S01E09.mkv");
    h.probe_json(&video, JSON_UNTAGGED);

    let run = run_auto(&h, vec![video.clone()], None, None);

    assert!(run.decisions.is_empty());
    // skip امتیازدهی در stage_status می‌ماند (اطلاعاتی) — آیتم بدون زیرنویس
    // داخلی، طبق جریان عادی به دانلود می‌رود و اینجا ابزار دانلود ندارد

    // فقط outcome مهم است — stage_status ممکن است توسط مرحله‌های بعدی
    // (ProviderSearch) تغییر کند؛ Skipped بودن outcome نهایی کافی است
    assert!(matches!(run.outcome(&video), ItemOutcome::Skipped { .. }));
    assert_eq!(run.summary.counts.needs_review, 0);
}

/// دو sidecar فارسی با کیفیت متفاوت — سیاست خودکار قوی‌تر را برمی‌دارد.
#[test]
fn auto_mode_picks_stronger_sidecar_without_decision() {
    let h = Harness::new("auto-sidecar-best");
    h.set_ffs("success");
    h.set_ffmpeg_mode("success");
    let video = h.video("Show.S01E10.mkv");
    h.probe_json(&video, JSON_NONE);
    // sidecar ضعیف: یک cue کوتاه؛ sidecar قوی: ۱۲ cue دیالوگ کامل
    h.sidecar(
        &video,
        ".fa.srt",
        "1\r\n00:00:01,000 --> 00:00:02,000\r\nسلام\r\n",
    );
    let strong: String = (1..=12)
        .map(|i| {
            format!(
                "{i}\r\n00:{i:02}:00,000 --> 00:{i:02}:05,000\r\nجملهٔ گفتگوی طبیعی شمارهٔ {i} با متن کامل فارسی برای صحنهٔ فیلم\r\n\r\n"
            )
        })
        .collect();
    h.sidecar(&video, ".fa.2.srt", &strong);

    let run = run_auto(&h, vec![video.clone()], None, None);

    assert!(run.decisions.is_empty());
    assert!(matches!(
        run.outcome(&video),
        ItemOutcome::SoftSubbed { .. }
    ));
    let record = run
        .artifacts(&video)
        .auto_decision
        .as_ref()
        .expect("رکورد تصمیم sidecar");
    assert!(matches!(
        record.kind,
        super::types::DecisionKind::SyncSidecar
    ));
    assert!(
        record.chosen.contains(".fa.2.srt"),
        "برنده باید sidecar قوی باشد: {}",
        record.chosen
    );
}

/// دو sidecar تقریباً هم‌ارزش — سیاست خودکار حدس نمی‌زند؛ NeedsReview.
#[test]
fn auto_mode_equal_sidecars_become_needs_review() {
    let h = Harness::new("auto-sidecar-tie");
    h.set_ffs("success");
    h.set_ffmpeg_mode("success");
    let video = h.video("Show.S01E11.mkv");
    h.probe_json(&video, JSON_NONE);
    let version = |suffix: &str| -> String {
        (1..=12)
            .map(|i| {
                format!(
                    "{i}\r\n00:{i:02}:00,000 --> 00:{i:02}:05,000\r\nجملهٔ گفتگوی طبیعی شمارهٔ {i} با متن کامل فارسی {suffix}\r\n\r\n"
                )
            })
            .collect()
    };
    h.sidecar(&video, ".fa.srt", &version("نسخهٔ اول"));
    h.sidecar(&video, ".fa.2.srt", &version("نسخهٔ دوم"));

    let run = run_auto(&h, vec![video.clone()], None, None);

    assert!(run.decisions.is_empty());
    match run.outcome(&video) {
        ItemOutcome::NeedsReview { reason } => {
            assert!(reason.contains("هم‌امتیاز"), "{reason}")
        }
        other => panic!("انتظار NeedsReview، دریافت: {other:?}"),
    }
    assert_eq!(run.summary.counts.needs_review, 1);
}

// ---------------------------------------------------------------------------
// فاز ۲ — پروفایل‌ها و قالب نام خروجی
// ---------------------------------------------------------------------------

/// اجرای pipeline در حالت sidecar — نام خروجی قرارداد ثابت دارد (هم‌نام ویدیو).
fn run_sidecar(h: &Harness, video: &Path) -> Run {
    {
        let mut settings = h.state.settings.lock().unwrap();
        settings.processing.subtitle_output_mode = crate::settings::SubtitleOutputMode::Sidecar;
    }
    run_pipeline_core(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        Vec::new(),
        None,
        KeyChoice::Missing,
        None,
        false,
        None,
        None,
        Vec::new(),
    )
}

/// خروجی sidecar همیشه هم‌نام خود ویدیوست (قرارداد ثابت بدون قالب کاربر) —
/// برای اپیزود هم همان نام کامل فایل ویدیو است.
#[test]
fn sidecar_output_always_uses_video_name() {
    let h = Harness::new("naming-video-name");
    h.set_ffs("success");
    h.set_ffmpeg_mode("success");
    let video = h.video("Show.S01E05.1080p.mkv");
    h.probe_json(&video, JSON_NONE);
    h.sidecar(&video, ".fa.srt", SRT_FA_A);

    let run = run_sidecar(&h, &video);

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    match run.outcome(&video) {
        ItemOutcome::Synced { output_path } => {
            let name = output_path.rsplit(['\\', '/']).next().unwrap_or_default();
            assert_eq!(name, "Show.S01E05.1080p.srt", "output={output_path}");
        }
        other => panic!("انتظار Synced، دریافت: {other:?}"),
    }
    let target = video.parent().unwrap().join("Show.S01E05.1080p.srt");
    assert!(target.is_file(), "خروجی نهایی باید هم‌نام ویدیو باشد");
    assert!(
        video
            .parent()
            .unwrap()
            .join("Show.S01E05.1080p.fa.srt")
            .is_file(),
        "sidecar ورودی کاربر باید حفظ شود"
    );
    assert!(
        !video
            .parent()
            .unwrap()
            .join("Show.S01E05.1080p.fa.synced.srt")
            .exists(),
        "نام قدیمی .fa.synced.srt نباید ساخته شود"
    );
    assert_eq!(run.summary.counts.synced, 1);
}

/// فایل موجود در مقصد → تعارض با حفظ هر دو فایل (policy no-overwrite دقیقاً
/// مثل قبل روی نام ثابت برقرار است). فایل مقصد بعد از بازبینی sidecarها و در
/// میانهٔ سینک تزریق می‌شود — مثل هم‌زمانی دو اجرا یا ساخت فایل خارجی.
#[test]
fn fixed_name_output_collision_preserves_existing_file() {
    let h = Harness::sidecar_mode("naming-fixed-conflict");
    h.set_ffs("slow");
    let video = h.video("Show.S01E05.mkv");
    h.probe_json(&video, JSON_NONE);
    h.sidecar(&video, ".fa.srt", SRT_FA_A);

    let conflict_target = video.parent().unwrap().join("Show.S01E05.srt");
    let st = Arc::clone(&h.state);
    let inject_target = conflict_target.clone();
    let watcher = std::thread::spawn(move || {
        assert!(
            wait_for_snapshot(&st, Duration::from_secs(60), |snap| {
                snap.stage == PipelineStage::Syncing && snap.active > 0
            }),
            "سینک کند باید شروع شود"
        );
        fs::write(&inject_target, GARBAGE).unwrap();
    });

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Missing,
        None,
    );
    watcher.join().expect("watcher نباید panic کند");

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    match run.outcome(&video) {
        ItemOutcome::OutputConflict { preserved_path } => {
            assert!(
                preserved_path.ends_with("Show.S01E05.srt"),
                "preserved={preserved_path}"
            );
        }
        other => panic!("انتظار OutputConflict، دریافت: {other:?}"),
    }
    assert_eq!(
        fs::read(&conflict_target).unwrap(),
        GARBAGE,
        "فایل موجود باید بیت‌به‌بیت حفظ شده باشد"
    );
    assert_eq!(run.summary.counts.conflicts, 1);
    // هیچ کپی موازی با پسوند دیگری ساخته نشده — فقط تعارض حفظ شده
    let siblings: Vec<String> = fs::read_dir(video.parent().unwrap())
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        siblings.iter().filter(|n| *n == "Show.S01E05.srt").count(),
        1,
        "فقط فایل حفظ‌شده باید وجود داشته باشد: {siblings:?}"
    );
}

// ---------------------------------------------------------------------------
// فاز ۴ — جست‌وجوی چندمنبعه (Provider جایگزین)
// ---------------------------------------------------------------------------

/// پاسخ جست‌وجوی OpenSubtitles برای یک نتیجهٔ منطبق
const OS_SEARCH_JSON: &str = r#"{"data": [
    {"id": "os-1", "attributes": {
        "release": "Show.S01E05.1080p.WEB-DL",
        "votes": 42, "ratings": 7.5, "foreign_parts_only": false,
        "feature_details": {"title": "Show", "season": 1, "episode": 5, "year": 2023},
        "files": [{"file_id": 12345, "file_name": "Show.S01E05.fa.srt", "size": 256}]
    }}
]}"#;

/// نتیجهٔ فیلم — بدون فصل/قسمت؛ فقط عنوان/سال/کیفیت باید امتیاز را از
/// آستانهٔ انتخاب خودکار عبور دهد (رگرسیون: فیلم هرگز انتخاب نمی‌شد).
const OS_SEARCH_MOVIE_JSON: &str = r#"{"data": [
    {"id": "os-movie-1", "attributes": {
        "release": "Movie.A.2023.1080p.WEB-DL",
        "votes": 42, "ratings": 7.5, "foreign_parts_only": false,
        "feature_details": {"title": "Movie A", "year": 2023},
        "files": [{"file_id": 54321, "file_name": "Movie.A.2023.fa.srt", "size": 256}]
    }}
]}"#;

const OS_DOWNLOAD_MOVIE_JSON: &str = r#"{"link": "https://dl.example/54321.srt", "file_name": "Movie.A.2023.fa.srt", "remaining": 4}"#;

const OS_DOWNLOAD_JSON: &str = r#"{"link": "https://dl.example/12345.srt", "file_name": "Show.S01E05.fa.srt", "remaining": 4}"#;

/// زیرنویس فارسی معتبر که به‌عنوان بایت‌های «دانلودشده» برمی‌گردد
const OS_SUB_BODY: &str = "1\r\n00:00:01,000 --> 00:00:04,000\r\nسلام از منبع جایگزین\r\n";

/// تنظیم provider جعلی — فچ از fixture JSON/بایت‌ها بدون هیچ شبکه‌ای
#[allow(dead_code)]
struct ProviderFixture {
    api_key: String,
    search_body: String,
    download_body: String,
    subtitle_body: String,
    search_status: u16,
}

/// اجرای pipeline با provider جایگزین فعال
#[allow(clippy::too_many_arguments)]
fn run_pipeline_with_provider(
    state: Arc<AppState>,
    paths: Vec<String>,
    key: KeyChoice,
    provider: Option<ProviderFixture>,
) -> Run {
    // staging زیر پوشهٔ هارنس — تا fake_subsource فایل .fake_mode را پیدا کند
    let staging_base: Option<PathBuf> = paths
        .first()
        .and_then(|p| Path::new(p).parent().map(Path::to_path_buf));
    {
        let mut settings = state.settings.lock().unwrap();
        settings.processing.subtitle_output_mode = crate::settings::SubtitleOutputMode::Sidecar;
        let _ = &mut settings;
    }
    let guard = acquire_batch_op(&state.ops).expect("admission باید موفق باشد");
    let run_id = format!("run-e2e-p4-{}", std::process::id());
    let control = Arc::new(PipelineControl::from_guard(
        &guard,
        run_id.clone(),
        "تست e2e فاز ۴",
    ));
    {
        let mut published = state.pipeline.lock().unwrap();
        *published = Some(Arc::clone(&control));
    }
    let events: Arc<Mutex<Vec<PipelineEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let input = PipelineInput::Files {
        paths,
        context_paths: Vec::new(),
        user_subtitles: Vec::new(),
    };

    let events_for_sink = Arc::clone(&events);
    let sink = Arc::new(Mutex::new(Box::new(move |event: PipelineEvent| {
        let pending = match &event {
            PipelineEvent::State { snapshot } => snapshot.pending_decision.clone(),
            _ => None,
        };
        events_for_sink.lock().unwrap().push(event);
        if let (Some(res), Some(dec)) = (&None::<Resolver>, pending) {
            let _ = (res, dec);
        }
    }) as Box<dyn FnMut(PipelineEvent) + Send>));

    let key_fn: Arc<dyn Fn() -> Result<Option<String>, String> + Send + Sync> = match key {
        KeyChoice::Missing => Arc::new(|| Ok(None)),
        KeyChoice::Present(k) => Arc::new(move || Ok(Some(k.to_string()))),
        KeyChoice::StoreError(e) => Arc::new(move || Err(e.to_string())),
    };

    let state_for_worker = Arc::clone(&state);
    let handle = std::thread::spawn(move || {
        let provider_search = provider.map(|fx| {
            let search_body = fx.search_body.clone();
            let download_body = fx.download_body.clone();
            let subtitle_body = fx.subtitle_body.clone();
            let search_status = fx.search_status;
            // Arc leak امن در تست — closure باید lifetime pipeline داشته باشد.
            // OpenSubtitles با fixture پاسخ می‌دهد؛ دو منبع کلید-آزاد/کلیددار
            // دیگر پاسخ خالی معتبر می‌دهند تا گزارش‌ها شفاف بمانند و هیچ
            // درخواست واقعی شبکه‌ای انجام نشود. لینک دانلود موقت OpenSubtitles
            // روی دامنهٔ جداست و باید بدنهٔ زیرنویس را برگرداند.
            let fetch = move |request: &crate::providers::HttpRequest| {
                let url = request.url.as_str();
                if url.contains("api.opensubtitles.com") {
                    let status = if url.contains("/subtitles?") {
                        search_status
                    } else {
                        200
                    };
                    let body = if url.contains("/subtitles?") {
                        search_body.clone()
                    } else if url.contains("/downloads") {
                        download_body.clone()
                    } else {
                        subtitle_body.clone()
                    };
                    return Ok(crate::providers::HttpResponse {
                        status,
                        body: body.into_bytes(),
                    });
                }
                if url.contains("podnapisi.net") {
                    return Ok(crate::providers::HttpResponse {
                        status: 200,
                        body: br#"{"data":[]}"#.to_vec(),
                    });
                }
                if url.contains("subdl.com") {
                    return Ok(crate::providers::HttpResponse {
                        status: 200,
                        body: br#"{"status":true,"subtitles":[]}"#.to_vec(),
                    });
                }
                // لینک دانلود موقت OpenSubtitles (dl.example در fixture)
                Ok(crate::providers::HttpResponse {
                    status: 200,
                    body: subtitle_body.clone().into_bytes(),
                })
            };
            let leaked: crate::providers::HttpFetch<'static> = Box::leak(Box::new(fetch)
                as Box<
                    dyn Fn(
                            &crate::providers::HttpRequest,
                        ) -> Result<
                            crate::providers::HttpResponse,
                            crate::providers::ProviderError,
                        > + Send
                        + Sync,
                >);
            super::engine::ProviderSearchIo {
                os_api_key: fx.api_key.clone(),
                subdl_api_key: None,
                fetch: crate::providers::HttpFetchKind::Injected(leaked),
                stats: None,
                stats_dir: None,
            }
        });
        let io = PipelineIo {
            key_provider: &*key_fn,
            staging_base: staging_base.as_deref(),
            report_dir: None,
            auto_mode: false,
            provider_search,
            history: None,
        };
        let cleanup = WorkerCleanup::new(&state_for_worker, run_id, guard);
        run_worker(&state_for_worker, &control, cleanup, input, &sink, &io);
    });
    handle.join().expect("worker نباید panic کند");

    assert!(acquire_batch_op(&state.ops).is_ok());
    assert!(state.pipeline.lock().unwrap().is_none());

    let summary = events
        .lock()
        .unwrap()
        .iter()
        .find_map(|e| match e {
            PipelineEvent::Done { summary } => Some(summary.clone()),
            _ => None,
        })
        .expect("رویداد Done باید صادر شده باشد");
    let captured_events = events.lock().unwrap().clone();
    Run {
        summary,
        decisions: Vec::new(),
        events: captured_events,
    }
}

/// SubSource شکست می‌خورد اما OpenSubtitles نتیجهٔ منطبق می‌دهد →
/// آیتم Synced با artifact شفاف منبع جایگزین.
#[test]
fn provider_fallback_succeeds_when_subsource_fails() {
    let h = Harness::new("p4-provider-fallback-ok");
    h.set_ffs("success");
    h.set_ffmpeg_mode("success");
    h.set_subsource_tool("fail-only"); // دانلود SubSource عمداً شکست می‌خورد
    let video = h.video("Show.S01E05.1080p.mkv");
    h.probe_json(&video, JSON_NONE);

    let fx = ProviderFixture {
        api_key: String::from("test-key"),
        search_body: String::from(OS_SEARCH_JSON),
        download_body: String::from(OS_DOWNLOAD_JSON),
        subtitle_body: String::from(OS_SUB_BODY),
        search_status: 200,
    };
    let run = run_pipeline_with_provider(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        KeyChoice::Missing,
        Some(fx),
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    match run.outcome(&video) {
        ItemOutcome::Synced { output_path } => {
            let name = output_path.rsplit(['\\', '/']).next().unwrap_or_default();
            assert!(
                name.ends_with(".srt") && name == "Show.S01E05.1080p.srt",
                "خروجی سینک‌شده باید دقیقاً هم‌نام ویدیو باشد: {output_path}"
            );
        }
        other => panic!("انتظار Synced، دریافت: {other:?}"),
    }
    let artifact = run
        .artifacts(&video)
        .provider_search
        .as_ref()
        .expect("artifact");
    assert_eq!(artifact.chosen_provider.as_deref(), Some("opensubtitles"));
    assert_eq!(artifact.result_count, 1);
    // گزارش SubSource شکست را صادقانه نشان می‌دهد ولی مانع نتیجهٔ منبع دیگر نیست
    let subsource = artifact
        .reports
        .iter()
        .find(|r| r.provider == "subsource")
        .expect("گزارش SubSource باید باشد");
    assert!(subsource.error.is_some(), "SubSource باید خطا داشته باشد");
    let os = artifact
        .reports
        .iter()
        .find(|r| r.provider == "opensubtitles")
        .expect("گزارش OpenSubtitles باید باشد");
    assert_eq!(os.results_count, 1);
    assert!(os.error.is_none());
    assert_eq!(run.summary.counts.provider_downloaded, 1);
    assert!(
        run.artifacts(&video).recovery.is_none(),
        "ویدیوی موفق نباید اقدام جایگزین بگیرد"
    );
    // زیرنویس جانمایی‌شده باید واقعاً کنار ویدیو باشد و برای sync استفاده شده
    let synced = video.parent().unwrap().join("Show.S01E05.1080p.srt");
    assert!(synced.is_file(), "خروجی سینک‌شده باید موجود باشد");
    assert!(
        !video
            .parent()
            .unwrap()
            .join("Show.S01E05.1080p.fa.srt")
            .exists(),
        "ورودی موقت دانلود Provider باید پس از جانمایی نهایی حذف شود"
    );
}

/// فیلم بدون زیرنویس داخلی + نتیجهٔ Provider بدون فصل/قسمت → انتخاب خودکار
/// باید کار کند (رگرسیون: سقف امتیاز فیلم ۰٫۵ بود و هرگز به آستانه نمی‌رسید).
#[test]
fn provider_fallback_selects_movie_result_by_title_and_year() {
    let h = Harness::new("p4-provider-movie-ok");
    h.set_ffs("success");
    h.set_ffmpeg_mode("success");
    h.set_subsource_tool("fail-only");
    let video = h.video("Movie.A.2023.720p.mkv");
    h.probe_json(&video, JSON_NONE);

    let fx = ProviderFixture {
        api_key: String::from("test-key"),
        search_body: String::from(OS_SEARCH_MOVIE_JSON),
        download_body: String::from(OS_DOWNLOAD_MOVIE_JSON),
        subtitle_body: String::from(OS_SUB_BODY),
        search_status: 200,
    };
    let run = run_pipeline_with_provider(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        KeyChoice::Missing,
        Some(fx),
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert!(
        matches!(run.outcome(&video), ItemOutcome::Synced { .. }),
        "فیلم باید از منبع آنلاین سینک شود: {:?}",
        run.outcome(&video)
    );
    let artifact = run
        .artifacts(&video)
        .provider_search
        .as_ref()
        .expect("artifact جست‌وجوی فیلم");
    assert_eq!(artifact.chosen_provider.as_deref(), Some("opensubtitles"));
    assert_eq!(artifact.result_count, 1);
    assert_eq!(run.summary.counts.provider_downloaded, 1);
    let sync_input = run
        .artifacts(&video)
        .sync_input_path
        .as_deref()
        .expect("مسیر ورودی سینک فیلم");
    assert!(
        sync_input.ends_with("Movie.A.2023.720p.fa.srt"),
        "زیرنویس Provider باید هم‌نام ویدیو جانمایی شود: {sync_input}"
    );
}

/// SubSource واقعی با exit code 0 هم 401 می‌دهد → نباید «موفق» یا skip بی‌دلیل
/// شود؛ آیتم باید Failed با دلیل احراز هویت باشد و pipeline کامل بماند.
#[test]
fn subsource_silent_auth_failure_is_reported_not_masked() {
    let h = Harness::new("p4-subsource-silent-auth");
    h.set_ffs("success");
    h.set_ffmpeg_mode("success");
    h.set_subsource_tool("silent-auth-failure");
    let video = h.video("Show.S01E09.1080p.mkv");
    h.probe_json(&video, JSON_NONE);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        None,
        KeyChoice::Missing,
        video.parent().map(Path::to_path_buf),
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    match run.outcome(&video) {
        ItemOutcome::Failed { reason } => {
            assert!(
                reason.contains("احراز هویت") || reason.contains("401"),
                "دلیل باید شکست احراز هویت باشد: {reason}"
            );
        }
        other => panic!("انتظار Failed، دریافت: {other:?}"),
    }
    assert_eq!(run.summary.counts.failed, 1);
    assert_eq!(run.summary.counts.skipped, 0);
}

/// OpenSubtitles هم شکست می‌خورد → آیتم Failed با دلیل صادقانه؛ pipeline کامل
/// می‌شود و هیچ panic/تلاش بی‌نهایتی رخ نمی‌دهد.
#[test]
fn provider_fallback_failure_is_contained_and_reported() {
    let h = Harness::new("p4-provider-fallback-fail");
    h.set_ffs("success");
    h.set_ffmpeg_mode("success");
    h.set_subsource_tool("fail-only");
    let video = h.video("Show.S01E06.mkv");
    h.probe_json(&video, JSON_NONE);

    let fx = ProviderFixture {
        api_key: String::from("test-key"),
        search_body: String::from("{}"), // پاسخ بدون data — InvalidResponse
        download_body: String::new(),
        subtitle_body: String::new(),
        search_status: 200,
    };
    let run = run_pipeline_with_provider(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        KeyChoice::Missing,
        Some(fx),
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    match run.outcome(&video) {
        ItemOutcome::Failed { .. } => {
            // نتیجهٔ Provider جایگزین شکست خورد → Failed با هر دلیل واقعی
        }
        other => panic!("انتظار Failed، دریافت: {other:?}"),
    }
    let artifact = run
        .artifacts(&video)
        .provider_search
        .as_ref()
        .expect("artifact");
    let os = artifact
        .reports
        .iter()
        .find(|r| r.provider == "opensubtitles")
        .expect("گزارش OpenSubtitles");
    // OpenSubtitles موفق بود (بدون خطا) ولی نتیجه‌ای نداشت — ۰ نتیجه
    assert!(os.error.is_none(), "{:?}", os.error);
    assert_eq!(os.results_count, 0);
    assert_eq!(run.summary.counts.provider_downloaded, 0);
}

/// نتیجهٔ فصل/قسمت متضاد → disqualified؛ بدون نتیجهٔ confident → NeedsReview
#[test]
fn provider_mismatched_episode_becomes_needs_review() {
    let h = Harness::new("p4-provider-needs-review");
    h.set_ffs("success");
    h.set_ffmpeg_mode("success");
    h.set_subsource_tool("fail-only");
    let video = h.video("Show.S01E05.mkv");
    h.probe_json(&video, JSON_NONE);

    // نتیجه با فصل/قسمت متفاوت — رد قطعی در scoring
    let mismatch_json = r#"{"data": [
        {"id": "x", "attributes": {
            "release": "Other.S01E09.1080p",
            "votes": 100,
            "feature_details": {"title": "Show", "season": 1, "episode": 9},
            "files": [{"file_id": 999, "file_name": "x.srt", "size": 256}]
        }}
    ]}"#;
    let fx = ProviderFixture {
        api_key: String::from("test-key"),
        search_body: String::from(mismatch_json),
        download_body: String::from(OS_DOWNLOAD_JSON),
        subtitle_body: String::from(OS_SUB_BODY),
        search_status: 200,
    };
    let run = run_pipeline_with_provider(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        KeyChoice::Missing,
        Some(fx),
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    match run.outcome(&video) {
        ItemOutcome::NeedsReview { reason } => {
            assert!(reason.contains("اطمینان"), "{reason}");
        }
        other => panic!("انتظار NeedsReview، دریافت: {other:?}"),
    }
    let artifact = run
        .artifacts(&video)
        .provider_search
        .as_ref()
        .expect("artifact");
    assert_eq!(artifact.chosen_provider, None);
    assert_eq!(
        artifact.result_count, 1,
        "Provider یک نتیجهٔ خام برگردانده که disqualified شد"
    );
}

/// بدون هیچ کلید، هیچ Provider خودکاری وارد چرخش نمی‌شود؛ نه درخواست
/// بیهوده‌ای زده می‌شود و نه پیام «همهٔ منابع بررسی شد». آیتم با اقدام
/// جایگزین صادقانه برمی‌گردد و pipeline کامل می‌شود.
/// ZIP واقعی‌شکل Odd Taxi: هر عضو باید به قسمت خودش برسد، سینک شود و
/// ویدیوی اصلی دست‌نخورده بماند. این تست مسیر Import → Matching → Sync →
/// Sidecar را کامل طی می‌کند (با ابزارهای جعلی، بدون شبکه).
#[test]
fn user_zip_import_matches_and_syncs_each_episode() {
    use std::io::Write;

    let h = Harness::sidecar_mode("import-zip");
    h.set_ffs("success");
    h.set_ffmpeg_mode("success");
    let videos: Vec<PathBuf> = (1..=2)
        .map(|episode| {
            let video = h.video(&format!("{episode:02}. Odd Taxi [@Anime_Hub_Network].mkv"));
            h.probe_json(&video, JSON_NONE);
            video
        })
        .collect();
    let original_bytes: Vec<Vec<u8>> = videos.iter().map(|video| h.video_bytes(video)).collect();

    let zip_path = h.dir.join("Odd Taxi E1-13.zip");
    {
        let file = fs::File::create(&zip_path).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        for episode in 1..=2 {
            writer
                .start_file(format!("Odd_Taxi_-_{episode:02}_[AnimDL.ir]_.srt"), options)
                .unwrap();
            writer.write_all(SRT_FA_A.as_bytes()).unwrap();
        }
        writer.finish().unwrap();
    }

    let run = run_pipeline_with_import(
        Arc::clone(&h.state),
        videos
            .iter()
            .map(|video| video.to_string_lossy().into_owned())
            .collect(),
        vec![zip_path.to_string_lossy().into_owned()],
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    for (index, video) in videos.iter().enumerate() {
        let artifacts = run.artifacts(video);
        assert!(
            matches!(
                artifacts.imported_subtitle.as_ref().map(|item| item.status),
                Some(crate::pipeline::types::ImportedSubtitleStatus::Matched)
            ),
            "قسمت {} باید از ZIP تطبیق شده باشد: {:?}",
            index + 1,
            artifacts.imported_subtitle
        );
        match run.outcome(video) {
            ItemOutcome::Synced { output_path } => {
                assert!(Path::new(output_path).is_file(), "خروجی سینک‌شده موجود نیست");
            }
            other => panic!("قسمت {}: انتظار Synced، دریافت {other:?}", index + 1),
        }
        assert_eq!(
            h.video_bytes(video),
            original_bytes[index],
            "فایل ویدیوی اصلی نباید تغییر کند"
        );
        assert!(
            artifacts.recovery.is_none(),
            "قسمت موفق نباید اقدام جایگزین بگیرد"
        );
    }
}

#[test]
fn provider_without_key_reports_no_automatic_source_not_fatal() {
    let h = Harness::new("p4-provider-no-key");
    h.set_ffs("success");
    h.set_ffmpeg_mode("success");
    h.set_subsource_tool("fail-only");
    let video = h.video("Show.S01E07.mkv");
    h.probe_json(&video, JSON_NONE);

    let fx = ProviderFixture {
        api_key: String::new(), // کلید OpenSubtitles عمداً خالی
        search_body: String::new(),
        download_body: String::new(),
        subtitle_body: String::new(),
        search_status: 200,
    };
    let run = run_pipeline_with_provider(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        KeyChoice::Missing,
        Some(fx),
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    let artifact = run
        .artifacts(&video)
        .provider_search
        .as_ref()
        .expect("artifact");
    assert!(
        artifact
            .reports
            .iter()
            .all(|r| r.provider != "opensubtitles" && r.provider != "podnapisi"),
        "منبع بی‌کلید/حذف‌شده نباید وارد چرخش شود: {:?}",
        artifact.reports
    );
    assert_eq!(artifact.chosen_provider, None);
    assert!(
        artifact.reason.contains("هیچ منبع خودکاری"),
        "دلیل باید نبود منبع خودکار باشد: {}",
        artifact.reason
    );
    let recovery = run
        .artifacts(&video)
        .recovery
        .as_ref()
        .expect("اقدام جایگزین برای آیتم بدون زیرنویس");
    assert!(recovery.internet_search);
    assert!(recovery.import_subtitle);
    assert!(run.decisions.is_empty(), "مانع تصمیمی اضافه نمی‌شود");
}

/// فاز ۶ — hook ثبت تاریخچه: run واقعیِ worker با io تاریخچه‌دار، رکوردهای
/// صادقانه روی دیسک می‌نویسد؛ retry_of هم انتقال می‌یابد. ویدیوی ناموجود =
/// نتیجهٔ Failed واقعی بدون هیچ ابزار خارجی.
#[test]
fn history_records_written_for_completed_run_with_retry_link() {
    let h = Harness::new("history-hook");
    h.set_ffs("success");
    h.set_ffmpeg_mode("mux-fail");
    let video = h.video("Show.S01E05.mkv");
    h.probe_json(&video, JSON_ONE_FA);
    let history_dir = h.dir.join("history");

    let run = run_pipeline_core(
        Arc::clone(&h.state),
        vec![video.to_string_lossy().into_owned()],
        Vec::new(),
        None,
        KeyChoice::Missing,
        None,
        false,
        None,
        Some((history_dir.clone(), Some("orig-entry-1".into()))),
        Vec::new(),
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    // آیتم واقعاً Failed شده (mux جعلی شکست می‌خورد) — رکورد تاریخچه باید
    // همان وضعیت صادقانه + لینک retry را روی دیسک ثبت کرده باشد
    assert!(matches!(run.outcome(&video), ItemOutcome::Failed { .. }));
    let entries = crate::history::load_entries(&history_dir);
    assert_eq!(entries.len(), 1, "یک رکورد برای یک آیتم");
    let entry = &entries[0];
    assert_eq!(entry.video_file_name, "Show.S01E05.mkv");
    assert_eq!(entry.status, crate::history::HistoryStatus::Failed);
    assert!(entry.reason.is_some(), "دلیل صادقانه باید ثبت شود");
    assert_eq!(entry.retry_of.as_deref(), Some("orig-entry-1"));
    assert_eq!(entry.run_id, run.summary.run_id);
    // حجم فایل موجود ثبت می‌شود — پایهٔ تطبیق precheck
    assert!(entry.video_size.is_some());
}

// ---------------------------------------------------------------------------
// کشف بین‌فایلی زیرنویس داخلی (S4.5)
// ---------------------------------------------------------------------------

/// سریال: کپی هم‌قسمت با Track داخلی فارسی، مرجع سینک نسخهٔ بدون زیرنویس
/// می‌شود — نه نسخهٔ همسایه و نه فصل دیگر.
#[test]
fn cross_file_series_discovery_uses_same_episode_copy() {
    let h = Harness::sidecar_mode("xfile-series-ok");
    h.set_ffs("success");
    h.set_ffmpeg_mode("dialogue");
    let target = h.video("Show.S01E05.720p.mkv");
    let source = h.video("Show.S01E05.1080p.mkv");
    h.probe_json(&target, JSON_NONE);
    h.probe_json(&source, JSON_ONE_FA);
    h.probe_duration(&target, 2700.0);
    h.probe_duration(&source, 2701.0);
    let target_before = h.video_bytes(&target);
    let source_before = h.video_bytes(&source);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![
            target.to_string_lossy().into_owned(),
            source.to_string_lossy().into_owned(),
        ],
        None,
        KeyChoice::Missing,
        None,
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert!(matches!(run.outcome(&target), ItemOutcome::Synced { .. }));
    // خروجی نهایی هم‌نام هر دو ویدیو ساخته شده و ورودی موقت `.fa.srt` پاک شده است.
    assert!(
        placed_path(&target).is_file(),
        "خروجی نهایی هدف باید جانمایی شود"
    );
    assert!(placed_path(&source).is_file());
    assert!(!extracted_path(&target).exists());
    assert!(!extracted_path(&source).exists());
    // فایل‌های ویدیویی هرگز دست‌کاری نمی‌شوند
    assert_eq!(h.video_bytes(&target), target_before);
    assert_eq!(h.video_bytes(&source), source_before);
    let decision = run
        .artifacts(&target)
        .auto_decision
        .as_ref()
        .expect("تصمیم خودکار کشف باید ثبت شود");
    assert_eq!(decision.kind, super::types::DecisionKind::EmbeddedTrack);
    assert!(
        decision.chosen.contains("Show.S01E05.1080p.mkv"),
        "منبع باید همان کپی هم‌قسمت باشد: {}",
        decision.chosen
    );
    assert!(decision.reasons.iter().any(|r| r.contains("هم‌قسمت")));
}

/// سریال: قسمت همسایه هرگز مرجع نمی‌شود — گیت هویت پیش از هر پروبی رد می‌کند.
#[test]
fn cross_file_series_rejects_neighboring_episode() {
    let h = Harness::sidecar_mode("xfile-series-neighbor");
    h.set_ffs("success");
    h.set_ffmpeg_mode("dialogue");
    let target = h.video("Show.S01E05.720p.mkv");
    let neighbor = h.video("Show.S01E06.1080p.mkv");
    h.probe_json(&target, JSON_NONE);
    h.probe_json(&neighbor, JSON_ONE_FA);
    h.probe_duration(&target, 2700.0);
    h.probe_duration(&neighbor, 2700.0);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![
            target.to_string_lossy().into_owned(),
            neighbor.to_string_lossy().into_owned(),
        ],
        None,
        KeyChoice::Missing,
        None,
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    // بدون نتیجه = اطلاعاتی، نه Failed/NeedsReview
    assert!(matches!(run.outcome(&target), ItemOutcome::Skipped { .. }));
    assert!(
        !extracted_path(&target).exists(),
        "قسمت همسایه نباید مرجع شود"
    );
    assert!(run.artifacts(&target).sync_input_path.is_none());
    // منبع، خروجی خودش را دارد ولی به هدف نسبت داده نمی‌شود
    assert!(placed_path(&neighbor).is_file());
    assert!(!extracted_path(&neighbor).exists());
}

/// سریال: هویت یکسان ولی طول ناسازگار (برش/نسخهٔ متفاوت) رد می‌شود.
#[test]
fn cross_file_series_rejects_duration_mismatch() {
    let h = Harness::sidecar_mode("xfile-series-duration");
    h.set_ffs("success");
    h.set_ffmpeg_mode("dialogue");
    let target = h.video("Show.S01E05.720p.mkv");
    let source = h.video("Show.S01E05.1080p.mkv");
    h.probe_json(&target, JSON_NONE);
    h.probe_json(&source, JSON_ONE_FA);
    h.probe_duration(&target, 2700.0);
    h.probe_duration(&source, 2000.0); // ۲۶٪ اختلاف — خارج از تلورانس سریال

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![
            target.to_string_lossy().into_owned(),
            source.to_string_lossy().into_owned(),
        ],
        None,
        KeyChoice::Missing,
        None,
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert!(matches!(run.outcome(&target), ItemOutcome::Skipped { .. }));
    assert!(!extracted_path(&target).exists());
}

/// فیلم: عنوان و جزء یکسان با رلیز متفاوت مرجع می‌شود (جامع و بدون سقف).
#[test]
fn cross_file_movie_discovery_uses_same_title_release() {
    let h = Harness::sidecar_mode("xfile-movie-ok");
    h.set_ffs("success");
    h.set_ffmpeg_mode("dialogue");
    let target = h.video("Movie.A.2023.720p.mkv");
    let source = h.video("Movie.A.2023.1080p.mkv");
    h.probe_json(&target, JSON_NONE);
    h.probe_json(&source, JSON_ONE_FA);
    h.probe_duration(&target, 5400.0);
    h.probe_duration(&source, 5410.0);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![
            target.to_string_lossy().into_owned(),
            source.to_string_lossy().into_owned(),
        ],
        None,
        KeyChoice::Missing,
        None,
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert!(matches!(run.outcome(&target), ItemOutcome::Synced { .. }));
    assert!(placed_path(&target).is_file());
    assert!(!extracted_path(&target).exists());
    let decision = run
        .artifacts(&target)
        .auto_decision
        .as_ref()
        .expect("تصمیم خودکار کشف فیلم");
    assert!(decision.reasons.iter().any(|r| r.contains("عنوان فیلم")));
}

/// فیلم: فیلم دیگر در همان پوشه هرگز مرجع نمی‌شود.
#[test]
fn cross_file_movie_rejects_different_title() {
    let h = Harness::sidecar_mode("xfile-movie-other");
    h.set_ffs("success");
    h.set_ffmpeg_mode("dialogue");
    let target = h.video("Movie.A.2023.720p.mkv");
    let other = h.video("Movie.B.2023.1080p.mkv");
    h.probe_json(&target, JSON_NONE);
    h.probe_json(&other, JSON_ONE_FA);
    h.probe_duration(&target, 5400.0);
    h.probe_duration(&other, 5400.0);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![
            target.to_string_lossy().into_owned(),
            other.to_string_lossy().into_owned(),
        ],
        None,
        KeyChoice::Missing,
        None,
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert!(matches!(run.outcome(&target), ItemOutcome::Skipped { .. }));
    assert!(!extracted_path(&target).exists());
}

/// سریال: pass کشف فقط ۳ کاندیدای اول را بررسی می‌کند — نه کل فصل.
#[test]
fn cross_file_series_discovery_is_bounded_to_three_candidates() {
    let h = Harness::sidecar_mode("xfile-series-bound");
    h.set_ffs("success");
    h.set_ffmpeg_mode("dialogue");
    h.set_counting_probe();
    let target = h.video("Show.S01E05.720p.mkv");
    h.probe_json(&target, JSON_NONE);
    h.probe_duration(&target, 2700.0);
    let mut sources = Vec::new();
    for (index, name) in [
        "Show.S01E05.1080p.mkv",
        "Show.S01E05.2160p.mkv",
        "Show.S01E05.480p.mkv",
        "Show.S01E05.HDTV.mkv",
        "Show.S01E05.WEB-DL.mkv",
    ]
    .into_iter()
    .enumerate()
    {
        let source = h.video(name);
        h.sidecar(&source, ".fa.srt", SRT_DIALOGUE);
        // فقط کاندیدای سوم (داخل سقف ۳تایی) زیرنویس داخلی دارد؛ دو کاندیدای
        // بیرون سقف هم زیرنویس دارند و اگر بررسی شوند، انتخاب را عوض می‌کنند.
        h.probe_json(&source, if index == 2 { JSON_ONE_FA } else { JSON_NONE });
        h.probe_duration(&source, 2700.0);
        sources.push(source);
    }
    let mut paths = vec![target.to_string_lossy().into_owned()];
    paths.extend(sources.iter().map(|p| p.to_string_lossy().into_owned()));

    let started = std::time::Instant::now();
    let run = run_pipeline(Arc::clone(&h.state), paths, None, KeyChoice::Missing, None);
    let elapsed = started.elapsed();

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert!(
        matches!(run.outcome(&target), ItemOutcome::Synced { .. }),
        "سریال: {:?}",
        run.outcome(&target)
    );
    let decision = run
        .artifacts(&target)
        .auto_decision
        .as_ref()
        .expect("تصمیم کشف سریال");
    assert!(
        decision.chosen.contains("480p"),
        "منبع باید کاندیدای داخل سقف باشد: {}",
        decision.chosen
    );
    // کشف: ۸ probe؛ اعتبارسنجی سینک هم برای هر ۶ ویدیو یک probe طول دارد.
    assert_eq!(
        h.probe_calls(),
        14,
        "سریال باید فقط ۳ کاندیدا را برای کشف probe کند (زمان: {elapsed:?})"
    );
}

/// فیلم: هیچ سقف سه‌تایی سریال اعمال نمی‌شود — همهٔ هم‌عنوان‌ها بررسی می‌شوند.
#[test]
fn cross_file_movie_discovery_inspects_every_same_title_release() {
    let h = Harness::sidecar_mode("xfile-movie-bound");
    h.set_ffs("success");
    h.set_ffmpeg_mode("dialogue");
    h.set_counting_probe();
    let target = h.video("Movie.A.2023.720p.mkv");
    h.probe_json(&target, JSON_NONE);
    h.probe_duration(&target, 5400.0);
    let mut sources = Vec::new();
    for (index, name) in [
        "Movie.A.2023.1080p.mkv",
        "Movie.A.2023.2160p.mkv",
        "Movie.A.2023.480p.mkv",
        "Movie.A.2023.HDTV.mkv",
        "Movie.A.2023.WEB-DL.mkv",
    ]
    .into_iter()
    .enumerate()
    {
        let source = h.video(name);
        h.sidecar(&source, ".fa.srt", SRT_DIALOGUE);
        // فقط آخرین کاندیدا زیرنویس داخلی دارد — برای پیداکردنش باید همه
        // بررسی شوند؛ سقف سه‌تایی سریال اینجا نباید اعمال شود.
        h.probe_json(&source, if index == 4 { JSON_ONE_FA } else { JSON_NONE });
        h.probe_duration(&source, 5400.0);
        sources.push(source);
    }
    let mut paths = vec![target.to_string_lossy().into_owned()];
    paths.extend(sources.iter().map(|p| p.to_string_lossy().into_owned()));

    let started = std::time::Instant::now();
    let run = run_pipeline(Arc::clone(&h.state), paths, None, KeyChoice::Missing, None);
    let elapsed = started.elapsed();

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert!(
        matches!(run.outcome(&target), ItemOutcome::Synced { .. }),
        "فیلم: {:?}",
        run.outcome(&target)
    );
    let decision = run
        .artifacts(&target)
        .auto_decision
        .as_ref()
        .expect("تصمیم کشف فیلم");
    assert!(
        decision.chosen.contains("WEB-DL"),
        "منبع باید آخرین رلیز هم‌عنوان باشد: {}",
        decision.chosen
    );
    // کشف: ۱۲ probe؛ اعتبارسنجی سینک هم برای هر ۶ ویدیو یک probe طول دارد.
    assert_eq!(
        h.probe_calls(),
        18,
        "فیلم باید همهٔ ۵ رلیز هم‌عنوان را برای کشف probe کند (زمان: {elapsed:?})"
    );
}

/// کش درون-run: یک کاندیدا برای چند هدف هم‌قسمت فقط یک‌بار استخراج می‌شود.
/// Watch Folder: فایل زمینه (کپی هم‌قسمت) بدون پردازش شدن، مرجع کشف می‌شود.
#[test]
fn cross_file_series_discovery_uses_watch_context_without_processing_source() {
    let h = Harness::sidecar_mode("xfile-watch-context");
    h.set_ffs("success");
    h.set_ffmpeg_mode("dialogue");
    let target = h.video("Show.S01E05.720p.mkv");
    let source = h.video("Show.S01E05.1080p.mkv");
    h.probe_json(&target, JSON_NONE);
    h.probe_duration(&target, 2700.0);
    h.sidecar(&source, ".fa.srt", SRT_DIALOGUE);
    h.probe_json(&source, JSON_ONE_FA);
    h.probe_duration(&source, 2700.0);
    let source_before = h.video_bytes(&source);

    let run = run_pipeline_with_context(
        Arc::clone(&h.state),
        vec![target.to_string_lossy().into_owned()],
        vec![source.to_string_lossy().into_owned()],
        None,
        KeyChoice::Missing,
        None,
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert!(matches!(run.outcome(&target), ItemOutcome::Synced { .. }));
    assert_eq!(run.summary.items.len(), 1, "زمینه نباید آیتم بسازد");
    assert_eq!(h.video_bytes(&source), source_before);
    let decision = run
        .artifacts(&target)
        .auto_decision
        .as_ref()
        .expect("تصمیم کشف از زمینه");
    assert!(decision.chosen.contains("Show.S01E05.1080p.mkv"));
}

#[test]
fn cross_file_discovery_extracts_candidate_once_for_multiple_targets() {
    let h = Harness::sidecar_mode("xfile-cache");
    h.set_ffs("success");
    h.set_counting_ffmpeg();
    let target_a = h.video("Show.S01E05.720p.mkv");
    let target_b = h.video("Show.S01E05.480p.mkv");
    let source = h.video("Show.S01E05.1080p.mkv");
    // منبع زیرنویس کناری معتبر دارد → مرحلهٔ استخراج خودش آن را دوباره نمی‌سازد
    h.sidecar(&source, ".fa.srt", SRT_DIALOGUE);
    h.probe_json(&target_a, JSON_NONE);
    h.probe_json(&target_b, JSON_NONE);
    h.probe_json(&source, JSON_ONE_FA);
    h.probe_duration(&target_a, 2700.0);
    h.probe_duration(&target_b, 2700.0);
    h.probe_duration(&source, 2700.0);

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![
            target_a.to_string_lossy().into_owned(),
            target_b.to_string_lossy().into_owned(),
            source.to_string_lossy().into_owned(),
        ],
        None,
        KeyChoice::Missing,
        None,
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert!(matches!(run.outcome(&target_a), ItemOutcome::Synced { .. }));
    assert!(matches!(run.outcome(&target_b), ItemOutcome::Synced { .. }));
    assert!(placed_path(&target_a).is_file());
    assert!(placed_path(&target_b).is_file());
    assert!(!extracted_path(&target_a).exists());
    assert!(!extracted_path(&target_b).exists());
    assert_eq!(
        h.ffmpeg_calls(),
        1,
        "کاندیدای مشترک باید فقط یک‌بار استخراج شود"
    );
}

/// نتیجهٔ کشف «پیدا نشد» باید اطلاعاتی بماند و مسیر منبع آنلاین را نبندد.
#[test]
fn cross_file_discovery_no_result_allows_provider_fallback() {
    let h = Harness::new("xfile-provider-fallback");
    h.set_ffs("success");
    h.set_ffmpeg_mode("dialogue");
    h.set_subsource_tool("fail-only");
    let target = h.video("Show.S01E05.720p.mkv");
    let neighbor = h.video("Show.S01E06.1080p.mkv");
    h.probe_json(&target, JSON_NONE);
    h.probe_json(&neighbor, JSON_ONE_FA);
    h.probe_duration(&target, 2700.0);
    h.probe_duration(&neighbor, 2700.0);

    let fx = ProviderFixture {
        api_key: String::from("test-key"),
        search_body: String::from(OS_SEARCH_JSON),
        download_body: String::from(OS_DOWNLOAD_JSON),
        subtitle_body: String::from(OS_SUB_BODY),
        search_status: 200,
    };
    let run = run_pipeline_with_provider(
        Arc::clone(&h.state),
        vec![
            target.to_string_lossy().into_owned(),
            neighbor.to_string_lossy().into_owned(),
        ],
        KeyChoice::Missing,
        Some(fx),
    );

    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert!(matches!(run.outcome(&target), ItemOutcome::Synced { .. }));
    let artifact = run
        .artifacts(&target)
        .provider_search
        .as_ref()
        .expect("artifact جست‌وجوی منبع");
    assert_eq!(artifact.chosen_provider.as_deref(), Some("opensubtitles"));
    assert_eq!(run.summary.counts.provider_downloaded, 1);
    assert_eq!(run.summary.counts.failed, 0);
    // مسیر سینک از منبع آنلاین آمده — نه از قسمت همسایه
    let sync_input = run
        .artifacts(&target)
        .sync_input_path
        .as_deref()
        .expect("مسیر ورودی سینک");
    assert!(
        !sync_input.contains("S01E06"),
        "قسمت همسایه نباید منبع سینک شود: {sync_input}"
    );
}

// ---------------------------------------------------------------------------
// کشف ZIP محلی + گروه منفی هاردساب (Smart Series Workflow)
// ---------------------------------------------------------------------------

/// ZIP کنار ویدیوها باید پیش از هر مسیر آنلاین/سنگین خودکار کشف شود؛ عضو
/// مطمئن فارسی استفاده می‌شود، عضو نامرتبط کنار ویدیوی دیگر جانمایی نمی‌شود
/// و فایل‌های اصلی دست‌نخورده می‌مانند.
#[test]
fn local_zip_discovery_auto_matches_episode_without_online_step() {
    use std::io::Write;
    let h = Harness::sidecar_mode("local-zip-auto");
    h.set_ffs("success");
    h.set_ffmpeg_mode("success");
    let v1 = h.video("LocalShow.S01E01.mkv");
    let v2 = h.video("LocalShow.S01E02.mkv");
    let unrelated = h.video("LocalShow.S01E03.mkv");
    for video in [&v1, &v2, &unrelated] {
        h.probe_json(video, JSON_NONE);
    }
    let original_v1 = h.video_bytes(&v1);
    let original_v2 = h.video_bytes(&v2);
    let zip_path = h.dir.join("lib").join("LocalShow.pack.zip");
    {
        let file = fs::File::create(&zip_path).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        writer
            .start_file("LocalShow.S01E01.fa.srt", options)
            .unwrap();
        writer.write_all(SRT_FA_A.as_bytes()).unwrap();
        writer
            .start_file("LocalShow.S01E02.fa.srt", options)
            .unwrap();
        writer.write_all(SRT_FA_A.as_bytes()).unwrap();
        // عضو غیرفارسی/نامعتبر نباید استفاده شود.
        writer
            .start_file("LocalShow.S01E03.fa.srt", options)
            .unwrap();
        writer
            .write_all("1\n00:00:01,000 --> 00:00:02,000\nEnglish only\n".as_bytes())
            .unwrap();
        writer.finish().unwrap();
    }

    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![
            v1.to_string_lossy().into_owned(),
            v2.to_string_lossy().into_owned(),
        ],
        None,
        KeyChoice::Missing,
        None,
    );
    assert_eq!(run.summary.status, PipelineStatus::Completed);
    for (video, original) in [(&v1, &original_v1), (&v2, &original_v2)] {
        assert!(matches!(run.outcome(video), ItemOutcome::Synced { .. }));
        let imported = run
            .artifacts(video)
            .imported_subtitle
            .as_ref()
            .expect("imported artifact");
        assert_eq!(
            imported.status,
            crate::pipeline::types::ImportedSubtitleStatus::Matched
        );
        assert!(
            imported.source.contains("LocalShow.pack.zip"),
            "{}",
            imported.source
        );
        assert!(placed_path(video).is_file());
        assert_eq!(&h.video_bytes(video), original);
    }
    assert!(
        !placed_path(&unrelated).exists(),
        "عضو نامرتبط/نامعتبر نباید کنار ویدیوی دیگر جانمایی شود"
    );
    assert!(
        run.artifacts(&v1).provider_search.is_none(),
        "تطبیق محلی باید پیش از جست‌وجوی Provider حل شود"
    );
}

/// ابهام ZIP محلی نباید حدس بزند: هیچ عضوی از کاندیداهای مبهم استفاده/جانمایی
/// نمی‌شود ولی قسمت مطمئن دیگر همان پک ادامه می‌یابد.
#[test]
fn local_zip_discovery_never_guesses_ambiguous_episode() {
    use std::io::Write;
    let h = Harness::sidecar_mode("local-zip-ambiguous");
    h.set_ffs("success");
    h.set_ffmpeg_mode("success");
    h.set_subsource_tool("fail-only");
    let v1 = h.video("LocalShow.S01E01.mkv");
    let v2 = h.video("LocalShow.S01E02.mkv");
    for video in [&v1, &v2] {
        h.probe_json(video, JSON_NONE);
    }
    let zip_path = h.dir.join("lib").join("LocalShow.pack.zip");
    {
        let file = fs::File::create(&zip_path).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        writer
            .start_file("LocalShow.S01E01.fa.srt", options)
            .unwrap();
        writer.write_all(SRT_FA_A.as_bytes()).unwrap();
        writer
            .start_file("LocalShow.S01E02.720p.fa.srt", options)
            .unwrap();
        writer.write_all(SRT_FA_A.as_bytes()).unwrap();
        writer
            .start_file("LocalShow.S01E02.1080p.fa.srt", options)
            .unwrap();
        writer.write_all(SRT_FA_B.as_bytes()).unwrap();
        writer.finish().unwrap();
    }
    let run = run_pipeline(
        Arc::clone(&h.state),
        vec![
            v1.to_string_lossy().into_owned(),
            v2.to_string_lossy().into_owned(),
        ],
        None,
        KeyChoice::Missing,
        None,
    );
    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert!(matches!(run.outcome(&v1), ItemOutcome::Synced { .. }));
    assert!(
        run.artifacts(&v1).imported_subtitle.is_some(),
        "قسمت ۱ مطمئن باید استفاده شود"
    );
    assert!(
        run.artifacts(&v2).imported_subtitle.is_none(),
        "قسمت مبهم نباید زیرنویس خودکار بگیرد"
    );
    assert!(!placed_path(&v2).exists());
    assert!(
        run.summary
            .warnings
            .iter()
            .any(|warning| warning.contains("مبهم")),
        "ابهام باید صادقانه در هشدارها گزارش شود: {:?}",
        run.summary.warnings
    );
}

/// چند نمونهٔ قطعی منفی در یک گروه هرگز باعث رد OCR قسمت‌های بعدی همان گروه
/// نمی‌شوند (هیچ میان‌بر منفی وجود ندارد)؛ فصل/گروه دیگر هم مستقل است. هر
/// شش قسمت باید مسیر OCR مستقل را طی کنند و نتیجهٔ گروهی منفی منتشر نشود.
#[test]
fn hardsub_negative_samples_never_skip_ocr_for_same_group() {
    let h = Harness::new("hardsub-negative-cross");
    h.set_ffs("success");
    h.set_ffmpeg_mode("success");
    h.set_hardsub_detection("none");
    let names = [
        "Show.S01E01.1080p.WEB-DL.x264-GroupA.mkv",
        "Show.S01E02.1080p.WEB-DL.x264-GroupA.mkv",
        "Show.S01E03.1080p.WEB-DL.x264-GroupA.mkv",
        "Show.S01E04.1080p.WEB-DL.x264-GroupA.mkv",
        "Show.S02E01.1080p.WEB-DL.x264-GroupA.mkv",
        "Show.S01E05.1080p.WEB-DL.x264-GroupB.mkv",
    ];
    let mut videos = Vec::new();
    for name in names {
        let video = h.video(name);
        h.probe_json(&video, JSON_NONE);
        h.probe_duration(&video, 40.0);
        videos.push(video);
    }
    let run = run_pipeline(
        Arc::clone(&h.state),
        videos
            .iter()
            .map(|v| v.to_string_lossy().into_owned())
            .collect(),
        None,
        KeyChoice::Missing,
        None,
    );
    assert_eq!(run.summary.status, PipelineStatus::Completed);
    assert_eq!(run.summary.counts.hardsubbed, 0);
    for video in &videos {
        assert!(!matches!(run.outcome(video), ItemOutcome::Hardsubbed));
        assert!(run.artifacts(video).hardsub_provenance.is_none());
    }
    let full_calls = h.ocr_calls();
    assert!(full_calls > 0, "همهٔ قسمت‌ها باید واقعاً OCR شوند");

    let baseline = Harness::new("hardsub-negative-single-baseline");
    baseline.set_ffs("success");
    baseline.set_ffmpeg_mode("success");
    baseline.set_hardsub_detection("none");
    let single = baseline.video("Show.S01E01.mkv");
    baseline.probe_json(&single, JSON_NONE);
    baseline.probe_duration(&single, 40.0);
    let baseline_run = run_pipeline(
        Arc::clone(&baseline.state),
        vec![single.to_string_lossy().into_owned()],
        None,
        KeyChoice::Missing,
        None,
    );
    assert_eq!(baseline_run.summary.status, PipelineStatus::Completed);
    let per_video = baseline.ocr_calls();
    assert!(per_video > 0, "ویدیوی مبنا باید OCR شود");
    assert_eq!(
        full_calls,
        per_video * 6,
        "بدون سه تأیید مثبت، همهٔ شش قسمت مسیر عادی OCR را طی می‌کنند"
    );
}

/// هر ابهام/خطای OCR در نمونه‌های گروه، انتشار مثبت گروهی را غیرفعال می‌کند؛
/// همهٔ قسمت‌ها مستقل امتحان می‌شوند (محافظه‌کارانه).
#[test]
fn hardsub_uncertain_group_keeps_individual_ocr_for_all_episodes() {
    let h = Harness::new("hardsub-uncertain-group");
    h.set_ffs("success");
    h.set_ffmpeg_mode("success");
    h.set_hardsub_detection("fail");
    let names = [
        "Show.S01E01.mkv",
        "Show.S01E02.mkv",
        "Show.S01E03.mkv",
        "Show.S01E04.mkv",
    ];
    let mut videos = Vec::new();
    for name in names {
        let video = h.video(name);
        h.probe_json(&video, JSON_NONE);
        h.probe_duration(&video, 40.0);
        videos.push(video);
    }
    let run = run_pipeline(
        Arc::clone(&h.state),
        videos
            .iter()
            .map(|v| v.to_string_lossy().into_owned())
            .collect(),
        None,
        KeyChoice::Missing,
        None,
    );
    assert_eq!(run.summary.status, PipelineStatus::Completed);
    let four_calls = h.ocr_calls();
    assert!(four_calls > 0);

    let baseline = Harness::new("hardsub-uncertain-single-baseline");
    baseline.set_ffs("success");
    baseline.set_ffmpeg_mode("success");
    baseline.set_hardsub_detection("fail");
    let single = baseline.video("Show.S01E01.mkv");
    baseline.probe_json(&single, JSON_NONE);
    baseline.probe_duration(&single, 40.0);
    let baseline_run = run_pipeline(
        Arc::clone(&baseline.state),
        vec![single.to_string_lossy().into_owned()],
        None,
        KeyChoice::Missing,
        None,
    );
    assert_eq!(baseline_run.summary.status, PipelineStatus::Completed);
    assert!(
        four_calls > baseline.ocr_calls(),
        "با شواهد نامطمئن، قسمت چهارم هم باید OCR مستقل داشته باشد ({four_calls} <= {})",
        baseline.ocr_calls()
    );
}

/// Force Hardsub همهٔ میان‌برها را دور می‌زند و برای همهٔ چهار قسمت OCR
/// واقعی اجرا می‌کند (بدون تصمیم گروهی یا میان‌بر نام فایل).
#[test]
fn force_hardsub_runs_independent_ocr_for_every_group_episode() {
    let forced = Harness::new("force-negative-forced");
    forced.set_ffs("success");
    forced.set_ffmpeg_mode("success");
    forced.set_hardsub_detection("none");
    forced.state.settings.lock().unwrap().hardsub.force_hardsub = true;
    let names = [
        "Show.S01E01.mkv",
        "Show.S01E02.mkv",
        "Show.S01E03.mkv",
        "Show.S01E04.mkv",
    ];
    let mut forced_videos = Vec::new();
    for name in names {
        let video = forced.video(name);
        forced.probe_json(&video, JSON_NONE);
        forced.probe_duration(&video, 40.0);
        forced_videos.push(video);
    }
    let forced_run = run_pipeline(
        Arc::clone(&forced.state),
        forced_videos
            .iter()
            .map(|v| v.to_string_lossy().into_owned())
            .collect(),
        None,
        KeyChoice::Missing,
        None,
    );
    assert_eq!(forced_run.summary.status, PipelineStatus::Completed);
    assert_eq!(forced_run.summary.counts.hardsubbed, 0);

    let baseline = Harness::new("force-negative-single-baseline");
    baseline.set_ffs("success");
    baseline.set_ffmpeg_mode("success");
    baseline.set_hardsub_detection("none");
    let single = baseline.video("Show.S01E01.mkv");
    baseline.probe_json(&single, JSON_NONE);
    baseline.probe_duration(&single, 40.0);
    let baseline_run = run_pipeline(
        Arc::clone(&baseline.state),
        vec![single.to_string_lossy().into_owned()],
        None,
        KeyChoice::Missing,
        None,
    );
    assert_eq!(baseline_run.summary.status, PipelineStatus::Completed);
    let per_video = baseline.ocr_calls();
    assert!(per_video > 0);
    assert_eq!(
        forced.ocr_calls(),
        per_video * 4,
        "Force Hardsub باید هر چهار قسمت را مستقل OCR کند"
    );
}
