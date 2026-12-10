//! تشخیص آفلاین زیرنویس فارسیِ حک‌شده در تصویر (HardSub).
//!
//! موتور: Tesseract 5.5.3 (static Windows build) + مدل رسمی `fas` و `eng`.
//! هیچ فریمی از دستگاه خارج نمی‌شود و هیچ API/کلیدی لازم نیست.
//!
//! تصمیم‌گیری عمداً محافظه‌کارانه است: چند خوشهٔ زمانی، دو فریم در هر خوشه،
//! دو ناحیهٔ احتمالی زیرنویس، آستانهٔ اطمینان و شرط «حداقل دو متن متفاوت».
//! اگر شاهد کافی نباشد، نتیجه منفی است و pipeline عادی ادامه می‌یابد.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

/// تعداد خوشه‌های زمانی نمونه‌گیری در طول ویدیو.
pub const SAMPLE_CLUSTERS: usize = 8;
/// دو فریم با فاصلهٔ کوتاه در هر خوشه؛ برای اثبات پایداری موقت.
pub const FRAMES_PER_CLUSTER: usize = 2;
/// فاصلهٔ فریم دوم هر خوشه (ثانیه).
pub const CLUSTER_FRAME_GAP: f64 = 0.5;
/// حداقل خوشهٔ تأییدشده برای نتیجهٔ مثبت.
pub const MIN_CONFIRMED_CLUSTERS: usize = 1;
/// حداقل تعداد فریم دارای متن فارسی.
pub const MIN_FRAMES_WITH_PERSIAN: usize = 3;
/// حداقل خوشه‌های دارای متن فارسی (تداوم موقت) — حتی بدون جفت هندسی کامل.
pub const MIN_CLUSTERS_WITH_TEXT: usize = 2;
/// حداقل تعداد گروه متنی متفاوت (ضد تابلو/نوشتهٔ ثابت صحنه).
pub const MIN_DISTINCT_TEXTS: usize = 2;
pub const MIN_PERSIAN_LETTERS: usize = 4;
pub const MIN_PERSIAN_WORDS: usize = 2;
pub const MIN_PERSIAN_RATIO: f64 = 0.65;
pub const MIN_LINE_CONFIDENCE: f64 = 55.0;
/// کف پذیرش خطوط کم‌اطمینان اما متنیِ قوی (فونت‌های چسبیده/نستعلیق).
pub const MIN_LINE_CONFIDENCE_WEAK: f64 = 20.0;
pub const MIN_WEAK_PERSIAN_LETTERS: usize = 8;
pub const MIN_WEAK_TEXT_CHARS: usize = 12;
pub const MIN_BEST_CONFIDENCE: f64 = 25.0;
pub const MIN_TEXT_SIMILARITY: f64 = 0.55;

const OCR_TIMEOUT: Duration = Duration::from_secs(20);
const EXTRACT_TIMEOUT: Duration = Duration::from_secs(45);

const FAS_SHA256: &str = "db1c0a91208aff00d3cf1ed2c1d23f76419afd5f024688b4f71adc3f2ce4a505";
const ENG_SHA256: &str = "7d4322bd2a7749724879683fc3912cb542f19906c83bcc1a52132556427170b2";

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// ناحیهٔ برش نسبت به ارتفاع فریم. متن‌های زیرنویس معمولاً در یک‌سوم پایین
/// هستند؛ ناحیهٔ میانی برای نسخه‌هایی است که زیرنویس را بالاتر گذاشته‌اند.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Band {
    Bottom,
    Middle,
    Top,
}

