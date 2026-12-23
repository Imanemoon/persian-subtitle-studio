//! تشخیص آفلاین زیرنویس فارسیِ حک‌شده در تصویر (HardSub).
//!
//! موتور: Tesseract 5.5.3 (static Windows build) + مدل رسمی `fas` و `eng`.
//! هیچ فریمی از دستگاه خارج نمی‌شود و هیچ API/کلیدی لازم نیست.
//!
//! تصمیم‌گیری عمداً محافظه‌کارانه است: چند خوشهٔ زمانی، دو فریم در هر خوشه،
//! دو ناحیهٔ احتمالی زیرنویس، آستانهٔ اطمینان و شرط «حداقل دو متن متفاوت».
//! اگر شاهد کافی نباشد، نتیجه منفی است و pipeline عادی ادامه می‌یابد.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

/// تعداد خوشه‌های زمانی نمونه‌گیری در طول ویدیو.
///
/// شانزده خوشه در دو مرحلهٔ هشت‌تایی پیمایش می‌شود: اگر شاهد کافی در مرحلهٔ
/// اول فراهم شود، مرحلهٔ دوم اجرا نمی‌شود. این پوشش بیشتر، شکاف‌های زمانی
/// زیرنویس‌های پراکنده را کم می‌کند بدون آنکه هر ویدیو هزینهٔ کامل را بپردازد.
pub const SAMPLE_CLUSTERS: usize = 16;
/// اندازهٔ مرحلهٔ اول. شاخص‌های زوج در این مرحله پیمایش می‌شوند تا هشت نمونه
/// روی کل طول ویدیو پخش شوند، نه فقط نیمهٔ اول. مراحل بعدی شکاف‌ها را پر
/// می‌کنند و کوچک‌ترند تا پس از تأیید، کار باقی‌مانده هدر نرود.
pub const CLUSTERS_PER_STAGE: usize = 8;
/// اندازهٔ مراحل بعدی (۴ خوشه) — ارزیابی زودهنگام‌تر و توقف سریع‌تر.
pub const FOLLOWUP_CLUSTERS_PER_STAGE: usize = 4;
/// حداقل پوشش خوشه‌ای برای یک نتیجهٔ «قطعاً منفی» قابل‌اتکا در سطح گروه:
/// هشت خوشهٔ مرحلهٔ اول + چهار خوشهٔ مرحلهٔ دوم (۱۲ خوشه) که در خروج زودهنگام
/// تمیز پوشش داده می‌شود.
pub const MIN_CONFIDENT_NEGATIVE_CLUSTERS: usize = CLUSTERS_PER_STAGE + FOLLOWUP_CLUSTERS_PER_STAGE;
/// دو فریم با فاصلهٔ کوتاه در هر خوشه؛ برای اثبات پایداری موقت.
pub const FRAMES_PER_CLUSTER: usize = 2;
/// فاصلهٔ فریم دوم هر خوشه (ثانیه).
pub const CLUSTER_FRAME_GAP: f64 = 0.5;
/// فریم سوم فقط وقتی دو فریم اول جفت پایدار نسازند.
pub const EXTRA_FRAME_OFFSET: f64 = 1.0;
/// سقف workerهای OCR هم‌زمان؛ Tesseract CPU-bound است و باید برای UI جا بماند.
pub const MAX_OCR_WORKERS: usize = 4;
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
/// نسبت حروف فارسی به همهٔ کاراکترهای غیرفاصله. نویز OCR روی بافت صحنه
/// معمولاً پر از نقطه/پرانتز/رقم است و این نسبت را پایین می‌آورد.
pub const MIN_PERSIAN_CHAR_RATIO: f64 = 0.50;
/// دست‌کم یک واژهٔ فارسی با این تعداد حرف لازم است؛ «سس سس» تکراری از
/// بافت صحنه، زیرنویس واقعی نیست.
pub const MIN_MEANINGFUL_PERSIAN_WORD_LETTERS: usize = 3;
/// میانگین حروف فارسیِ هر واژه. نویز OCR روی بافت صحنه معمولاً حروف را به
/// تک‌حرف/دو‌حرف می‌شکند (مثل «چ وج ردو»)؛ زیرنویس واقعی چنین الگویی ندارد.
pub const MIN_PERSIAN_WORD_AVERAGE_LETTERS: f64 = 2.5;
pub const MIN_LINE_CONFIDENCE: f64 = 55.0;
/// کف پذیرش خطوط کم‌اطمینان اما متنیِ قوی (فونت‌های چسبیده/نستعلیق).
pub const MIN_LINE_CONFIDENCE_WEAK: f64 = 20.0;
pub const MIN_WEAK_PERSIAN_LETTERS: usize = 8;
pub const MIN_WEAK_TEXT_CHARS: usize = 12;
pub const MIN_BEST_CONFIDENCE: f64 = 25.0;
pub const MIN_TEXT_SIMILARITY: f64 = 0.55;

const OCR_TIMEOUT: Duration = Duration::from_secs(20);
const EXTRACT_TIMEOUT: Duration = Duration::from_secs(45);

/// ناحیهٔ اصلی زیرنویس: ۳۸٪ تا ۱۰۰٪ ارتفاع. یک برشِ واحد هر دو ناحیهٔ
/// پایین و میانی را پوشش می‌دهد؛ بنابراین برای هر فریم معمولاً یک OCR کافی
/// است، نه دو OCR جداگانه.
const PRIMARY_BAND_TOP: f64 = 0.38;
const PRIMARY_BAND_HEIGHT: f64 = 0.62;
/// شروع ناحیهٔ پایین در مختصات فریم کامل — برای تعیین ناحیهٔ خط در برش واحد.
const BOTTOM_BAND_START: f64 = 0.68;
/// آستانهٔ روشنایی لایهٔ متنی ۸۰ است. زیرنویس‌های زرد/سفید روی زمینهٔ تیره
/// پس از نگاتیو به متن سیاه روی زمینهٔ سفید تبدیل می‌شوند و Tesseract آن را
/// بسیار مطمئن‌تر از تصویر رنگی اصلی می‌خواند.
/// فیلتر برش واحد + دو لایهٔ متنی؛ سه خروجی `[bo]`، `[po]` و `[wo]`.
/// لایهٔ `[po]` برای متن‌های روشن/زرد و لایهٔ `[wo]` برای زیرنویس سفید روی
/// زمینهٔ روشن یا خاکستری است؛ هیچ‌کدام به‌تنهایی همهٔ سبک‌ها را پوشش نمی‌دهد.
const PRIMARY_BAND_FILTER: &str = "[0:v]scale=1280:-2,split=3[b][p][w];\
[b]crop=iw:ih*0.62:0:ih*0.38[bo];\
[p]crop=iw:ih*0.62:0:ih*0.38,format=gray,negate,\
lut=y=if(gt(val\\,80)\\,255\\,0)[po];\
[w]crop=iw:ih*0.62:0:ih*0.38,format=gray,\
lut=y=if(gt(val\\,170)\\,0\\,255)[wo]";
/// همان برش/لایه‌های ناحیهٔ اصلی برای استخراج دسته‌ای دو فریم یک خوشه در یک
/// فرایند FFmpeg (`fps=2` → لحظه‌های 0 و 0.5 ثانیه). یک decode/فراخوانی
/// به‌جای دو فراخوانی جدا، بدون تغییر در آستانه‌ها یا تصمیم‌گیری.
const PRIMARY_BAND_BATCH_FILTER: &str = "[0:v]fps=2,scale=1280:-2,split=3[b][p][w];\
[b]crop=iw:ih*0.62:0:ih*0.38[bo];\
[p]crop=iw:ih*0.62:0:ih*0.38,format=gray,negate,\
lut=y=if(gt(val\\,80)\\,255\\,0)[po];\
[w]crop=iw:ih*0.62:0:ih*0.38,format=gray,\
lut=y=if(gt(val\\,170)\\,0\\,255)[wo]";
/// ناحیهٔ بالای فریم برای زیرنویس‌های غیرمعمول — فقط fallback.
const TOP_BAND_FILTER: &str = "[0:v]scale=1280:-2,split=3[t][p][w];\
[t]crop=iw:ih*0.22:0:ih*0.06[to];\
[p]crop=iw:ih*0.22:0:ih*0.06,format=gray,negate,\
lut=y=if(gt(val\\,80)\\,255\\,0)[po];\
[w]crop=iw:ih*0.22:0:ih*0.06,format=gray,\
lut=y=if(gt(val\\,170)\\,0\\,255)[wo]";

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

#[derive(Debug, Clone, PartialEq)]
pub struct OcrCandidate {
    pub text: String,
    pub confidence: f64,
    pub top: u32,
    pub height: u32,
    pub width: u32,
    pub band: Band,
}

/// خروجی خام OCR: کاندید تأییدشده (در صورت وجود) و این‌که آیا Tesseract
/// اصلاً متنی دیده است. دومی فقط برای تصمیم «تلاش دوم لازم است یا نه» است و
/// هرگز به‌تنهایی شاهد هاردساب محسوب نمی‌شود.
#[derive(Debug, Clone, PartialEq)]
pub struct OcrObservation {
    pub candidate: Option<OcrCandidate>,
    pub saw_text: bool,
    /// آیا حداقل یک خط با حروف فارسی کافی دیده شد؟ (حتی اگر گیت ردش کند)
    pub saw_persian_text: bool,
}

/// شمارنده‌های تشخیص برای لاگ/بنچمارک — هیچ‌کدام در تصمیم اثر ندارند.
#[derive(Debug, Default)]
struct DetectStats {
    ocr_invocations: AtomicUsize,
    extraction_invocations: AtomicUsize,
}

impl DetectStats {
    fn ocr(&self) {
        self.ocr_invocations.fetch_add(1, Ordering::Relaxed);
    }

    fn extraction(&self) {
        self.extraction_invocations.fetch_add(1, Ordering::Relaxed);
    }

    fn ocr_count(&self) -> usize {
        self.ocr_invocations.load(Ordering::Relaxed)
    }

    fn extraction_count(&self) -> usize {
        self.extraction_invocations.load(Ordering::Relaxed)
    }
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
    /// تعداد خوشه‌هایی که در همین اجرا واقعاً پیمایش شدند (۱۲ یا ۱۶).
    pub clusters_sampled: usize,
    /// تعداد فراخوانی‌های Tesseract برای این تصمیم.
    pub ocr_invocations: usize,
    /// تعداد فراخوانی‌های FFmpeg برای استخراج فریم/ناحیه.
    pub extraction_invocations: usize,
    /// مدت واقعی تشخیص (پروب + استخراج + OCR + ارزیابی).
    pub duration_ms: u64,
    pub reason: String,
    pub samples: Vec<SampleEvidence>,
}

impl HardSubEvidence {
    /// آیا این نتیجه برای «گروه بدون هاردساب» به‌اندازهٔ کافی قطعی است؟
    ///
    /// فقط وقتی درست است که تشخیص کامل شده باشد (دست‌کم پوشش ۱۲ خوشه)، هیچ
    /// خطای نمونه/استخراج/OCR ثبت نشده باشد و هیچ متنی فارسی دیده نشده باشد.
    /// هر متن فارسیِ دیده‌شده (حتی کم‌اطمینان/تکراری) یا هر خطا = نامطمئن؛
    /// تصمیم‌گیری گروهی محافظه‌کارانه ادامهٔ OCR مستقل است.
    pub fn is_confident_negative(&self) -> bool {
        !self.confirmed
            && self.frames_with_persian == 0
            && self.frames_sampled > 0
            && self.clusters_sampled >= MIN_CONFIDENT_NEGATIVE_CLUSTERS
            && !self.samples.is_empty()
            && self.samples.iter().all(|sample| sample.error.is_none())
    }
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
        self.read_image_observed(image, output_base, cancel)
            .map(|observation| observation.candidate)
    }

    /// OCR کامل با این اطلاعات که Tesseract اصلاً متنی دیده یا نه.
    pub fn read_image_observed(
        &self,
        image: &Path,
        output_base: &Path,
        cancel: &AtomicBool,
    ) -> Result<OcrObservation, DetectError> {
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
            .map(|observation| observation.candidate)
    }

    fn read_image_variant(
        &self,
        image: &Path,
        output_base: &Path,
        cancel: &AtomicBool,
        psm: u8,
        alternate_threshold: bool,
    ) -> Result<OcrObservation, DetectError> {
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
        let lines = parse_tsv(&tsv);
        let saw_text = lines.iter().any(|line| !clean_text(&line.text).is_empty());
        let saw_persian_text = lines.iter().any(|line| {
            let text = clean_text(&line.text);
            text.chars().filter(|c| is_persian_letter(*c)).count() >= MIN_PERSIAN_LETTERS
                && text.chars().count() >= 8
        });
        Ok(OcrObservation {
            candidate: best_candidate_from_lines(&lines),
            saw_text,
            saw_persian_text,
        })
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
        let stats = DetectStats::default();
        let mut texts = Vec::new();
        // چهار لحظهٔ پراکنده؛ دو متن متفاوت برای عبور از گیت تابلو/نوشتهٔ ثابت.
        for (index, fraction) in [0.2_f64, 0.4, 0.6, 0.8].into_iter().enumerate() {
            if cancel.load(Ordering::SeqCst) {
                return Err(DetectError::Cancelled);
            }
            let time = (duration * fraction).clamp(0.8, duration - 1.0);
            let stem = format!("quick{index}");
            let primary = workspace.path.join(format!("{stem}-primary.png"));
            let layer = workspace.path.join(format!("{stem}-layer.png"));
            let white = workspace.path.join(format!("{stem}-white.png"));
            match self.extract_primary_band(video, time, &primary, &layer, &white, cancel, &stats) {
                Ok(()) => {}
                Err(DetectError::Cancelled) => return Err(DetectError::Cancelled),
                Err(_) => continue,
            }
            let image_height = png_dimensions(&primary)
                .map(|(_, height)| height)
                .unwrap_or(0);
            let mut best: Option<OcrCandidate> = None;
            let mut layer_saw_persian = false;
            match self.read_observed_counted(&layer, &workspace.path.join(&stem), cancel, &stats) {
                Ok(observation) => {
                    layer_saw_persian = observation.saw_persian_text;
                    if let Some(candidate) = observation.candidate {
                        consider_candidate(&mut best, candidate, image_height);
                    }
                }
                Err(DetectError::Cancelled) => return Err(DetectError::Cancelled),
                Err(_) => {}
            }
            // لایهٔ سفید فقط وقتی لازم است که لایهٔ روشن کاندید قوی نداده باشد.
            let mut white_saw_persian = false;
            if best
                .as_ref()
                .map(|candidate| candidate.confidence < MIN_LINE_CONFIDENCE)
                .unwrap_or(true)
            {
                match self.read_observed_counted(
                    &white,
                    &workspace.path.join(format!("{stem}-white")),
                    cancel,
                    &stats,
                ) {
                    Ok(observation) => {
                        white_saw_persian = observation.saw_persian_text;
                        if let Some(candidate) = observation.candidate {
                            consider_candidate(&mut best, candidate, image_height);
                        }
                    }
                    Err(DetectError::Cancelled) => return Err(DetectError::Cancelled),
                    Err(_) => {}
                }
            }
            let need_original = match &best {
                Some(candidate) => candidate.confidence < MIN_LINE_CONFIDENCE,
                None => layer_saw_persian || white_saw_persian,
            };
            if need_original {
                match self.read_observed_counted(
                    &primary,
                    &workspace.path.join(format!("{stem}-primary")),
                    cancel,
                    &stats,
                ) {
                    Ok(observation) => {
                        if let Some(candidate) = observation.candidate {
                            consider_candidate(&mut best, candidate, image_height);
                        }
                    }
                    Err(DetectError::Cancelled) => return Err(DetectError::Cancelled),
                    Err(_) => {}
                }
            }
            if best.is_none() {
                if let Ok(Some(candidate)) = self.read_fallback_counted(
                    &primary,
                    &workspace.path.join(format!("{stem}-alt")),
                    cancel,
                    &stats,
                ) {
                    consider_candidate(&mut best, candidate, image_height);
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

    fn read_observed_counted(
        &self,
        image: &Path,
        output_base: &Path,
        cancel: &AtomicBool,
        stats: &DetectStats,
    ) -> Result<OcrObservation, DetectError> {
        stats.ocr();
        self.ocr.read_image_observed(image, output_base, cancel)
    }

    fn read_fallback_counted(
        &self,
        image: &Path,
        output_base: &Path,
        cancel: &AtomicBool,
        stats: &DetectStats,
    ) -> Result<Option<OcrCandidate>, DetectError> {
        stats.ocr();
        self.ocr.read_image_fallback(image, output_base, cancel)
    }

    /// نمونه‌گیری و OCR یک فریم از تصاویر از پیش استخراج‌شده: یک ناحیهٔ واحد
    /// (پایین+میانی) با لایهٔ متنی، سپس نسخهٔ اصلی/تلاش جایگزین فقط در صورت
    /// نیاز. شمارندهٔ فراخوانی‌ها در `stats` ثبت می‌شود تا بنچمارک از شمارش
    /// واقعی بیاید.
    #[allow(clippy::too_many_arguments)]
    fn ocr_frame(
        &self,
        video: &Path,
        time: f64,
        stem: &str,
        workspace: &TempWorkspace,
        images: &FrameImages,
        cancel: &AtomicBool,
        allow_fallback: bool,
        allow_white: bool,
        stats: &DetectStats,
    ) -> Result<(Option<OcrCandidate>, Option<String>), DetectError> {
        let layer = images.layer.as_path();
        let white = images.white.as_path();
        let primary = images.primary.as_path();
        let image_height = images.image_height;
        let mut best: Option<OcrCandidate> = None;
        let mut last_error = None;
        let mut layer_saw_persian = false;
        let mut primary_saw_persian = false;

        match self.read_observed_counted(layer, &workspace.path.join(stem), cancel, stats) {
            Ok(observation) => {
                layer_saw_persian = observation.saw_persian_text;
                if let Some(candidate) = observation.candidate {
                    consider_candidate(&mut best, candidate, image_height);
                }
            }
            Err(DetectError::Cancelled) => return Err(DetectError::Cancelled),
            Err(err) => last_error = Some(format!("{err:?}")),
        }

        // زیرنویس سفید روی زمینهٔ روشن/خاکستری با لایهٔ روشن خوانده نمی‌شود؛
        // لایهٔ دوم فقط برای فریم اول خوشه و وقتی کاندید قوی از لایهٔ اول
        // نیامده باشد اجرا می‌شود. زیرنویس واقعی معمولاً بیش از یک ثانیه
        // می‌ماند، بنابراین یک فریم برای پوشش کافی است و منفی‌های تمیز هزینهٔ
        // OCR سه‌برابر نمی‌پردازند.
        let mut white_saw_persian = false;
        if allow_white
            && best
                .as_ref()
                .map(|candidate| candidate.confidence < MIN_LINE_CONFIDENCE)
                .unwrap_or(true)
        {
            match self.read_observed_counted(
                white,
                &workspace.path.join(format!("{stem}-white")),
                cancel,
                stats,
            ) {
                Ok(observation) => {
                    white_saw_persian = observation.saw_persian_text;
                    if let Some(candidate) = observation.candidate {
                        consider_candidate(&mut best, candidate, image_height);
                    }
                }
                Err(DetectError::Cancelled) => return Err(DetectError::Cancelled),
                Err(err) => last_error = Some(format!("{err:?}")),
            }
        }

        // نسخهٔ اصلی فقط وقتی لازم است: کاندید ضعیف داریم، یا Tesseract در
        // یکی از لایه‌های متنی متن فارسی دیده اما گیت آن را نپذیرفته است.
        // روی خوشه‌های دارای بودجهٔ fallback، نسخهٔ اصلی حتی بدون این نشانه
        // هم یک‌بار آزمایش می‌شود تا زیرنویس‌های رنگی/کم‌کنتراست که هیچ‌کدام
        // از دو آستانهٔ لایه‌ها نمی‌گیرند از دست نروند.
        let need_original = original_ocr_needed(
            best.as_ref(),
            layer_saw_persian,
            white_saw_persian,
            allow_fallback,
        );
        if need_original {
            match self.read_observed_counted(
                primary,
                &workspace.path.join(format!("{stem}-primary")),
                cancel,
                stats,
            ) {
                Ok(observation) => {
                    primary_saw_persian = observation.saw_persian_text;
                    if let Some(candidate) = observation.candidate {
                        consider_candidate(&mut best, candidate, image_height);
                    }
                }
                Err(DetectError::Cancelled) => return Err(DetectError::Cancelled),
                Err(err) => last_error = Some(format!("{err:?}")),
            }
        }

        let persian_signal = layer_saw_persian || white_saw_persian || primary_saw_persian;
        // تلاش دوم فقط برای تصاویر سخت (PSM 7 + threshold جایگزین) و وقتی
        // دست‌کم یکی از لایه‌ها متن فارسیِ خام دیده باشد؛ روی فریم‌های بدون
        // هیچ نشانهٔ متنی، این OCR اضافی فقط هزینهٔ منفی‌های تمیز است.
        if should_try_signal_fallback(allow_fallback, best.is_none(), persian_signal) {
            match self.read_fallback_counted(
                primary,
                &workspace.path.join(format!("{stem}-alt")),
                cancel,
                stats,
            ) {
                Ok(Some(candidate)) => consider_candidate(&mut best, candidate, image_height),
                Ok(None) => {}
                Err(DetectError::Cancelled) => return Err(DetectError::Cancelled),
                Err(err) => last_error = Some(format!("{err:?}")),
            }
        }

        // ناحیهٔ بالای فریم — فقط اگر ناحیهٔ اصلی نتیجه‌ای نداشت و دست‌کم
        // یکی از لایه‌ها/تصویر اصلی نشانهٔ متن فارسی خام داده باشد. روی
        // فریم‌های تمیز بدون هیچ نشانهٔ متنی، OCR و استخراج ناحیهٔ بالا فقط
        // هزینهٔ اضافه است و تأثیری در تأیید خوشه‌ها ندارد.
        if should_try_signal_fallback(allow_fallback, best.is_none(), persian_signal) {
            let top = workspace.path.join(format!("{stem}-top.png"));
            let top_layer = workspace.path.join(format!("{stem}-top-layer.png"));
            let top_white = workspace.path.join(format!("{stem}-top-white.png"));
            match self.extract_top_band(video, time, &top, &top_layer, &top_white, cancel, stats) {
                Ok(()) => {
                    let mut top_saw_persian = false;
                    match self.read_observed_counted(
                        &top_layer,
                        &workspace.path.join(format!("{stem}-top-layer")),
                        cancel,
                        stats,
                    ) {
                        Ok(observation) => {
                            top_saw_persian = observation.saw_persian_text;
                            if let Some(candidate) = observation.candidate {
                                consider_top_candidate(&mut best, candidate);
                            }
                        }
                        Err(DetectError::Cancelled) => return Err(DetectError::Cancelled),
                        Err(err) => last_error = Some(format!("{err:?}")),
                    }
                    if best.is_none() {
                        match self.read_observed_counted(
                            &top_white,
                            &workspace.path.join(format!("{stem}-top-white")),
                            cancel,
                            stats,
                        ) {
                            Ok(observation) => {
                                top_saw_persian |= observation.saw_persian_text;
                                if let Some(candidate) = observation.candidate {
                                    consider_top_candidate(&mut best, candidate);
                                }
                            }
                            Err(DetectError::Cancelled) => return Err(DetectError::Cancelled),
                            Err(err) => last_error = Some(format!("{err:?}")),
                        }
                    }
                    if best.is_none() && top_saw_persian {
                        match self.read_observed_counted(
                            &top,
                            &workspace.path.join(format!("{stem}-top")),
                            cancel,
                            stats,
                        ) {
                            Ok(observation) => {
                                if let Some(candidate) = observation.candidate {
                                    consider_top_candidate(&mut best, candidate);
                                }
                            }
                            Err(DetectError::Cancelled) => return Err(DetectError::Cancelled),
                            Err(err) => last_error = Some(format!("{err:?}")),
                        }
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
        let started = Instant::now();
        let duration = crate::media::ffprobe::probe_duration(&self.ffprobe, video, cancel)
            .map_err(|e| DetectError::Failed(format!("خواندن مدت ویدیو ناموفق بود: {e:?}")))?
            .ok_or_else(|| DetectError::Unavailable("مدت ویدیو برای نمونه‌گیری مشخص نشد".into()))?;
        self.detect_with_preprobed_duration_from(video, duration, cancel, started)
    }

    pub(crate) fn detect_with_preprobed_duration(
        &self,
        video: &Path,
        duration: f64,
        cancel: &AtomicBool,
        started: Instant,
    ) -> Result<HardSubEvidence, DetectError> {
        self.detect_with_preprobed_duration_from(video, duration, cancel, started)
    }

    fn detect_with_preprobed_duration_from(
        &self,
        video: &Path,
        duration: f64,
        cancel: &AtomicBool,
        started: Instant,
    ) -> Result<HardSubEvidence, DetectError> {
        if cancel.load(Ordering::SeqCst) {
            return Err(DetectError::Cancelled);
        }
        if duration < 4.0 {
            return Err(DetectError::Unavailable(
                "ویدیو برای نمونه‌گیری زمانی کوتاه‌تر از حد لازم است".into(),
            ));
        }

        let workspace = TempWorkspace::new()?;
        let stats = DetectStats::default();
        let mut samples = Vec::new();
        let mut cluster_best: Vec<Option<(OcrCandidate, OcrCandidate)>> =
            Vec::with_capacity(SAMPLE_CLUSTERS);
        let mut clusters_sampled = 0;

        for (stage, clusters) in sampling_stages().iter().enumerate() {
            // مرحلهٔ اول پهن است؛ مراحل بعدی ۴ خوشه‌ای‌اند. هر مرحله در
            // موج‌های هم‌اندازهٔ workerها پردازش و پس از هر موج ارزیابی می‌شود:
            // چون همهٔ شرط‌های تأیید یکنوا هستند، اگر زیرمجموعه‌ای از شواهد
            // تأیید کند، شواهد کامل همان مرحله هم قطعاً تأیید می‌کرد؛ پس توقف
            // زودهنگام تصمیم را تغییر نمی‌دهد و فقط کار باقی‌مانده را حذف می‌کند.
            let wave_size = detection_wave_size();
            let mut last_evidence: Option<HardSubEvidence> = None;
            for chunk in clusters.chunks(wave_size) {
                let results = self.run_cluster_stage(
                    video,
                    duration,
                    chunk,
                    &workspace,
                    cancel,
                    &stats,
                    stage == 0,
                )?;
                for result in results {
                    samples.extend(result.samples);
                    cluster_best.push(result.pair);
                }
                clusters_sampled += chunk.len();
                let evidence = evaluate(&samples, &cluster_best);
                if evidence.confirmed {
                    return Ok(attach_diagnostics(
                        evidence,
                        &stats,
                        started,
                        clusters_sampled,
                    ));
                }
                last_evidence = Some(evidence);
            }
            // پس از پوشش دوازده خوشه (هشت خوشهٔ زوج + چهار خوشهٔ فرد نخست)
            // اگر هیچ متن فارسی دیده نشود، خوشه‌های باقی‌مانده فقط هزینهٔ
            // منفی‌های تمیز را بالا می‌برند. این توقف دیرتر از توقف قبلی
            // (فقط هشت خوشهٔ زوج) است تا ویدیوهایی مثل Summer Time Render 05
            // که شواهدشان فقط در خوشه‌های فرد نخست است از دست نروند.
            if stage == 1 {
                if let Some(evidence) = last_evidence {
                    if should_exit_clean_after_stage(stage, evidence.frames_with_persian) {
                        return Ok(attach_diagnostics(
                            evidence,
                            &stats,
                            started,
                            clusters_sampled,
                        ));
                    }
                }
            }
        }

        Ok(attach_diagnostics(
            evaluate(&samples, &cluster_best),
            &stats,
            started,
            clusters_sampled,
        ))
    }

    /// پیمایش موازی یک مرحله از خوشه‌ها. خروجی همیشه به ترتیب ورودی است.
    #[allow(clippy::too_many_arguments)]
    fn run_cluster_stage(
        &self,
        video: &Path,
        duration: f64,
        clusters: &[usize],
        workspace: &TempWorkspace,
        cancel: &AtomicBool,
        stats: &DetectStats,
        include_extra_frame: bool,
    ) -> Result<Vec<ClusterResult>, DetectError> {
        let len = clusters.len();
        if len == 0 {
            return Ok(Vec::new());
        }
        let workers = detection_wave_size().min(len).max(1);
        let queue = Mutex::new(VecDeque::from_iter(clusters.iter().copied().enumerate()));
        let results: Mutex<Vec<Option<ClusterResult>>> =
            Mutex::new((0..len).map(|_| None).collect());
        let error: Mutex<Option<DetectError>> = Mutex::new(None);

        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| loop {
                    if error
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .is_some()
                    {
                        break;
                    }
                    let Some((slot, cluster)) = queue
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .pop_front()
                    else {
                        break;
                    };
                    if cancel.load(Ordering::SeqCst) {
                        *error
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner) =
                            Some(DetectError::Cancelled);
                        break;
                    }
                    match self.detect_cluster(
                        video,
                        duration,
                        cluster,
                        workspace,
                        cancel,
                        stats,
                        include_extra_frame,
                    ) {
                        Ok(result) => {
                            results
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner)[slot] =
                                Some(result);
                        }
                        Err(err) => {
                            *error
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(err);
                            break;
                        }
                    }
                });
            }
        });

        if let Some(err) = error
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        {
            return Err(err);
        }
        let mut ordered = Vec::with_capacity(len);
        let mut slots = results
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for slot in slots.iter_mut() {
            match slot.take() {
                Some(result) => ordered.push(result),
                None => {
                    return Err(DetectError::Failed(
                        "نتیجهٔ یکی از خوشه‌های تشخیص HardSub گم شد".into(),
                    ))
                }
            }
        }
        Ok(ordered)
    }

    #[allow(clippy::too_many_arguments)]
    fn detect_cluster(
        &self,
        video: &Path,
        duration: f64,
        cluster: usize,
        workspace: &TempWorkspace,
        cancel: &AtomicBool,
        stats: &DetectStats,
        include_extra_frame: bool,
    ) -> Result<ClusterResult, DetectError> {
        let fraction = 0.04 + cluster as f64 * (0.92 / (SAMPLE_CLUSTERS.saturating_sub(1)) as f64);
        let latest_base = (duration - 2.0).max(0.8);
        let base = (duration * fraction).clamp(0.8, latest_base);
        let base_times: Vec<f64> = (0..FRAMES_PER_CLUSTER)
            .map(|frame| (base + frame as f64 * CLUSTER_FRAME_GAP).min(duration - 0.1))
            .collect();
        // دو فریم پایهٔ هر خوشه در یک فرایند FFmpeg استخراج می‌شوند. فریم سوم
        // فقط در مرحلهٔ اول و فقط وقتی لازم است (کاندید از دو فریم اول آمده و
        // جفت پایداری ساخته نشده) جداگانه استخراج می‌شود؛ اگر دو فریم اول هیچ
        // کاندیدی نداده باشند، فریم سوم به‌تنهایی نمی‌تواند جفت بسازد و از
        // پردازش/OCR آن صرف‌نظر می‌شود.
        let frames = match self.extract_cluster_band(
            video,
            base,
            cluster,
            FRAMES_PER_CLUSTER,
            workspace,
            cancel,
            stats,
        ) {
            Ok(frames) => frames,
            Err(DetectError::Cancelled) => return Err(DetectError::Cancelled),
            Err(err) => {
                let samples = base_times
                    .iter()
                    .enumerate()
                    .map(|(frame, _)| SampleEvidence {
                        cluster,
                        frame,
                        text: None,
                        confidence: 0.0,
                        top: 0,
                        height: 0,
                        width: 0,
                        band: None,
                        error: Some(format!("{err:?}")),
                    })
                    .collect();
                return Ok(ClusterResult {
                    samples,
                    pair: None,
                });
            }
        };
        let mut frame_candidates: Vec<Option<OcrCandidate>> = Vec::new();
        let mut samples = Vec::new();
        let mut pair = None;
        for (frame, time) in base_times.iter().enumerate() {
            if cancel.load(Ordering::SeqCst) {
                return Err(DetectError::Cancelled);
            }
            let stem = format!("c{cluster}-f{frame}");
            // بودجهٔ fallback محدود: فقط فریم اولِ خوشه‌های مضرب ۴. خوشه‌های
            // زوج مرحلهٔ اول پوشش کل ویدیو را می‌دهند، اما OCR جایگزین فقط
            // برای نیمی از آن‌ها اجرا می‌شود تا هزینه از بودجهٔ قبلی بیشتر نشود.
            let allow_fallback = frame == 0 && cluster.is_multiple_of(4);
            // لایهٔ سفید فقط برای فریم اول هر خوشه؛ برای پوشش زیرنویس سفید
            // کافی است و هزینهٔ منفی‌های تمیز را کنترل می‌کند.
            let allow_white = frame == 0;
            let (best, last_error) = self.ocr_frame(
                video,
                *time,
                &stem,
                workspace,
                &frames[frame],
                cancel,
                allow_fallback,
                allow_white,
                stats,
            )?;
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
        if should_sample_extra_frame(include_extra_frame, pair.is_some(), &frame_candidates) {
            let extra_frame = FRAMES_PER_CLUSTER;
            let extra_time = (base + EXTRA_FRAME_OFFSET).min(duration - 0.1);
            let stem = format!("c{cluster}-f{extra_frame}");
            let primary = workspace.path.join(format!("{stem}-primary.png"));
            let layer = workspace.path.join(format!("{stem}-layer.png"));
            let white = workspace.path.join(format!("{stem}-white.png"));
            match self
                .extract_primary_band(video, extra_time, &primary, &layer, &white, cancel, stats)
            {
                Ok(()) => {
                    let images = FrameImages::from_paths(primary, layer, white);
                    let (best, last_error) = self.ocr_frame(
                        video, extra_time, &stem, workspace, &images, cancel, false, false, stats,
                    )?;
                    samples.push(SampleEvidence {
                        cluster,
                        frame: extra_frame,
                        text: best.as_ref().map(|c| c.text.clone()),
                        confidence: best.as_ref().map(|c| c.confidence).unwrap_or(0.0),
                        top: best.as_ref().map(|c| c.top).unwrap_or(0),
                        height: best.as_ref().map(|c| c.height).unwrap_or(0),
                        width: best.as_ref().map(|c| c.width).unwrap_or(0),
                        band: best.as_ref().map(|c| c.band),
                        error: if best.is_none() { last_error } else { None },
                    });
                    frame_candidates.push(best);
                    pair = best_pair(&frame_candidates);
                }
                Err(DetectError::Cancelled) => return Err(DetectError::Cancelled),
                Err(err) => {
                    samples.push(SampleEvidence {
                        cluster,
                        frame: extra_frame,
                        text: None,
                        confidence: 0.0,
                        top: 0,
                        height: 0,
                        width: 0,
                        band: None,
                        error: Some(format!("{err:?}")),
                    });
                }
            }
        }
        Ok(ClusterResult { samples, pair })
    }

    /// استخراج ناحیهٔ واحد زیرنویس + لایهٔ متنی با یک فرایند FFmpeg.
    #[allow(clippy::too_many_arguments)]
    fn extract_primary_band(
        &self,
        video: &Path,
        time: f64,
        primary: &Path,
        layer: &Path,
        white: &Path,
        cancel: &AtomicBool,
        stats: &DetectStats,
    ) -> Result<(), DetectError> {
        stats.extraction();
        let mut cmd = Command::new(&self.ffmpeg);
        cmd.args(["-nostdin", "-hide_banner", "-loglevel", "error"])
            .args(["-ss", &format!("{time:.3}")])
            .arg("-i")
            .arg(video)
            .args(["-filter_complex", PRIMARY_BAND_FILTER])
            .args(["-map", "[bo]", "-frames:v", "1", "-y"])
            .arg(primary)
            .args(["-map", "[po]", "-frames:v", "1", "-y"])
            .arg(layer)
            .args(["-map", "[wo]", "-frames:v", "1", "-y"])
            .arg(white);
        run_process(&mut cmd, EXTRACT_TIMEOUT, cancel)?;
        if !primary.is_file() || !layer.is_file() || !white.is_file() {
            return Err(DetectError::Failed(
                "FFmpeg تصویر ناحیهٔ زیرنویس یا لایه‌های متنی را نساخت".into(),
            ));
        }
        Ok(())
    }

    /// استخراج دسته‌ای دو فریم پایهٔ یک خوشه در یک فرایند FFmpeg.
    ///
    /// `fps=2` از لحظهٔ شروع خوشه، فریم‌های ۰ و ۰٫۵ ثانیه را با همان برش و
    /// سه لایه (اصلی/روشن/سفید) تولید می‌کند. اگر خروجی‌های مورد انتظار ساخته
    /// نشوند (مثلاً ابزار تست/FFmpeg ناقص)، به استخراج تک‌فریمی قبلی برمی‌گردد
    /// تا رفتار خطا و سازگاری تست‌ها حفظ شود.
    #[allow(clippy::too_many_arguments)]
    fn extract_cluster_band(
        &self,
        video: &Path,
        base_time: f64,
        cluster: usize,
        frame_count: usize,
        workspace: &TempWorkspace,
        cancel: &AtomicBool,
        stats: &DetectStats,
    ) -> Result<Vec<FrameImages>, DetectError> {
        stats.extraction();
        let frame_count_arg = frame_count.to_string();
        let primary_pattern = workspace.path.join(format!("c{cluster}-f%d-primary.png"));
        let layer_pattern = workspace.path.join(format!("c{cluster}-f%d-layer.png"));
        let white_pattern = workspace.path.join(format!("c{cluster}-f%d-white.png"));
        let mut cmd = Command::new(&self.ffmpeg);
        cmd.args(["-nostdin", "-hide_banner", "-loglevel", "error"])
            .args(["-ss", &format!("{base_time:.3}")])
            .arg("-i")
            .arg(video)
            .args(["-filter_complex", PRIMARY_BAND_BATCH_FILTER])
            .args([
                "-map",
                "[bo]",
                "-start_number",
                "0",
                "-frames:v",
                &frame_count_arg,
                "-y",
            ])
            .arg(&primary_pattern)
            .args([
                "-map",
                "[po]",
                "-start_number",
                "0",
                "-frames:v",
                &frame_count_arg,
                "-y",
            ])
            .arg(&layer_pattern)
            .args([
                "-map",
                "[wo]",
                "-start_number",
                "0",
                "-frames:v",
                &frame_count_arg,
                "-y",
            ])
            .arg(&white_pattern);
        match run_process(&mut cmd, EXTRACT_TIMEOUT, cancel) {
            Ok(()) => {}
            Err(DetectError::Cancelled) => return Err(DetectError::Cancelled),
            Err(_) => {}
        }
        let mut frames = Vec::with_capacity(frame_count);
        let mut all_exist = true;
        for frame in 0..frame_count {
            let stem = format!("c{cluster}-f{frame}");
            let primary = workspace.path.join(format!("{stem}-primary.png"));
            let layer = workspace.path.join(format!("{stem}-layer.png"));
            let white = workspace.path.join(format!("{stem}-white.png"));
            if primary.is_file() && layer.is_file() && white.is_file() {
                frames.push(FrameImages::from_paths(primary, layer, white));
            } else {
                all_exist = false;
                break;
            }
        }
        if all_exist && frames.len() == frame_count {
            return Ok(frames);
        }
        // سازگاری/بازیابی: استخراج تک‌فریمی هر لحظه با همان روش قبلی.
        let mut fallback_frames = Vec::with_capacity(frame_count);
        for frame in 0..frame_count {
            let time = base_time + frame as f64 * CLUSTER_FRAME_GAP;
            let stem = format!("c{cluster}-f{frame}");
            let primary = workspace.path.join(format!("{stem}-primary.png"));
            let layer = workspace.path.join(format!("{stem}-layer.png"));
            let white = workspace.path.join(format!("{stem}-white.png"));
            self.extract_primary_band(video, time, &primary, &layer, &white, cancel, stats)?;
            fallback_frames.push(FrameImages::from_paths(primary, layer, white));
        }
        Ok(fallback_frames)
    }

    /// ناحیهٔ بالای فریم برای زیرنویس‌های غیرمعمول — فقط به‌عنوان fallback.
    #[allow(clippy::too_many_arguments)]
    fn extract_top_band(
        &self,
        video: &Path,
        time: f64,
        top: &Path,
        top_layer: &Path,
        top_white: &Path,
        cancel: &AtomicBool,
        stats: &DetectStats,
    ) -> Result<(), DetectError> {
        stats.extraction();
        let mut cmd = Command::new(&self.ffmpeg);
        cmd.args(["-nostdin", "-hide_banner", "-loglevel", "error"])
            .args(["-ss", &format!("{time:.3}")])
            .arg("-i")
            .arg(video)
            .args(["-filter_complex", TOP_BAND_FILTER])
            .args(["-map", "[to]", "-frames:v", "1", "-y"])
            .arg(top)
            .args(["-map", "[po]", "-frames:v", "1", "-y"])
            .arg(top_layer)
            .args(["-map", "[wo]", "-frames:v", "1", "-y"])
            .arg(top_white);
        run_process(&mut cmd, EXTRACT_TIMEOUT, cancel)?;
        if !top.is_file() || !top_layer.is_file() || !top_white.is_file() {
            return Err(DetectError::Failed(
                "FFmpeg تصویر ناحیهٔ بالای فریم یا لایه‌های متنی را نساخت".into(),
            ));
        }
        Ok(())
    }
}

struct ClusterResult {
    samples: Vec<SampleEvidence>,
    pair: Option<(OcrCandidate, OcrCandidate)>,
}

/// تصاویر از پیش استخراج‌شدهٔ یک فریم (سه لایه + ارتفاع لازم برای ناحیه‌بندی).
struct FrameImages {
    primary: PathBuf,
    layer: PathBuf,
    white: PathBuf,
    image_height: u32,
}

impl FrameImages {
    fn from_paths(primary: PathBuf, layer: PathBuf, white: PathBuf) -> Self {
        let image_height = png_dimensions(&primary)
            .map(|(_, height)| height)
            .unwrap_or(0);
        Self {
            primary,
            layer,
            white,
            image_height,
        }
    }
}

/// اندازهٔ موج پردازش/پاراللیسم OCR: کرانه‌دار و بر اساس هسته‌های منطقی.
fn detection_wave_size() -> usize {
    std::thread::available_parallelism()
        .map(|value| value.get())
        .unwrap_or(2)
        .clamp(1, MAX_OCR_WORKERS)
}

/// ترتیب پیمایش خوشه‌ها: مرحلهٔ اول همهٔ شاخص‌های زوج را می‌پیماید تا با هشت
/// نمونه کل طول ویدیو پوشش داده شود؛ مراحل بعدی شکاف‌های فرد را پر می‌کنند.
fn sampling_stages() -> Vec<Vec<usize>> {
    let mut first = Vec::with_capacity(CLUSTERS_PER_STAGE);
    let mut rest = Vec::new();
    for cluster in 0..SAMPLE_CLUSTERS {
        if cluster.is_multiple_of(2) {
            first.push(cluster);
        } else {
            rest.push(cluster);
        }
    }
    let mut stages = vec![first];
    for chunk in rest.chunks(FOLLOWUP_CLUSTERS_PER_STAGE) {
        stages.push(chunk.to_vec());
    }
    stages
}

fn consider_candidate(
    best: &mut Option<OcrCandidate>,
    mut candidate: OcrCandidate,
    image_height: u32,
) {
    if candidate.band != Band::Top {
        assign_band(&mut candidate, image_height);
    }
    if best
        .as_ref()
        .map(|current| candidate_score(&candidate) > candidate_score(current))
        .unwrap_or(true)
    {
        *best = Some(candidate);
    }
}

fn consider_top_candidate(best: &mut Option<OcrCandidate>, mut candidate: OcrCandidate) {
    candidate.band = Band::Top;
    if best
        .as_ref()
        .map(|current| candidate_score(&candidate) > candidate_score(current))
        .unwrap_or(true)
    {
        *best = Some(candidate);
    }
}

/// تعیین ناحیهٔ خط در برش واحد ۳۸٪ تا ۱۰۰٪. مرز پایین/میانی همان ۶۸٪ فریم
/// کامل است؛ بدون این نگاشت، خطوط میانی و پایین در یک ناحیه اشتباه می‌شدند.
fn assign_band(candidate: &mut OcrCandidate, image_height: u32) {
    if image_height == 0 {
        candidate.band = Band::Bottom;
        return;
    }
    let boundary =
        image_height as f64 * ((BOTTOM_BAND_START - PRIMARY_BAND_TOP) / PRIMARY_BAND_HEIGHT);
    let center = candidate.top as f64 + candidate.height as f64 / 2.0;
    candidate.band = if center >= boundary {
        Band::Bottom
    } else {
        Band::Middle
    };
}

/// ابعاد PNG از هدر IHDR — بدون وابستگی تصویری؛ برای نگاشت ناحیه کافی است.
fn png_dimensions(path: &Path) -> Option<(u32, u32)> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut header = [0u8; 24];
    file.read_exact(&mut header).ok()?;
    if &header[..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let width = u32::from_be_bytes(header[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(header[20..24].try_into().ok()?);
    Some((width, height))
}

fn attach_diagnostics(
    mut evidence: HardSubEvidence,
    stats: &DetectStats,
    started: Instant,
    clusters_sampled: usize,
) -> HardSubEvidence {
    evidence.clusters_sampled = clusters_sampled;
    evidence.ocr_invocations = stats.ocr_count();
    evidence.extraction_invocations = stats.extraction_count();
    evidence.duration_ms = started.elapsed().as_millis() as u64;
    evidence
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

/// همان قاعدهٔ هندسیِ جفت، روی شواهد سبک‌ترِ نمونه (بدون متن).
fn sample_geometry_similar(a: &SampleEvidence, b: &SampleEvidence) -> bool {
    if a.band != b.band {
        return false;
    }
    let top_diff = (a.top as i64 - b.top as i64).abs();
    let height_ratio = a.height as f64 / b.height.max(1) as f64;
    top_diff <= 34 && (0.5..=2.0).contains(&height_ratio)
}

/// نشانهٔ قابل‌اعتماد نام فایل برای هاردساب: `HardSub` / `Hardsubbed`
/// (با جداکننده‌های رایج). برچسب‌هایی مثل `Farsi.Sub` یا `SoftSub` به‌تنهایی
/// نشانهٔ هاردساب نیستند و هرگز نباید OCR را رد کنند.
pub fn filename_indicates_hardsub(file_name: &str) -> bool {
    let stem = Path::new(file_name)
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or(file_name);
    let normalized: String = stem
        .to_lowercase()
        .chars()
        .map(|ch| if ch.is_alphanumeric() { ch } else { ' ' })
        .collect();
    let tokens: Vec<&str> = normalized.split_whitespace().collect();
    for (index, token) in tokens.iter().enumerate() {
        if matches!(*token, "hardsub" | "hardsubbed" | "hardsubs") {
            // «بدون هاردساب» / «not hardsub» نشانهٔ مثبت نیست.
            if index > 0 && matches!(tokens[index - 1], "no" | "not" | "non") {
                continue;
            }
            return true;
        }
        if *token == "hard"
            && tokens
                .get(index + 1)
                .is_some_and(|next| matches!(*next, "sub" | "subbed" | "subs"))
        {
            return true;
        }
    }
    false
}

/// سازگاری متنی دو کاندیدای یک خوشه — تنها هندسهٔ نزدیک کافی نیست.
fn pair_texts_compatible(a: &str, b: &str) -> bool {
    let left = normalize_text(a);
    let right = normalize_text(b);
    if left.is_empty() || right.is_empty() {
        return false;
    }
    text_similarity(&left, &right) >= MIN_TEXT_SIMILARITY
}

/// انجام OCR نسخهٔ اصلی (رنگی/کم‌کنتراست) روی یک فریم:
/// - کاندید ضعیف (< آستانهٔ خط) داریم → بله؛
/// - بدون کاندید، فقط اگر یکی از لایه‌ها متن فارسی خام دیده یا این خوشه
///   بودجهٔ fallback دارد (برای پوشش زیرنویس‌های رنگی روی خوشه‌های محدود).
fn original_ocr_needed(
    best: Option<&OcrCandidate>,
    layer_saw_persian: bool,
    white_saw_persian: bool,
    allow_fallback: bool,
) -> bool {
    match best {
        Some(candidate) => candidate.confidence < MIN_LINE_CONFIDENCE,
        None => layer_saw_persian || white_saw_persian || allow_fallback,
    }
}

/// OCR جایگزین (PSM 7 / ناحیهٔ بالا) فقط روی فریم‌های دارای بودجهٔ fallback،
/// در نبود کاندید، و فقط وقتی دست‌کم یک لایه متن فارسی خام دیده باشد. این
/// شرط از هدر رفتن OCR روی فریم‌های تمیز بی‌نشانه جلوگیری می‌کند.
fn should_try_signal_fallback(
    allow_fallback: bool,
    best_is_none: bool,
    saw_persian_signal: bool,
) -> bool {
    allow_fallback && best_is_none && saw_persian_signal
}

/// فریم سوم (۱ ثانیه بعد) فقط در مرحلهٔ اول و وقتی دو فریم اول کاندیدی
/// نداشته‌اند یا جفت پایدار ساخته‌اند لازم نیست. اگر هیچ‌کدام از دو فریم اول
/// کاندید نداده باشند، فریم سوم به‌تنهایی نمی‌تواند جفت بسازد.
fn should_sample_extra_frame(
    include_extra_frame: bool,
    pair_found: bool,
    candidates: &[Option<OcrCandidate>],
) -> bool {
    include_extra_frame && !pair_found && candidates.iter().any(|candidate| candidate.is_some())
}

/// توقف تمیزها پس از پوشش دوازده خوشه (مرحلهٔ ۰ + مرحلهٔ ۱) و فقط وقتی هیچ
/// فریم دارای کاندید فارسی نبوده است. توقف پس از هشت خوشهٔ زوج حذف شد چون
/// ویدیوهایی مثل Summer Time Render 05 ممکن است شواهدشان فقط در خوشه‌های
/// فرد نخست باشند.
fn should_exit_clean_after_stage(stage: usize, frames_with_persian: usize) -> bool {
    stage == 1 && frames_with_persian == 0
}

/// بهترین جفت پایدار در یک خوشه — هر دو کاندیدا هم‌ناحیه، با هندسهٔ نزدیک و متن سازگار.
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
            // دو فریم یک خوشه فقط وقتی «جفت پایدار» هستند که هندسهٔ نزدیک
            // **و** متن هم‌خوان داشته باشند. دو متن متفاوت در ناحیهٔ میانی
            // می‌توانند نوشتهٔ صحنه یا نویز OCR باشند، نه یک زیرنویس ثابت.
            if !pair_texts_compatible(&a.text, &b.text) {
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
    // یک خوشه وقتی تأییدشده است که یا دو کاندید هم‌هندسه داشته باشد، یا یک
    // خط قوی در هندسهٔ زیرنویس. خوشه‌های تأییدشده از خود نمونه‌ها شمرده
    // می‌شوند تا با نمونه‌گیری تک‌فریمیِ لایهٔ سفید هم سازگار باشند.
    let mut confirmed_cluster_ids: BTreeSet<usize> = BTreeSet::new();
    for (index, sample) in samples.iter().enumerate() {
        if let Some(raw_text) = sample.text.as_deref() {
            let text = normalize_text(raw_text);
            if standalone_dialogue_evidence(sample, &text) {
                confirmed_cluster_ids.insert(sample.cluster);
                continue;
            }
        }
        if sample.text.is_some()
            && samples[index + 1..].iter().any(|other| {
                other.cluster == sample.cluster
                    && sample_geometry_similar(sample, other)
                    && sample.band.is_some()
                    && matches!(
                        (sample.text.as_deref(), other.text.as_deref()),
                        (Some(a), Some(b)) if pair_texts_compatible(a, b)
                    )
            })
        {
            confirmed_cluster_ids.insert(sample.cluster);
        }
    }
    let confirmed_clusters = confirmed_cluster_ids.len();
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
    // - متن یک‌فریمیِ قوی در ناحیه و هندسهٔ زیرنویس (دیالوگ کوتاه که فقط در
    //   یک فریم نمونه دیده شده). نویز صحنه معمولاً confidence/عرض/ارتفاع
    //   زیرنویس را با هم ندارد و بدون جفت هندسی و چند خوشه تأیید نمی‌شود.
    // تابلوهای ثابت همچنان فقط یک متن یکسان می‌سازند و رد می‌شوند.
    let sample_texts: Vec<String> = samples
        .iter()
        .filter_map(|sample| sample.text.as_deref())
        .map(normalize_text)
        .filter(|text| !text.is_empty())
        .collect();
    let mut selected_texts: Vec<String> = Vec::new();
    for pair in cluster_best.iter().flatten() {
        if !pair_texts_compatible(&pair.0.text, &pair.1.text) {
            continue;
        }
        selected_texts.push(normalize_text(&pair.0.text));
        selected_texts.push(normalize_text(&pair.1.text));
    }
    for (index, sample) in samples.iter().enumerate() {
        let Some(raw_text) = sample.text.as_deref() else {
            continue;
        };
        let text = normalize_text(raw_text);
        if text.is_empty() {
            continue;
        }
        let repeated = sample_texts.iter().enumerate().any(|(other, candidate)| {
            other != index && text_similarity(&text, candidate) >= MIN_TEXT_SIMILARITY
        });
        if repeated || standalone_dialogue_evidence(sample, &text) {
            selected_texts.push(text);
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
            "متن فارسی پایدار در {clusters_with_text} خوشهٔ نمونه‌گیری‌شده و {distinct_texts} متن متفاوت دیده شد"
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
        clusters_sampled: 0,
        ocr_invocations: 0,
        extraction_invocations: 0,
        duration_ms: 0,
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

/// شاهد یک‌فریمی وقتی به تنوع متن اضافه می‌شود که هندسه و اطمینانش در محدودهٔ
/// زیرنویس واقعی باشد. دیالوگ‌های کوتاه ممکن است فقط در یک فریم نمونه دیده
/// شوند؛ رد کردن آن‌ها باعث false negative می‌شد. در عوض نویز بافت صحنه
/// معمولاً confidence پایین، عرض کم یا ارتفاع غیرزیرنویسی دارد.
fn standalone_dialogue_evidence(sample: &SampleEvidence, text: &str) -> bool {
    if sample.band != Some(Band::Bottom) {
        return false;
    }
    if sample.confidence < MIN_LINE_CONFIDENCE
        || sample.width < 200
        || !(20..=130).contains(&sample.height)
    {
        return false;
    }
    let persian = text.chars().filter(|c| is_persian_letter(*c)).count();
    let words = text
        .split_whitespace()
        .filter(|word| word.chars().any(is_persian_letter))
        .count();
    persian >= MIN_WEAK_PERSIAN_LETTERS && words >= MIN_PERSIAN_WORDS
}

#[cfg(test)]
fn best_candidate(tsv: &str) -> Option<OcrCandidate> {
    best_candidate_from_lines(&parse_tsv(tsv))
}

fn best_candidate_from_lines(lines: &[LineBox]) -> Option<OcrCandidate> {
    let mut best: Option<OcrCandidate> = None;
    for line in lines {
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
    // خطوطی که آشکارا خطِ غیرفارسی (ژاپنی/چینی/کره‌ای/سیریلیک/عبری/دواناگری)
    // دارند حتی اگر مدل fas چند حرف عربی-مانند تولید کرده باشد پذیرفته نمی‌شوند.
    if text.chars().any(is_foreign_script_letter) {
        return false;
    }
    let persian = text.chars().filter(|c| is_persian_letter(*c)).count();
    // نسبت فارسی باید در برابر همهٔ حروف غیرفارسی سنجیده شود، نه فقط ASCII.
    // این کار نویز مدل روی تیتراژ ژاپنی/انگلیسی را سخت‌گیرانه‌تر رد می‌کند.
    let other_letters = text
        .chars()
        .filter(|c| c.is_alphabetic() && !is_persian_letter(*c))
        .count();
    if persian < MIN_PERSIAN_LETTERS {
        return false;
    }
    let total = persian + other_letters;
    if total == 0 || persian as f64 / (total as f64) < MIN_PERSIAN_RATIO {
        return false;
    }
    let non_space = text.chars().filter(|c| !c.is_whitespace()).count();
    if non_space == 0 || persian as f64 / (non_space as f64) < MIN_PERSIAN_CHAR_RATIO {
        return false;
    }
    let meaningful_persian_words = text
        .split_whitespace()
        .filter(|word| {
            word.chars().filter(|c| is_persian_letter(*c)).count()
                >= MIN_MEANINGFUL_PERSIAN_WORD_LETTERS
        })
        .count();
    if meaningful_persian_words == 0 {
        return false;
    }
    let persian_words = text
        .split_whitespace()
        .filter(|word| word.chars().any(is_persian_letter))
        .count();
    if persian_words < MIN_PERSIAN_WORDS {
        return false;
    }
    if persian as f64 / (persian_words as f64) < MIN_PERSIAN_WORD_AVERAGE_LETTERS {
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

/// حروفِ خطوطی که هرگز در زیرنویس فارسیِ معتبر به‌صورت انبوه دیده نمی‌شوند.
/// وجود حتی یک حرف از این مجموعه یعنی OCR متن دیگری را با مدل فارسی
/// اشتباه خوانده است؛ نتیجه باید رد شود، نه این‌که با چند حرف فارسی جعلی
/// به هاردساب تبدیل شود.
fn is_foreign_script_letter(c: char) -> bool {
    matches!(
        c as u32,
        0x0370..=0x03FF // Greek
            | 0x0400..=0x052F // Cyrillic
            | 0x0590..=0x05FF // Hebrew
            | 0x0900..=0x0DFF // Indic scripts
            | 0x0E00..=0x0EFF // Thai/Lao
            | 0x1100..=0x11FF // Hangul Jamo
            | 0x3040..=0x30FF // Hiragana/Katakana
            | 0x3400..=0x4DBF // CJK Extension A
            | 0x4E00..=0x9FFF // CJK Unified
            | 0xAC00..=0xD7AF // Hangul syllables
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
    fn confident_negative_requires_full_clean_coverage_without_persian_text() {
        let empty_sample = SampleEvidence {
            cluster: 0,
            frame: 0,
            text: None,
            confidence: 0.0,
            top: 0,
            height: 0,
            width: 0,
            band: None,
            error: None,
        };
        let base = HardSubEvidence {
            confirmed: false,
            frames_sampled: 24,
            frames_with_persian: 0,
            confirmed_clusters: 0,
            clusters_with_text: 0,
            distinct_texts: 0,
            best_confidence: 0.0,
            clusters_sampled: MIN_CONFIDENT_NEGATIVE_CLUSTERS,
            ocr_invocations: 41,
            extraction_invocations: 12,
            duration_ms: 10,
            reason: "شاهد پایدار کافی نبود".into(),
            samples: vec![empty_sample],
        };
        assert!(base.is_confident_negative());

        let mut partial = base.clone();
        partial.clusters_sampled = MIN_CONFIDENT_NEGATIVE_CLUSTERS - 1;
        assert!(!partial.is_confident_negative());

        let mut errored = base.clone();
        errored.samples[0].error = Some("timeout".into());
        assert!(!errored.is_confident_negative());

        let mut noisy = base.clone();
        noisy.frames_with_persian = 1;
        assert!(!noisy.is_confident_negative());

        let mut positive = base.clone();
        positive.confirmed = true;
        assert!(!positive.is_confident_negative());

        let mut no_samples = base;
        no_samples.samples.clear();
        assert!(!no_samples.is_confident_negative());
    }

    #[test]
    fn clean_zero_signal_frames_skip_expensive_fallback_ocr() {
        let weak = candidate("خط ضعیف", 40.0, 100);
        let strong = candidate("خط قوی", 80.0, 100);
        // نسخهٔ اصلی روی خوشه‌های fallback حتی بدون نشانه آزمایش می‌شود
        // (پوشش زیرنویس رنگی/کم‌کنتراست)، اما روی فریم‌های عادی بی‌نشانه نه.
        assert!(original_ocr_needed(None, false, false, true));
        assert!(!original_ocr_needed(None, false, false, false));
        assert!(original_ocr_needed(Some(&weak), false, false, false));
        assert!(!original_ocr_needed(Some(&strong), true, true, true));
        // OCR جایگزین/ناحیهٔ بالا فقط با نشانهٔ متن فارسی خام و نبود کاندید.
        assert!(!should_try_signal_fallback(true, true, false));
        assert!(should_try_signal_fallback(true, true, true));
        assert!(!should_try_signal_fallback(false, true, true));
        assert!(!should_try_signal_fallback(true, false, true));
    }

    #[test]
    fn extra_frame_requires_candidate_and_missing_pair() {
        let some = Some(candidate("خط پایدار", 80.0, 100));
        assert!(should_sample_extra_frame(
            true,
            false,
            &[None, some.clone()]
        ));
        assert!(!should_sample_extra_frame(
            true,
            true,
            &[some.clone(), some.clone()]
        ));
        assert!(!should_sample_extra_frame(false, false, &[some]));
        assert!(!should_sample_extra_frame(true, false, &[None, None]));
    }

    #[test]
    fn clean_early_exit_covers_twelve_clusters_including_first_odd_stage() {
        assert!(!should_exit_clean_after_stage(0, 0));
        assert!(should_exit_clean_after_stage(1, 0));
        assert!(!should_exit_clean_after_stage(1, 1));
        assert!(!should_exit_clean_after_stage(2, 0));
        let stages = sampling_stages();
        assert_eq!(stages[0].len() + stages[1].len(), 12);
        assert!(stages[1].contains(&3) && stages[1].contains(&5) && stages[1].contains(&7));
    }

    #[test]
    fn early_wave_confirmation_is_monotonic_under_more_samples() {
        let early_samples = vec![
            sample(0, 0, "این یک زیرنویس فارسی است", 80.0, 10),
            sample(0, 1, "این یک زیرنویس فارسی است", 81.0, 11),
            sample(4, 0, "جملهٔ دوم کاملاً متفاوت است", 82.0, 10),
            sample(4, 1, "جملهٔ دوم کاملاً متفاوت است", 83.0, 11),
        ];
        let pairs = vec![
            Some((
                candidate("این یک زیرنویس فارسی است", 80.0, 10),
                candidate("این یک زیرنویس فارسی است", 81.0, 11),
            )),
            Some((
                candidate("جملهٔ دوم کاملاً متفاوت است", 82.0, 10),
                candidate("جملهٔ دوم کاملاً متفاوت است", 83.0, 11),
            )),
        ];
        let early = evaluate(&early_samples, &pairs);
        assert!(early.confirmed, "{early:?}");
        let mut more_samples = early_samples;
        more_samples.push(scene_sample(
            7,
            0,
            "۰ ۳ تقو سس an ۱",
            73.6,
            120,
            24,
            1125,
            Band::Middle,
        ));
        let mut more_pairs = pairs;
        more_pairs.push(None);
        let full = evaluate(&more_samples, &more_pairs);
        assert!(full.confirmed, "{full:?}");
        assert!(full.confirmed_clusters >= early.confirmed_clusters);
        assert!(full.distinct_texts >= early.distinct_texts);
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
    fn accepts_legitimate_short_persian_lines() {
        // گارد میانگین حروف نباید زیرنویس‌های کوتاهِ واقعی را رد کند.
        for text in ["برو بیا", "چی شده", "آره باشه", "یه کار"] {
            let line = LineBox {
                top: 80,
                height: 42,
                width: 600,
                conf_sum: 80.0,
                conf_count: 1,
                max_confidence: 80.0,
                text: text.into(),
            };
            assert!(line_looks_like_subtitle(text, &line), "{text}");
        }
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
    fn strong_single_frame_dialogue_is_distinct_evidence() {
        // ویدیوی واقعی هاردساب: دیالوگ‌های کوتاه فقط در یک فریم نمونه دیده
        // می‌شوند. اگر فقط متن‌های تکراری شمرده شوند، HardSub واقعی رد می‌شود.
        let mut standalone = sample(6, 0, "جای بان رزوی کارت رم رونت دم ی", 74.2, 256);
        standalone.height = 119;
        standalone.width = 1194;
        let samples = vec![
            sample(2, 0, "این بود که روزهای آخر هم تمام شد", 74.6, 352),
            sample(2, 1, "این بود که روزهای آخر هم تمام شد", 74.0, 352),
            standalone,
        ];
        let clusters = vec![
            Some((
                candidate("این بود که روزهای آخر هم تمام شد", 74.6, 352),
                candidate("این بود که روزهای آخر هم تمام شد", 74.0, 352),
            )),
            None,
        ];
        let evidence = evaluate(&samples, &clusters);
        assert!(evidence.confirmed, "{}", evidence.reason);
        assert!(evidence.distinct_texts >= 2);
    }

    #[test]
    fn weak_single_frame_scene_text_is_not_distinct_evidence() {
        // متن پراکندهٔ صحنه با confidence/عرض کم نباید متن دوم بسازد.
        let mut noise = sample(6, 0, "چ وج ردو", 43.0, 256);
        noise.height = 45;
        noise.width = 120;
        let samples = vec![
            sample(2, 0, "این بود که روزهای آخر هم تمام شد", 74.6, 352),
            sample(2, 1, "این بود که روزهای آخر هم تمام شد", 74.0, 352),
            noise,
        ];
        let clusters = vec![
            Some((
                candidate("این بود که روزهای آخر هم تمام شد", 74.6, 352),
                candidate("این بود که روزهای آخر هم تمام شد", 74.0, 352),
            )),
            None,
        ];
        let evidence = evaluate(&samples, &clusters);
        assert!(!evidence.confirmed);
        assert_eq!(evidence.distinct_texts, 1, "{}", evidence.reason);
        assert!(evidence.reason.contains("یکسان"));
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
        eprintln!("{evidence:?}");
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

    #[cfg(windows)]
    #[test]
    fn real_tesseract_reads_preprocessed_yellow_fixture() {
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let engine = OcrEngine::new(
            manifest
                .join("resources")
                .join("tools")
                .join("tesseract")
                .join("tesseract.exe"),
        )
        .expect("bundled tesseract");
        // این فایل دقیقاً خروجی لایهٔ متنی فیلتر FFmpeg است: متن سیاه روی
        // زمینهٔ سفید. زیرنویس زردِ روی زمینهٔ تیره با OCR اصلی خوانده
        // نمی‌شد؛ این رگرسیون همان مسیر واقعی را تثبیت می‌کند.
        let image = manifest
            .join("tests")
            .join("fixtures")
            .join("hardsub")
            .join("persian_yellow_layer.png");
        let out = std::env::temp_dir().join(format!(
            "subsync-ocr-layer-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let candidate = engine
            .read_image(&image, &out, &AtomicBool::new(false))
            .expect("OCR must run")
            .expect("preprocessed yellow subtitle must be recognized");
        assert!(candidate.text.contains("زیرنویس"), "{}", candidate.text);
        assert!(candidate.text.contains("فارسی"), "{}", candidate.text);
        assert!(candidate.confidence >= MIN_LINE_CONFIDENCE);
        let _ = std::fs::remove_file(out.with_extension("tsv"));
    }

    #[test]
    fn sampling_stages_cover_full_duration_before_followups() {
        let stages = sampling_stages();
        assert_eq!(stages[0], vec![0, 2, 4, 6, 8, 10, 12, 14]);
        assert_eq!(stages[0].len(), CLUSTERS_PER_STAGE);
        let all: Vec<usize> = stages.iter().flatten().copied().collect();
        assert_eq!(all.len(), SAMPLE_CLUSTERS);
        let mut sorted = all;
        sorted.sort_unstable();
        assert_eq!(sorted, (0..SAMPLE_CLUSTERS).collect::<Vec<_>>());
        // مرحلهٔ اول باید هر دو سر ویدیو را ببیند، نه فقط نیمهٔ اول.
        assert!(stages[0].contains(&0));
        assert!(stages[0].contains(&(SAMPLE_CLUSTERS - 2)));
    }

    #[test]
    fn maps_combined_crop_lines_to_middle_and_bottom_bands() {
        let mut middle = candidate("خط میانی", 80.0, 80);
        middle.height = 40;
        assign_band(&mut middle, 446);
        assert_eq!(middle.band, Band::Middle);

        let mut bottom = candidate("خط پایین", 80.0, 350);
        bottom.height = 40;
        assign_band(&mut bottom, 446);
        assert_eq!(bottom.band, Band::Bottom);
    }

    #[test]
    fn png_dimensions_reads_yellow_fixture_pair() {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join("hardsub");
        let raw = png_dimensions(&base.join("persian_yellow.png")).expect("raw PNG header");
        let layer =
            png_dimensions(&base.join("persian_yellow_layer.png")).expect("layer PNG header");
        assert_eq!(raw, layer);
        assert_eq!(raw.0, 960);
        assert!(raw.1 > 0);
    }

    #[test]
    fn rejects_fragmented_scene_noise_with_latin_mix() {
        // خروجی واقعی OCR روی بافت صحنه: چند حرف فارسی پراکنده میان نویز
        // لاتین/رقم. میانگین حروف هر واژهٔ فارسی بسیار پایین است.
        let text = "Rl B = 9 چ وج ردو";
        let line = LineBox {
            top: 80,
            height: 42,
            width: 600,
            conf_sum: 80.0,
            conf_count: 1,
            max_confidence: 80.0,
            text: text.into(),
        };
        assert!(!line_looks_like_subtitle(text, &line), "{text}");
    }

    #[test]
    fn rejects_punctuation_heavy_scene_noise() {
        let text = "~ ۰(۰۰(ص(«سس سس .۳۳ سس ۳";
        let line = LineBox {
            top: 80,
            height: 42,
            width: 600,
            conf_sum: 80.0,
            conf_count: 1,
            max_confidence: 80.0,
            text: text.into(),
        };
        assert!(!line_looks_like_subtitle(text, &line), "{text}");
    }

    #[test]
    fn rejects_foreign_script_mixed_into_persian_ocr_noise() {
        let text = "این متن فارسی است こんにちは";
        let line = LineBox {
            top: 80,
            height: 42,
            width: 600,
            conf_sum: 90.0,
            conf_count: 1,
            max_confidence: 90.0,
            text: text.into(),
        };
        assert!(!line_looks_like_subtitle(text, &line));
    }

    #[allow(clippy::too_many_arguments)]
    fn scene_sample(
        cluster: usize,
        frame: usize,
        text: &str,
        confidence: f64,
        top: u32,
        height: u32,
        width: u32,
        band: Band,
    ) -> SampleEvidence {
        SampleEvidence {
            cluster,
            frame,
            text: Some(text.into()),
            confidence,
            top,
            height,
            width,
            band: Some(band),
            error: None,
        }
    }

    /// رگرسیون واقعی Kanata no Astra S01E07: دو فریم نویز صحنه در ناحیهٔ میانی
    /// هندسهٔ نزدیک داشتند اما متن‌شان کاملاً متفاوت بود؛ جفت‌گیری صرفاً هندسی
    /// آن‌ها را «جفت پایدار» می‌شمرد و همراه سه خوشهٔ نویز، مثبت کاذب می‌ساخت.
    #[test]
    fn filename_hardsub_hint_requires_reliable_tokens() {
        for name in [
            "Fight.Club.1999.1080p.HardSub.ZarFilm.mp4",
            "The.Prestige.2006.Hardsubbed.mkv",
            "Show.S01E01.Hard.Sub.1080p.mkv",
            "[Group] Show - 01 [Hardsub].mkv",
            "Movie_HARDSUB_720p.mp4",
        ] {
            assert!(filename_indicates_hardsub(name), "{name}");
        }
        for name in [
            "Show.S01E01.1080p.WEB-DL.Farsi.Sub.Film2Media.mkv",
            "Show.S01E02.SoftSub.mkv",
            "Hardware.Subs.Show.mkv",
            "Not.HardSub.Fake.mkv",
            "Episode.mkv",
        ] {
            assert!(!filename_indicates_hardsub(name), "{name}");
        }
    }

    #[test]
    fn rejects_kanata_e07_scene_noise_false_positive() {
        let middle_a = OcrCandidate {
            text: "تا = سروس 1 مه".into(),
            confidence: 36.0,
            top: 98,
            height: 33,
            width: 786,
            band: Band::Middle,
        };
        let middle_b = OcrCandidate {
            text: "0 ۳ تقو سس an ۱".into(),
            confidence: 73.6203672,
            top: 120,
            height: 24,
            width: 1125,
            band: Band::Middle,
        };
        assert!(geometry_similar(&middle_a, &middle_b));
        assert!(
            best_pair(&[Some(middle_a.clone()), Some(middle_b.clone())]).is_none(),
            "جفت‌گیری نباید فقط با هندسهٔ نزدیک انجام شود"
        );
        let stable_a = candidate("این یک زیرنویس است", 80.0, 10);
        let stable_b = candidate("این یک زیرنویس است", 81.0, 11);
        assert!(best_pair(&[Some(stable_a), Some(stable_b)]).is_some());

        let samples = vec![
            scene_sample(6, 2, "a هل ۳ بلج ۲", 59.8291504, 48, 87, 560, Band::Middle),
            scene_sample(
                11,
                0,
                "تا = سروس 1 مه",
                35.998444,
                98,
                33,
                786,
                Band::Middle,
            ),
            scene_sample(
                11,
                1,
                "0 ۳ تقو سس an ۱",
                73.6203672,
                120,
                24,
                1125,
                Band::Middle,
            ),
            scene_sample(
                15,
                1,
                "7 ۱( جر ( برع",
                68.7876952,
                341,
                18,
                163,
                Band::Bottom,
            ),
        ];
        // حتی اگر یک جفت ناسازگار از لایهٔ قدیمی به evaluate برسد، نباید
        // به‌عنوان متن پایدار شمرده شود.
        let stale_pair = vec![Some((middle_a, middle_b))];
        let evidence = evaluate(&samples, &stale_pair);
        assert!(!evidence.confirmed, "{evidence:?}");
        assert_eq!(evidence.confirmed_clusters, 0);
        assert_eq!(evidence.distinct_texts, 0);
        assert_eq!(evidence.frames_with_persian, 4);
        assert_eq!(evidence.clusters_with_text, 3);
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "real-world batch: SUBSYNC_HARDSUB_VIDEOS (؛-جدا)، SUBSYNC_FFMPEG، SUBSYNC_FFPROBE لازم است"]
    fn real_detector_confirms_persian_batch() {
        let raw = std::env::var("SUBSYNC_HARDSUB_VIDEOS").expect("video paths");
        let ffmpeg = PathBuf::from(std::env::var("SUBSYNC_FFMPEG").expect("ffmpeg path"));
        let ffprobe = PathBuf::from(std::env::var("SUBSYNC_FFPROBE").expect("ffprobe path"));
        let tesseract = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join("tools")
            .join("tesseract")
            .join("tesseract.exe");
        let detector = Detector::new(ffmpeg, ffprobe, tesseract).expect("detector");
        for video in raw
            .split(';')
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            let started = Instant::now();
            let evidence = detector
                .detect(Path::new(video), &AtomicBool::new(false))
                .unwrap_or_else(|error| panic!("{video}: {error:?}"));
            eprintln!(
                "{}: confirmed={} provenance=ocr duration_ms={} ocr={} frames={} clusters={} reason={}",
                Path::new(video)
                    .file_name()
                    .map(|value| value.to_string_lossy())
                    .unwrap_or_default(),
                evidence.confirmed,
                started.elapsed().as_millis(),
                evidence.ocr_invocations,
                evidence.frames_sampled,
                evidence.clusters_sampled,
                evidence.reason,
            );
            assert!(evidence.confirmed, "{video}: {evidence:?}");
        }
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "real-world negative: SUBSYNC_HARDSUB_CLEAN_VIDEO، SUBSYNC_FFMPEG، SUBSYNC_FFPROBE لازم است"]
    fn real_detector_rejects_clean_video() {
        let video = std::env::var("SUBSYNC_HARDSUB_CLEAN_VIDEO").expect("clean video path");
        let ffmpeg = PathBuf::from(std::env::var("SUBSYNC_FFMPEG").expect("ffmpeg path"));
        let ffprobe = PathBuf::from(std::env::var("SUBSYNC_FFPROBE").expect("ffprobe path"));
        let tesseract = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join("tools")
            .join("tesseract")
            .join("tesseract.exe");
        let detector = Detector::new(ffmpeg, ffprobe, tesseract).expect("detector");
        let started = Instant::now();
        let evidence = detector
            .detect(Path::new(&video), &AtomicBool::new(false))
            .expect("detection");
        eprintln!(
            "clean: confirmed={} duration_ms={} ocr={} frames={} clusters={} reason={}",
            evidence.confirmed,
            started.elapsed().as_millis(),
            evidence.ocr_invocations,
            evidence.frames_sampled,
            evidence.clusters_sampled,
            evidence.reason,
        );
        assert!(!evidence.confirmed, "{evidence:?}");
    }
}