impl Band {
    fn label(self) -> &'static str {
        match self {
            Band::Bottom => "bottom",
            Band::Middle => "middle",
            Band::Top => "top",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct OcrCandidate {
    pub text: String,
    pub confidence: f64,
    pub top: u32,
    pub height: u32,
    pub width: u32,
    pub band: Band,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SampleEvidence {
    pub cluster: usize,
    pub frame: usize,
    pub text: Option<String>,
    pub confidence: f64,
    pub top: u32,
    pub height: u32,
    pub width: u32,
    pub band: Option<Band>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HardSubEvidence {
    pub confirmed: bool,
    pub frames_sampled: usize,
    pub frames_with_persian: usize,
    pub confirmed_clusters: usize,
    pub clusters_with_text: usize,
    pub distinct_texts: usize,
    pub best_confidence: f64,
    pub reason: String,
    pub samples: Vec<SampleEvidence>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DetectError {
    Cancelled,
    Unavailable(String),
    Failed(String),
}

/// موتور OCR مستقل از pipeline؛ قابل تست با تصویرهای ثابت.
#[derive(Debug, Clone)]
pub struct OcrEngine {
    tesseract: PathBuf,
    tessdata: PathBuf,
}

impl OcrEngine {
    pub fn new(tesseract: PathBuf) -> Result<Self, DetectError> {
        if !tesseract.is_file() {
            return Err(DetectError::Unavailable(format!(
                "Tesseract پیدا نشد: {}",
                tesseract.display()
            )));
        }
        let tessdata = tesseract
            .parent()
            .ok_or_else(|| DetectError::Unavailable("مسیر Tesseract نامعتبر است".into()))?
            .join("tessdata");
        let fas = tessdata.join("fas.traineddata");
        let eng = tessdata.join("eng.traineddata");
        if !fas.is_file() || !eng.is_file() {
            return Err(DetectError::Unavailable(
                "مدل‌های fas/eng در tessdata پیدا نشدند".into(),
            ));
        }
        verify_model(&fas, FAS_SHA256)?;
        verify_model(&eng, ENG_SHA256)?;
        Ok(Self {
            tesseract,
            tessdata,
        })
    }

    /// OCR یک تصویر و برگرداندن بهترین خط فارسی قابل‌اتکا.
    pub fn read_image(
        &self,
        image: &Path,
        output_base: &Path,
        cancel: &AtomicBool,
    ) -> Result<Option<OcrCandidate>, DetectError> {
        self.read_image_variant(image, output_base, cancel, 6, false)
    }

    /// تلاش دومِ سبک برای تصاویر سخت: PSM 7 (یک خط) + thresholding جایگزین.
    /// فقط وقتی اجرا می‌شود که تلاش اصلی کاندیدایی نداشته باشد.
    fn read_image_fallback(
        &self,
        image: &Path,
        output_base: &Path,
        cancel: &AtomicBool,
    ) -> Result<Option<OcrCandidate>, DetectError> {
        self.read_image_variant(image, output_base, cancel, 7, true)
    }

    fn read_image_variant(
        &self,
        image: &Path,
        output_base: &Path,
        cancel: &AtomicBool,
        psm: u8,
        alternate_threshold: bool,
    ) -> Result<Option<OcrCandidate>, DetectError> {
        let mut cmd = Command::new(&self.tesseract);
        cmd.arg(image)
            .arg(output_base)
            .arg("--tessdata-dir")
            .arg(&self.tessdata)
            .args([
                "-l",
                "fas+eng",
                "--oem",
                "1",
                "--psm",
                &psm.to_string(),
                "-c",
                "tessedit_create_tsv=1",
                "-c",
                "preserve_interword_spaces=1",
            ]);
        if alternate_threshold {
            cmd.args(["-c", "thresholding_method=1"]);
        }
        run_process(&mut cmd, OCR_TIMEOUT, cancel)?;

        let tsv_path = output_base.with_extension("tsv");
        let tsv = std::fs::read_to_string(&tsv_path)
            .map_err(|e| DetectError::Failed(format!("خواندن TSV OCR ناموفق بود: {e}")))?;
        Ok(best_candidate(&tsv))
    }
}

/// مسیرهای لازم برای detector؛ از resolve_tool پر می‌شود.
#[derive(Debug, Clone)]
pub struct Detector {
    ffmpeg: PathBuf,
    ffprobe: PathBuf,
    ocr: OcrEngine,
}

impl Detector {
    pub fn new(ffmpeg: PathBuf, ffprobe: PathBuf, tesseract: PathBuf) -> Result<Self, DetectError> {
        if !ffmpeg.is_file() {
            return Err(DetectError::Unavailable(format!(
                "FFmpeg پیدا نشد: {}",
                ffmpeg.display()
            )));
        }
        if !ffprobe.is_file() {
            return Err(DetectError::Unavailable(format!(
                "FFprobe پیدا نشد: {}",
                ffprobe.display()
            )));
        }
        Ok(Self {
            ffmpeg,
            ffprobe,
            ocr: OcrEngine::new(tesseract)?,
        })
    }

    /// تأیید سبک برای تصمیم سطح گروه: فقط دو لحظهٔ دور از هم، دو ناحیه، و
    /// شرط «دو متن متفاوت». اگر شاهد کافی نبود `Ok(false)` برمی‌گردد تا
    /// مسیر کامل OCR (و رد/تأیید مستقل) ادامه یابد. این متد هرگز به‌تنهایی
    /// هاردساب را قطعی نمی‌کند؛ فقط اجازهٔ استفاده از تصمیم گروه را می‌دهد.
    pub fn quick_group_confirm(
        &self,
        video: &Path,
        cancel: &AtomicBool,
    ) -> Result<bool, DetectError> {
        if cancel.load(Ordering::SeqCst) {
            return Err(DetectError::Cancelled);
        }
        let duration = crate::media::ffprobe::probe_duration(&self.ffprobe, video, cancel)
            .map_err(|e| DetectError::Failed(format!("خواندن مدت ویدیو ناموفق بود: {e:?}")))?
            .ok_or_else(|| DetectError::Unavailable("مدت ویدیو برای نمونه‌گیری مشخص نشد".into()))?;
        if duration < 4.0 {
            return Ok(false);
        }
        let workspace = TempWorkspace::new()?;
        let mut texts = Vec::new();
        // چهار لحظهٔ پراکنده؛ دو متن متفاوت برای عبور از گیت تابلو/نوشتهٔ ثابت.
        for (index, fraction) in [0.2_f64, 0.4, 0.6, 0.8].into_iter().enumerate() {
            if cancel.load(Ordering::SeqCst) {
                return Err(DetectError::Cancelled);
            }
            let time = (duration * fraction).clamp(0.8, duration - 1.0);
            let stem = format!("quick{index}");
            let bottom = workspace.path.join(format!("{stem}-bottom.png"));
            let middle = workspace.path.join(format!("{stem}-middle.png"));
            match self.extract_bands(video, time, &bottom, &middle, cancel) {
                Ok(()) => {}
                Err(DetectError::Cancelled) => return Err(DetectError::Cancelled),
                Err(_) => continue,
            }
            let mut best: Option<OcrCandidate> = None;
            for (band, image) in [(Band::Bottom, &bottom), (Band::Middle, &middle)] {
                let output_base = workspace.path.join(format!("{stem}-{}", band.label()));
                match self.ocr.read_image(image, &output_base, cancel) {
                    Ok(Some(mut candidate)) => {
                        candidate.band = band;
                        if best
                            .as_ref()
                            .map(|current| candidate_score(&candidate) > candidate_score(current))
                            .unwrap_or(true)
                        {
                            best = Some(candidate);
                        }
                    }
                    Ok(None) => {}
                    Err(DetectError::Cancelled) => return Err(DetectError::Cancelled),
                    Err(_) => {}
                }
            }
            if best.is_none() {
                for (band, image) in [(Band::Bottom, &bottom), (Band::Middle, &middle)] {
                    let output_base = workspace.path.join(format!("{stem}-{}-alt", band.label()));
                    match self.ocr.read_image_fallback(image, &output_base, cancel) {
                        Ok(Some(mut candidate)) => {
                            candidate.band = band;
                            best = Some(candidate);
                            break;
                        }
                        Ok(None) => {}
                        Err(DetectError::Cancelled) => return Err(DetectError::Cancelled),
                        Err(_) => {}
                    }
                }
            }
            if let Some(candidate) = best {
                texts.push(normalize_text(&candidate.text));
            }
        }
        if texts.len() < 2 {
            return Ok(false);
        }
        Ok(count_text_groups(&texts) >= MIN_DISTINCT_TEXTS)
    }

    /// نمونه‌گیری و OCR یک فریم (دو ناحیهٔ اصلی + fallbackهای سبک).
    fn ocr_frame(
        &self,
        video: &Path,
        time: f64,
        stem: &str,
        workspace: &TempWorkspace,
        cancel: &AtomicBool,
        allow_fallback: bool,
    ) -> Result<(Option<OcrCandidate>, Option<String>), DetectError> {
        let bottom = workspace.path.join(format!("{stem}-bottom.png"));
        let middle = workspace.path.join(format!("{stem}-middle.png"));
        match self.extract_bands(video, time, &bottom, &middle, cancel) {
            Ok(()) => {}
            Err(DetectError::Cancelled) => return Err(DetectError::Cancelled),
            Err(err) => return Ok((None, Some(format!("{err:?}")))),
        }

        let mut best: Option<OcrCandidate> = None;
        let mut last_error = None;
        for (band, image) in [(Band::Bottom, &bottom), (Band::Middle, &middle)] {
            let output_base = workspace.path.join(format!("{stem}-{}", band.label()));
            match self.ocr.read_image(image, &output_base, cancel) {
                Ok(Some(mut candidate)) => {
                    candidate.band = band;
                    if best
                        .as_ref()
                        .map(|current| candidate_score(&candidate) > candidate_score(current))
                        .unwrap_or(true)
                    {
                        best = Some(candidate);
                    }
                }
                Ok(None) => {}
                Err(DetectError::Cancelled) => return Err(DetectError::Cancelled),
                Err(err) => last_error = Some(format!("{err:?}")),
            }
        }

        // تلاش دوم فقط برای تصاویر سخت (PSM 7 + threshold جایگزین).
        if allow_fallback && best.is_none() {
            for (band, image) in [(Band::Bottom, &bottom), (Band::Middle, &middle)] {
                let output_base = workspace.path.join(format!("{stem}-{}-alt", band.label()));
                match self.ocr.read_image_fallback(image, &output_base, cancel) {
                    Ok(Some(mut candidate)) => {
                        candidate.band = band;
                        if best
                            .as_ref()
                            .map(|current| candidate_score(&candidate) > candidate_score(current))
                            .unwrap_or(true)
                        {
                            best = Some(candidate);
                        }
                    }
                    Ok(None) => {}
                    Err(DetectError::Cancelled) => return Err(DetectError::Cancelled),
                    Err(err) => last_error = Some(format!("{err:?}")),
                }
            }
        }

        // ناحیهٔ بالای فریم — فقط اگر دو ناحیهٔ اصلی نتیجه‌ای نداشتند.
        if allow_fallback && best.is_none() {
            let top = workspace.path.join(format!("{stem}-top.png"));
            match self.extract_top_band(video, time, &top, cancel) {
                Ok(()) => {
                    let output_base = workspace.path.join(format!("{stem}-top"));
                    match self.ocr.read_image(&top, &output_base, cancel) {
                        Ok(Some(mut candidate)) => {
                            candidate.band = Band::Top;
                            best = Some(candidate);
                        }
                        Ok(None) => {}
                        Err(DetectError::Cancelled) => return Err(DetectError::Cancelled),
                        Err(err) => last_error = Some(format!("{err:?}")),
                    }
                }
                Err(DetectError::Cancelled) => return Err(DetectError::Cancelled),
                Err(_) => {}
            }
        }
        Ok((best, last_error))
    }

    pub fn detect(
        &self,
        video: &Path,
        cancel: &AtomicBool,
    ) -> Result<HardSubEvidence, DetectError> {
        if cancel.load(Ordering::SeqCst) {
            return Err(DetectError::Cancelled);
        }
        let duration = crate::media::ffprobe::probe_duration(&self.ffprobe, video, cancel)
            .map_err(|e| DetectError::Failed(format!("خواندن مدت ویدیو ناموفق بود: {e:?}")))?
            .ok_or_else(|| DetectError::Unavailable("مدت ویدیو برای نمونه‌گیری مشخص نشد".into()))?;
        if duration < 4.0 {
            return Err(DetectError::Unavailable(
                "ویدیو برای نمونه‌گیری زمانی کوتاه‌تر از حد لازم است".into(),
            ));
        }

        let workspace = TempWorkspace::new()?;
        let mut samples = Vec::new();
        let mut cluster_best: Vec<Option<(OcrCandidate, OcrCandidate)>> =
            Vec::with_capacity(SAMPLE_CLUSTERS);

        for cluster in 0..SAMPLE_CLUSTERS {
            // پوشش یکنواخت‌تر از ابتدا تا انتهای ویدیو (۸ خوشه).
            let fraction = 0.06 + cluster as f64 * 0.12;
            let base = (duration * fraction).clamp(0.8, duration - 1.0);
            let mut frame_candidates: Vec<Option<OcrCandidate>> = Vec::new();
            let mut times: Vec<f64> = (0..FRAMES_PER_CLUSTER)
                .map(|frame| (base + frame as f64 * CLUSTER_FRAME_GAP).min(duration - 0.1))
                .collect();
            // اگر دو فریم اول جفت پایدار نساختند، یک فریم سوم در فاصلهٔ
            // کوتاه‌تر امتحان می‌شود تا زیرنویسِ کوتاه/متغیر از دست نرود.
            times.push((base + 1.0).min(duration - 0.1));
            let mut pair = None;
            for (frame, time) in times.iter().enumerate() {
                if cancel.load(Ordering::SeqCst) {
                    return Err(DetectError::Cancelled);
                }
                let stem = format!("c{cluster}-f{frame}");
                // بودجهٔ fallback محدود: فقط فریم اولِ خوشه‌های زوج؛ ویدیوهای
                // تمیز بدون پنج OCR اضافی در هر فریم معطل نمی‌شوند.
                let allow_fallback = frame == 0 && cluster % 2 == 0;
                let (best, last_error) =
                    self.ocr_frame(video, *time, &stem, &workspace, cancel, allow_fallback)?;
                samples.push(SampleEvidence {
                    cluster,
                    frame,
                    text: best.as_ref().map(|c| c.text.clone()),
                    confidence: best.as_ref().map(|c| c.confidence).unwrap_or(0.0),
                    top: best.as_ref().map(|c| c.top).unwrap_or(0),
                    height: best.as_ref().map(|c| c.height).unwrap_or(0),
                    width: best.as_ref().map(|c| c.width).unwrap_or(0),
                    band: best.as_ref().map(|c| c.band),
                    error: if best.is_none() { last_error } else { None },
                });
                frame_candidates.push(best);
                if frame + 1 >= FRAMES_PER_CLUSTER {
                    pair = best_pair(&frame_candidates);
                    if pair.is_some() {
                        break;
                    }
                }
            }
            cluster_best.push(pair);
        }

        Ok(evaluate(&samples, &cluster_best))
    }

    /// استخراج هم‌زمان دو ناحیهٔ زیرنویس از یک فریم با یک فرایند FFmpeg.
    fn extract_bands(
        &self,
        video: &Path,
        time: f64,
        bottom: &Path,
        middle: &Path,
        cancel: &AtomicBool,
    ) -> Result<(), DetectError> {
        // پوشش ۳۸٪ تا ۱۰۰٪ ارتفاع؛ هم زیرنویس‌های پایین و هم میانی/بالاتر.
        let filter = "[0:v]scale=1280:-2,split=2[b][m];\
                      [b]crop=iw:ih*0.32:0:ih*0.68[bo];\
                      [m]crop=iw:ih*0.34:0:ih*0.38[mo]";
        let mut cmd = Command::new(&self.ffmpeg);
        cmd.args(["-nostdin", "-hide_banner", "-loglevel", "error"])
            .args(["-ss", &format!("{time:.3}")])
            .arg("-i")
            .arg(video)
            .args(["-filter_complex", filter])
            .args(["-map", "[bo]", "-frames:v", "1", "-y"])
            .arg(bottom)
            .args(["-map", "[mo]", "-frames:v", "1", "-y"])
            .arg(middle);
        run_process(&mut cmd, EXTRACT_TIMEOUT, cancel)?;
        if !bottom.is_file() || !middle.is_file() {
            return Err(DetectError::Failed(
                "FFmpeg فریم‌های ناحیهٔ زیرنویس را نساخت".into(),
            ));
        }
        Ok(())
    }

    /// ناحیهٔ بالای فریم برای زیرنویس‌های غیرمعمول — فقط به‌عنوان fallback.
    fn extract_top_band(
        &self,
        video: &Path,
        time: f64,
        top: &Path,
        cancel: &AtomicBool,
    ) -> Result<(), DetectError> {
        let filter = "[0:v]scale=1280:-2,crop=iw:ih*0.22:0:ih*0.06";
        let mut cmd = Command::new(&self.ffmpeg);
        cmd.args(["-nostdin", "-hide_banner", "-loglevel", "error"])
            .args(["-ss", &format!("{time:.3}")])
            .arg("-i")
            .arg(video)
            .args(["-vf", filter, "-frames:v", "1", "-y"])
            .arg(top);
        run_process(&mut cmd, EXTRACT_TIMEOUT, cancel)?;
        if !top.is_file() {
            return Err(DetectError::Failed(
                "FFmpeg فریم ناحیهٔ بالای تصویر را نساخت".into(),
            ));
        }
        Ok(())
    }
}

fn verify_model(path: &Path, expected: &str) -> Result<(), DetectError> {
    let bytes = std::fs::read(path)
        .map_err(|e| DetectError::Unavailable(format!("خواندن مدل OCR ناموفق بود: {e}")))?;
    let actual = format!("{:x}", Sha256::digest(&bytes));
    if actual != expected {
        return Err(DetectError::Unavailable(format!(
            "مدل OCR با checksum مورد انتظار مطابقت ندارد: {}",
            path.display()
        )));
    }
    Ok(())
}

fn candidate_score(candidate: &OcrCandidate) -> f64 {
    candidate.confidence
        + candidate
            .text
            .chars()
            .filter(|c| is_persian_letter(*c))
            .count() as f64
            * 0.4
        + candidate.width as f64 / 200.0
        + if candidate.band == Band::Bottom {
            3.0
        } else {
            0.0
        }
}

fn geometry_similar(a: &OcrCandidate, b: &OcrCandidate) -> bool {
    let top_diff = (a.top as i64 - b.top as i64).abs();
    let height_ratio = a.height as f64 / b.height.max(1) as f64;
    top_diff <= 34 && (0.5..=2.0).contains(&height_ratio)
}

/// بهترین جفت پایدار در یک خوشه — هر دو کاندیدا هم‌ناحیه و با هندسهٔ نزدیک.
fn best_pair(candidates: &[Option<OcrCandidate>]) -> Option<(OcrCandidate, OcrCandidate)> {
    let mut best: Option<(OcrCandidate, OcrCandidate)> = None;
    let mut best_score = f64::MIN;
    for i in 0..candidates.len() {
        for j in (i + 1)..candidates.len() {
            let (Some(a), Some(b)) = (&candidates[i], &candidates[j]) else {
                continue;
            };
            if a.band != b.band || !geometry_similar(a, b) {
                continue;
            }
            let score = candidate_score(a) + candidate_score(b);
            if score > best_score {
                best_score = score;
                best = Some((a.clone(), b.clone()));
            }
        }
    }
    best
}

/// ارزیابی شواهد؛ جدا از فرایندها تا قابل تست باشد.
fn evaluate(
    samples: &[SampleEvidence],
    cluster_best: &[Option<(OcrCandidate, OcrCandidate)>],
) -> HardSubEvidence {
    let frames_sampled = samples.len();
    let frames_with_persian = samples.iter().filter(|s| s.text.is_some()).count();
    let confirmed_clusters = cluster_best.iter().filter(|p| p.is_some()).count();
    let clusters_with_text = samples
        .iter()
        .filter(|s| s.text.is_some())
        .map(|s| s.cluster)
        .collect::<BTreeSet<_>>()
        .len();
    let best_confidence = samples.iter().map(|s| s.confidence).fold(0.0_f64, f64::max);

    // تنوع متن فقط از شواهد پایدار سنجیده می‌شود:
    // - هر دو متن یک جفت هندسیِ تأییدشده (تنوع OCR همان زیرنویس هم شاهد است)
    // - هر متنی که در دست‌کم دو فریم دیده شده (تکرار واقعی، نه نویز یک‌فریمی)
    // نویز یک‌فریمیِ ناحیهٔ بالا یا تابلوهای ثابت نمی‌توانند متن دوم بسازند.
    let sample_texts: Vec<String> = samples
        .iter()
        .filter_map(|sample| sample.text.as_deref())
        .map(normalize_text)
        .filter(|text| !text.is_empty())
        .collect();
    let mut selected_texts: Vec<String> = Vec::new();
    for pair in cluster_best.iter().flatten() {
        selected_texts.push(normalize_text(&pair.0.text));
        selected_texts.push(normalize_text(&pair.1.text));
    }
    for (index, text) in sample_texts.iter().enumerate() {
        if sample_texts.iter().enumerate().any(|(other, candidate)| {
            other != index && text_similarity(text, candidate) >= MIN_TEXT_SIMILARITY
        }) {
            selected_texts.push(text.clone());
        }
    }
    let distinct_texts = count_text_groups(&selected_texts);

    let confirmed = confirmed_clusters >= MIN_CONFIRMED_CLUSTERS
        && clusters_with_text >= MIN_CLUSTERS_WITH_TEXT
        && frames_with_persian >= MIN_FRAMES_WITH_PERSIAN
        && distinct_texts >= MIN_DISTINCT_TEXTS
        && best_confidence >= MIN_BEST_CONFIDENCE;

    let reason = if confirmed {
        format!(
            "متن فارسی پایدار در {clusters_with_text} خوشه از {SAMPLE_CLUSTERS} و {distinct_texts} متن متفاوت دیده شد"
        )
    } else if clusters_with_text < MIN_CLUSTERS_WITH_TEXT
        || confirmed_clusters < MIN_CONFIRMED_CLUSTERS
    {
        format!(
            "شاهد پایدار کافی نبود ({clusters_with_text} خوشهٔ دارای متن، {confirmed_clusters} جفت هندسی)"
        )
    } else if distinct_texts < MIN_DISTINCT_TEXTS {
        "متن فارسی در چند خوشه تکرار شد اما یکسان بود؛ احتمالاً نوشتهٔ ثابت صحنه است".into()
    } else if frames_with_persian < MIN_FRAMES_WITH_PERSIAN {
        "تعداد فریم‌های دارای متن فارسی کمتر از حد لازم بود".into()
    } else if best_confidence < MIN_BEST_CONFIDENCE {
        "اطمینان OCR کمتر از آستانهٔ محافظه‌کارانه بود".into()
    } else {
        "شاهد کافی برای هاردساب پیدا نشد".into()
    };

    HardSubEvidence {
        confirmed,
        frames_sampled,
        frames_with_persian,
        confirmed_clusters,
        clusters_with_text,
        distinct_texts,
        best_confidence,
        reason,
        samples: samples.to_vec(),
    }
}

fn count_text_groups(texts: &[String]) -> usize {
    let mut groups: Vec<String> = Vec::new();
    for text in texts {
        if text.is_empty() {
            continue;
        }
        if !groups
            .iter()
            .any(|known| text_similarity(known, text) >= MIN_TEXT_SIMILARITY)
        {
            groups.push(text.clone());
        }
    }
    groups.len()
}

fn best_candidate(tsv: &str) -> Option<OcrCandidate> {
    let lines = parse_tsv(tsv);
    let mut best: Option<OcrCandidate> = None;
    for line in &lines {
        let text = clean_text(&line.text);
        if !line_looks_like_subtitle(&text, line) {
            continue;
        }
        let candidate = OcrCandidate {
            text,
            confidence: line.confidence_score(),
            top: line.top,
            height: line.height,
            width: line.width,
            band: Band::Bottom, // band بعداً توسط فراخوان بازنویسی می‌شود
        };
        if best
            .as_ref()
            .map(|current| candidate_score(&candidate) > candidate_score(current))
            .unwrap_or(true)
        {
            best = Some(candidate);
        }
    }
    best
}

#[derive(Debug, Clone, Default)]
struct LineBox {
    top: u32,
    height: u32,
    width: u32,
    conf_sum: f64,
    conf_count: u32,
    max_confidence: f64,
    text: String,
}

impl LineBox {
    fn average_confidence(&self) -> f64 {
        if self.conf_count == 0 {
            0.0
        } else {
            self.conf_sum / self.conf_count as f64
        }
    }

    /// Tesseract روی خطوط فارسیِ چسبیده/نستعلیق گاهی به چند واژه conf=0
    /// می‌دهد؛ برای همین واژهٔ مطمئن‌ترین هم در امتیاز خط دیده می‌شود، اما
    /// با وزن کمتر از میانگین تا نویز تک‌واژه‌ای غالب نشود.
    fn confidence_score(&self) -> f64 {
        self.average_confidence().max(self.max_confidence * 0.8)
    }
}

fn parse_tsv(tsv: &str) -> Vec<LineBox> {
    let mut lines: BTreeMap<u32, LineBox> = BTreeMap::new();
    for row in tsv.lines().skip(1) {
        let fields: Vec<&str> = row.split('\t').collect();
        if fields.len() < 12 {
            continue;
        }
        let Ok(level) = fields[0].parse::<u32>() else {
            continue;
        };
        let Ok(line_num) = fields[4].parse::<u32>() else {
            continue;
        };
        match level {
            4 => {
                let top = fields[7].parse().unwrap_or(0);
                let width = fields[8].parse().unwrap_or(0);
                let height = fields[9].parse().unwrap_or(0);
                lines.insert(
                    line_num,
                    LineBox {
                        top,
                        height,
                        width,
                        conf_sum: 0.0,
                        conf_count: 0,
                        max_confidence: 0.0,
                        text: String::new(),
                    },
                );
            }
            5 => {
                if let Some(line) = lines.get_mut(&line_num) {
                    if let Ok(conf) = fields[10].parse::<f64>() {
                        if conf >= 0.0 {
                            line.conf_sum += conf;
                            line.conf_count += 1;
                            if conf > line.max_confidence {
                                line.max_confidence = conf;
                            }
                        }
                    }
                    let word = fields[11].trim();
                    if !word.is_empty() {
                        if !line.text.is_empty() {
                            line.text.push(' ');
                        }
                        line.text.push_str(word);
                    }
                }
            }
            _ => {}
        }
    }
    lines.into_values().collect()
}

fn line_looks_like_subtitle(text: &str, line: &LineBox) -> bool {
    if text.is_empty() || text.chars().count() > 120 {
        return false;
    }
    if line.height < 10 || line.height > 130 || line.width < 80 {
        return false;
    }
    let persian = text.chars().filter(|c| is_persian_letter(*c)).count();
    let latin = text.chars().filter(|c| c.is_ascii_alphabetic()).count();
    if persian < MIN_PERSIAN_LETTERS {
        return false;
    }
    let total = persian + latin;
    if total == 0 || persian as f64 / (total as f64) < MIN_PERSIAN_RATIO {
        return false;
    }
    let persian_words = text
        .split_whitespace()
        .filter(|word| word.chars().any(is_persian_letter))
        .count();
    if persian_words < MIN_PERSIAN_WORDS {
        return false;
    }
    let confidence = line.confidence_score();
    if confidence >= MIN_LINE_CONFIDENCE {
        return true;
    }
    // خطوط فارسیِ خوانده‌شده اما کم‌اطمینان فقط وقتی پذیرفته می‌شوند که
    // شواهد متنی به‌تنهایی قوی باشند: طول کافی، چند واژه، فارسی غالب و عرض
    // واقعی زیرنویس. قواعد خوشه/تداوم/تعداد متن در evaluate همچنان اعمال
    // می‌شوند تا نوشتهٔ ثابت صحنه به هاردساب تبدیل نشود.
    confidence >= MIN_LINE_CONFIDENCE_WEAK
        && persian >= MIN_WEAK_PERSIAN_LETTERS
        && text.chars().count() >= MIN_WEAK_TEXT_CHARS
        && line.width >= 200
}

fn clean_text(text: &str) -> String {
    text.chars()
        .filter(|c| !is_control_or_bidi(*c) && !is_arabic_diacritic(*c) && *c != '\u{0640}')
        .collect::<String>()
        .trim()
        .to_string()
}

fn normalize_text(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .map(|c| match c {
            '\u{064A}' | '\u{0649}' => '\u{06CC}',
            '\u{0643}' => '\u{06A9}',
            other => other,
        })
        .filter(|c| {
            !is_control_or_bidi(*c)
                && !is_arabic_diacritic(*c)
                && !c.is_ascii_punctuation()
                && !is_persian_punctuation(*c)
        })
        .collect();
    cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn text_similarity(a: &str, b: &str) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let max_len = a_chars.len().max(b_chars.len());
    if max_len == 0 {
        return 1.0;
    }
    let distance = levenshtein(&a_chars, &b_chars);
    1.0 - distance as f64 / max_len as f64
}

fn levenshtein(a: &[char], b: &[char]) -> usize {
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    let mut current = vec![0; b.len() + 1];
    for (i, ca) in a.iter().enumerate() {
        current[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let substitution = previous[j] + usize::from(ca != cb);
            current[j + 1] = (current[j] + 1).min(previous[j + 1] + 1).min(substitution);
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[b.len()]
}

fn is_persian_letter(c: char) -> bool {
    matches!(
        c as u32,
        0x0621..=0x063A
            | 0x0641..=0x064A
            | 0x066E..=0x06D3
            | 0x06FA..=0x06FF
            | 0x0750..=0x077F
            | 0x08A0..=0x08FF
            | 0xFB50..=0xFDFF
            | 0xFE70..=0xFEFF
    )
}

fn is_control_or_bidi(c: char) -> bool {
    matches!(
        c as u32,
        0x200B..=0x200F | 0x202A..=0x202E | 0x2066..=0x2069 | 0xFEFF
    )
}

fn is_arabic_diacritic(c: char) -> bool {
    matches!(c as u32, 0x064B..=0x065F | 0x0670 | 0x06D6..=0x06ED)
}

fn is_persian_punctuation(c: char) -> bool {
    matches!(c, '،' | '؛' | '؟' | '«' | '»' | '٪' | 'ـ')
}

fn run_process(
    cmd: &mut Command,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<(), DetectError> {
    if cancel.load(Ordering::SeqCst) {
        return Err(DetectError::Cancelled);
    }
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
        .map_err(|e| DetectError::Failed(format!("اجرای فرایند ناموفق بود: {e}")))?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let out_thread = stdout.map(|mut pipe| {
        std::thread::spawn(move || {
            use std::io::Read;
            let mut out = String::new();
            let _ = pipe.read_to_string(&mut out);
            out
        })
    });
    let err_thread = stderr.map(|mut pipe| {
        std::thread::spawn(move || {
            use std::io::Read;
            let mut out = String::new();
            let _ = pipe.read_to_string(&mut out);
            out
        })
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        if cancel.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(DetectError::Cancelled);
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(DetectError::Failed(
                    "فرایند OCR/استخراج فریم timeout شد".into(),
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(e) => {
                let _ = child.kill();
                return Err(DetectError::Failed(format!(
                    "انتظار برای فرایند ناموفق بود: {e}"
                )));
            }
        }
    };
    let _stdout = out_thread.and_then(|t| t.join().ok()).unwrap_or_default();
    let stderr = err_thread.and_then(|t| t.join().ok()).unwrap_or_default();
    if status.success() {
        Ok(())
    } else {
        Err(DetectError::Failed(format!(
            "فرایند با کد {:?} شکست خورد: {}",
            status.code(),
            stderr.lines().take(3).collect::<Vec<_>>().join(" | ")
        )))
    }
}

struct TempWorkspace {
    path: PathBuf,
}

impl TempWorkspace {
    fn new() -> Result<Self, DetectError> {
        let path = crate::temp_workspace::create_dir("subsync-hardsub-")
            .map_err(|e| DetectError::Failed(format!("ساخت فضای موقت ناموفق بود: {e}")))?;
        Ok(Self { path })
    }
}

impl Drop for TempWorkspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn sample(cluster: usize, frame: usize, text: &str, conf: f64, top: u32) -> SampleEvidence {
        SampleEvidence {
            cluster,
            frame,
            text: Some(text.into()),
            confidence: conf,
            top,
            height: 42,
            width: 600,
            band: Some(Band::Bottom),
            error: None,
        }
    }

    fn candidate(text: &str, conf: f64, top: u32) -> OcrCandidate {
        OcrCandidate {
            text: text.into(),
            confidence: conf,
            top,
            height: 42,
            width: 600,
            band: Band::Bottom,
        }
    }

    #[test]
    fn counts_persian_letters_and_words() {
        let text = "این یک زیرنویس فارسی است";
        assert_eq!(text.chars().filter(|c| is_persian_letter(*c)).count(), 20);
        assert_eq!(
            text.split_whitespace()
                .filter(|w| w.chars().any(is_persian_letter))
                .count(),
            5
        );
    }

    #[test]
    fn normalizes_bidi_and_arabic_variants() {
        assert_eq!(
            normalize_text("\u{200f}سلام، دنيا\u{200e}"),
            "سلام دنيا".replace('ي', "ی")
        );
    }

    #[test]
    fn text_similarity_handles_ocr_noise() {
        assert!(text_similarity("سلام حالت چطوره", "سلام حالت جطوره") > 0.6);
        assert!(text_similarity("سلام حالت چطوره", "خیابان ولیعصر") < 0.4);
    }

    #[test]
    fn rejects_english_japanese_and_short_noise_lines() {
        for (text, conf) in [
            ("Hello this is an English subtitle", 95.0),
            ("こんにちは これは日本語です", 95.0),
            ("کر", 90.0),
            ("۱۲۳ ۴۵۶", 95.0),
        ] {
            let line = LineBox {
                top: 10,
                height: 42,
                width: 600,
                conf_sum: conf,
                conf_count: 1,
                max_confidence: conf,
                text: text.into(),
            };
            assert!(
                !line_looks_like_subtitle(text, &line),
                "must reject: {text}"
            );
        }
    }

    #[test]
    fn accepts_clean_persian_line() {
        let line = LineBox {
            top: 10,
            height: 42,
            width: 600,
            conf_sum: 82.0,
            conf_count: 1,
            max_confidence: 82.0,
            text: "سلام. حالت جطوره؟".into(),
        };
        assert!(line_looks_like_subtitle("سلام. حالت جطوره؟", &line));
    }

    #[test]
    fn accepts_substantial_low_confidence_persian_line() {
        // فونت‌های چسبیده/نستعلیق: چند واژهٔ conf=0 میانگین را پایین می‌آورد،
        // اما max confidence و طول/تعداد واژه شاهد متنی کافی است.
        let text = "لطفاً کدردرل بندد و چراغ را خاموش کن";
        let line = LineBox {
            top: 80,
            height: 48,
            width: 620,
            conf_sum: 14.0,
            conf_count: 4,
            max_confidence: 30.0,
            text: text.into(),
        };
        assert!(line_looks_like_subtitle(text, &line));
    }

    #[test]
    fn rejects_low_confidence_short_or_weak_text() {
        for text in ["سلام", "کر", "abc سلام"] {
            let line = LineBox {
                top: 80,
                height: 40,
                width: 180,
                conf_sum: 10.0,
                conf_count: 1,
                max_confidence: 12.0,
                text: text.into(),
            };
            assert!(!line_looks_like_subtitle(text, &line), "{text}");
        }
    }

    #[test]
    fn static_sign_repeated_across_clusters_is_not_confirmed() {
        let samples = vec![
            sample(0, 0, "خیابان ولیعصر", 92.0, 10),
            sample(0, 1, "خیابان ولیعصر", 91.0, 11),
            sample(1, 0, "خیابان ولیعصر", 93.0, 10),
            sample(1, 1, "خیابان ولیعصر", 92.0, 10),
            sample(2, 0, "خیابان ولیعصر", 90.0, 12),
            sample(2, 1, "خیابان ولیعصر", 91.0, 10),
            sample(3, 0, "خیابان ولیعصر", 92.0, 11),
            sample(3, 1, "خیابان ولیعصر", 91.0, 10),
        ];
        let clusters = vec![
            Some((
                candidate("خیابان ولیعصر", 92.0, 10),
                candidate("خیابان ولیعصر", 91.0, 11),
            )),
            Some((
                candidate("خیابان ولیعصر", 93.0, 10),
                candidate("خیابان ولیعصر", 92.0, 10),
            )),
            Some((
                candidate("خیابان ولیعصر", 90.0, 12),
                candidate("خیابان ولیعصر", 91.0, 10),
            )),
            Some((
                candidate("خیابان ولیعصر", 92.0, 11),
                candidate("خیابان ولیعصر", 91.0, 10),
            )),
        ];
        let evidence = evaluate(&samples, &clusters);
        assert!(!evidence.confirmed);
        assert!(evidence.reason.contains("ثابت"));
    }

    #[test]
    fn two_persistent_distinct_clusters_are_confirmed() {
        let samples = vec![
            sample(0, 0, "سلام حالت چطوره", 80.0, 10),
            sample(0, 1, "سلام حالت چطوره", 82.0, 11),
            sample(1, 0, "من خیلی خسته هستم", 85.0, 12),
            sample(1, 1, "من خیلی خسته هستم", 84.0, 10),
            sample(2, 0, "این آخرین صحنه است", 88.0, 10),
            sample(2, 1, "این آخرین صحنه است", 87.0, 11),
            sample(3, 0, "باید فردا زود بیدار شویم", 86.0, 10),
            sample(3, 1, "باید فردا زود بیدار شویم", 85.0, 10),
        ];
        let clusters = vec![
            Some((
                candidate("سلام حالت چطوره", 80.0, 10),
                candidate("سلام حالت چطوره", 82.0, 11),
            )),
            Some((
                candidate("من خیلی خسته هستم", 85.0, 12),
                candidate("من خیلی خسته هستم", 84.0, 10),
            )),
            Some((
                candidate("این آخرین صحنه است", 88.0, 10),
                candidate("این آخرین صحنه است", 87.0, 11),
            )),
            Some((
                candidate("باید فردا زود بیدار شویم", 86.0, 10),
                candidate("باید فردا زود بیدار شویم", 85.0, 10),
            )),
        ];
        let evidence = evaluate(&samples, &clusters);
        assert!(evidence.confirmed, "{}", evidence.reason);
        assert!(evidence.confirmed_clusters >= 1);
        assert!(evidence.clusters_with_text >= 2);
        assert!(evidence.distinct_texts >= 2);
    }

    #[test]
    fn one_cluster_is_not_enough() {
        let samples = vec![
            sample(0, 0, "سلام حالت چطوره", 80.0, 10),
            sample(0, 1, "سلام حالت چطوره", 82.0, 11),
        ];
        let clusters = vec![
            Some((
                candidate("سلام حالت چطوره", 80.0, 10),
                candidate("سلام حالت چطوره", 82.0, 11),
            )),
            None,
            None,
            None,
        ];
        let evidence = evaluate(&samples, &clusters);
        assert!(!evidence.confirmed);
    }

    #[test]
    fn parses_tsv_bbox_and_confidence() {
        let tsv = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n\
                   4\t1\t1\t1\t1\t0\t100\t50\t600\t42\t-1\t\n\
                   5\t1\t1\t1\t1\t1\t100\t50\t200\t42\t80.0\tسلام\n\
                   5\t1\t1\t1\t1\t2\t310\t50\t390\t42\t90.0\tدنیا\n";
        let lines = parse_tsv(tsv);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].top, 50);
        assert_eq!(lines[0].width, 600);
        assert!((lines[0].average_confidence() - 85.0).abs() < f64::EPSILON);
        assert_eq!(lines[0].max_confidence, 90.0);
        assert_eq!(lines[0].text, "سلام دنیا");
        assert!(best_candidate(tsv).is_some());
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "real-world video: SUBSYNC_HARDSUB_VIDEO, SUBSYNC_FFMPEG, SUBSYNC_FFPROBE لازم است"]
    fn real_detector_on_video() {
        let video = std::env::var("SUBSYNC_HARDSUB_VIDEO").expect("video path");
        let ffmpeg = PathBuf::from(std::env::var("SUBSYNC_FFMPEG").expect("ffmpeg path"));
        let ffprobe = PathBuf::from(std::env::var("SUBSYNC_FFPROBE").expect("ffprobe path"));
        let tesseract = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join("tools")
            .join("tesseract")
            .join("tesseract.exe");
        let detector = Detector::new(ffmpeg, ffprobe, tesseract).expect("detector");
        let evidence = detector
            .detect(Path::new(&video), &AtomicBool::new(false))
            .expect("detection");
        let expect_confirmed = std::env::var("SUBSYNC_HARDSUB_EXPECT")
            .map(|value| value != "0")
            .unwrap_or(true);
        assert_eq!(evidence.confirmed, expect_confirmed, "{evidence:?}");
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "real-world video: SUBSYNC_HARDSUB_VIDEO, SUBSYNC_FFMPEG, SUBSYNC_FFPROBE لازم است"]
    fn real_quick_group_confirm_on_video() {
        let video = std::env::var("SUBSYNC_HARDSUB_VIDEO").expect("video path");
        let ffmpeg = PathBuf::from(std::env::var("SUBSYNC_FFMPEG").expect("ffmpeg path"));
        let ffprobe = PathBuf::from(std::env::var("SUBSYNC_FFPROBE").expect("ffprobe path"));
        let tesseract = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join("tools")
            .join("tesseract")
            .join("tesseract.exe");
        let detector = Detector::new(ffmpeg, ffprobe, tesseract).expect("detector");
        let confirmed = detector
            .quick_group_confirm(Path::new(&video), &AtomicBool::new(false))
            .expect("quick confirm");
        let expect_confirmed = std::env::var("SUBSYNC_HARDSUB_EXPECT")
            .map(|value| value != "0")
            .unwrap_or(true);
        assert_eq!(confirmed, expect_confirmed);
    }

    #[cfg(windows)]
    #[test]
    fn missing_or_corrupt_model_is_unavailable() {
        let dir = std::env::temp_dir().join(format!(
            "subsync-ocr-model-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(dir.join("tessdata")).unwrap();
        std::fs::write(dir.join("tesseract.exe"), b"fake").unwrap();
        assert!(matches!(
            OcrEngine::new(dir.join("tesseract.exe")),
            Err(DetectError::Unavailable(_))
        ));
        std::fs::write(dir.join("tessdata").join("fas.traineddata"), b"bad").unwrap();
        std::fs::write(dir.join("tessdata").join("eng.traineddata"), b"bad").unwrap();
        assert!(matches!(
            OcrEngine::new(dir.join("tesseract.exe")),
            Err(DetectError::Unavailable(_))
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancellation_is_reported_without_spawning() {
        let cancel = AtomicBool::new(true);
        let mut cmd = Command::new("definitely-not-a-real-program");
        assert_eq!(
            run_process(&mut cmd, Duration::from_secs(1), &cancel),
            Err(DetectError::Cancelled)
        );
    }

    #[cfg(windows)]
    #[test]
    fn process_timeout_is_reported() {
        let cancel = AtomicBool::new(false);
        let mut cmd = Command::new("cmd.exe");
        cmd.args(["/c", "ping", "-n", "10", "127.0.0.1"]);
        assert!(matches!(
            run_process(&mut cmd, Duration::from_millis(150), &cancel),
            Err(DetectError::Failed(_))
        ));
    }

    #[cfg(windows)]
    #[test]
    fn real_tesseract_reads_persian_fixture() {
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let exe = manifest
            .join("resources")
            .join("tools")
            .join("tesseract")
            .join("tesseract.exe");
        let engine = OcrEngine::new(exe).expect("bundled tesseract");
        let image = manifest
            .join("tests")
            .join("fixtures")
            .join("hardsub")
            .join("persian.png");
        let out = std::env::temp_dir().join(format!(
            "subsync-ocr-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let cancel = AtomicBool::new(false);
        let result = engine
            .read_image(&image, &out, &cancel)
            .expect("OCR must run");
        let candidate = result.expect("Persian fixture must be recognized");
        assert!(candidate.text.contains("زیرنویس"), "{}", candidate.text);
        assert!(candidate.text.contains("فارسی"), "{}", candidate.text);
        assert!(candidate.confidence >= MIN_LINE_CONFIDENCE);
        let _ = std::fs::remove_file(out.with_extension("txt"));
        let _ = std::fs::remove_file(out.with_extension("tsv"));
    }

    #[cfg(windows)]
    #[test]
    fn real_tesseract_reads_nastaliq_fixture_with_weak_confidence() {
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let engine = OcrEngine::new(
            manifest
                .join("resources")
                .join("tools")
                .join("tesseract")
                .join("tesseract.exe"),
        )
        .expect("bundled tesseract");
        let image = manifest
            .join("tests")
            .join("fixtures")
            .join("hardsub")
            .join("persian_nastaliq.png");
        let out = std::env::temp_dir().join(format!(
            "subsync-ocr-nastaliq-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let cancel = AtomicBool::new(false);
        let candidate = engine
            .read_image(&image, &out, &cancel)
            .expect("OCR must run")
            .expect("Nastaliq fixture must pass the weak-text gate");
        assert!(
            candidate
                .text
                .chars()
                .filter(|c| is_persian_letter(*c))
                .count()
                >= MIN_WEAK_PERSIAN_LETTERS,
            "{}",
            candidate.text
        );
        assert!(candidate.confidence >= MIN_LINE_CONFIDENCE_WEAK);
        let _ = std::fs::remove_file(out.with_extension("tsv"));
    }

    #[cfg(windows)]
    #[test]
    fn real_tesseract_rejects_non_persian_or_degraded_fixtures() {
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let engine = OcrEngine::new(
            manifest
                .join("resources")
                .join("tools")
                .join("tesseract")
                .join("tesseract.exe"),
        )
        .expect("bundled tesseract");
        let cancel = AtomicBool::new(false);
        for name in ["english.png", "japanese.png", "inconclusive.png"] {
            let image = manifest
                .join("tests")
                .join("fixtures")
                .join("hardsub")
                .join(name);
            let out = std::env::temp_dir().join(format!(
                "subsync-ocr-test-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let result = engine.read_image(&image, &out, &cancel).expect("OCR run");
            assert!(result.is_none(), "{name} must not be Persian: {result:?}");
            let _ = std::fs::remove_file(out.with_extension("txt"));
            let _ = std::fs::remove_file(out.with_extension("tsv"));
        }
    }
}
