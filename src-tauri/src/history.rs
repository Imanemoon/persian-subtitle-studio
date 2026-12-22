//! تاریخچهٔ پردازش ماندگار — کاملاً مستقل از Tauri و pipeline.
//!
//! قراردادها (هم‌سو با `pipeline/report.rs` و `settings`):
//! - مقصد: `<data_dir>/history/history.json` — زیر دادهٔ ماندگار ProgramData
//!   (جان‌سالم از uninstall)؛ پوشه تنبل در writer ساخته می‌شود.
//! - نوشتن اتمیک (tmp + rename): یا فایل قدیمی سالم است یا فایل جدید کامل —
//!   هیچ رکورد ناقصی روی دیسک نمی‌نشیند؛ وقفهٔ برنامه در هر نقطه خرابی نمی‌سازد.
//! - فایل خراب → بکاپ `<name>.corrupt-<token>` + شروع از صفر (الگوی settings)
//!   — تاریخچه هرگز اجرای پردازش را نمی‌شکند؛ فقط گزارش است.
//! - سقف entries: قدیمی‌ها حذف می‌شوند تا فایل بی‌نهایت رشد نکند.
//! - هیچ secret ای (کلید API و مانند آن) در این رکوردها جایی ندارد — فقط
//!   مسیرها/وضعیت‌ها/دلایل، همان قرارداد گزارش batch.
//!
//! مبنای تطبیق «قبلاً پردازش‌شده»: مسیر کامل (بی‌حس به بزرگی/کوچکی حروف
//! ویندوز) + حجم یکسان هر دو سمت؛ حجم نامعلوم هر طرف → تطبیق مسیرمحور با
//! پرچم صادقانه (`size_verified=false`)؛ حجم متفاوت → تطبیق رد (فایل
//! جایگزین شده است). هیچ content hashing ای در این فاز نیست — عمداً.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};

/// نسخهٔ schema فایل تاریخچه — برای مهاجرت آینده.
pub const HISTORY_SCHEMA_VERSION: u32 = 1;

/// سقف رکوردها — قدیمی‌ترین‌ها حذف می‌شوند؛ فایل چند صد KiB از این بیشتر نمی‌شود.
pub const MAX_HISTORY_ENTRIES: usize = 1000;

/// وضعیت نهایی یک آیتم پردازش‌شده — نگاشت صادقانه از `ItemOutcome`
/// (هر kind نتیجهٔ واقعی بک‌اند است؛ هیچ طبقه‌بندی ساختگی وجود ندارد).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HistoryStatus {
    /// سینک/جانمایی موفق (Synced/SoftSubbed/AlreadySynced/Hardsubbed)
    Success,
    /// سیاست خودکار مطمئن نبود — نیازمند بررسی کاربر
    NeedsReview,
    /// شکست پردازش — تنها وضعیتِ واجد شرایط retry
    Failed,
    /// فایل تعارض حفظ شد (اصلی دست‌نخورده)
    Conflict,
    /// کیفیت هم‌ترازی پایین — ورودی دست‌نخورده ماند
    Unchanged,
    /// توسط کاربر لغو شد
    Cancelled,
    /// پرش (بی‌نیاز از پردازش — مثلاً هاردساب‌دار)
    Skipped,
}

/// یک رکورد تاریخچهٔ ماندگار — برای retry و هشدار «قبلاً پردازش‌شده».
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    /// شناسهٔ یکتای رکورد — هدف retry و لینک زنجیرهٔ تلاش دوباره
    pub id: String,
    pub run_id: String,
    /// اگر این رکورد حاصل «تلاش دوباره» است — شناسهٔ رکورد اجرای اصلی
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_of: Option<String>,
    pub video_path: String,
    pub video_file_name: String,
    /// شروع run (epoch ms) — از زمان پایان منهای مدت run؛ تقریب میلی‌ثانیه‌ای
    pub started_at_ms: u64,
    pub completed_at_ms: u64,
    pub duration_ms: u64,
    pub status: HistoryStatus,
    /// دلیل صادقانه — برای NeedsReview/Failed/Unchanged/Skipped/Conflict
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// خروجی جانمایی‌شده — فقط برای موفق‌ها
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset_seconds: Option<f64>,
    /// شاهد هاردساب: ocr / group / filename
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hardsub_provenance: Option<String>,
    /// روش سینکِ برنده (شفافیت حلقهٔ تنظیم دوباره)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync_strategy: Option<String>,
    /// برچسب مرحلهٔ pipeline هنگام ثبت نتیجه — با نقشهٔ برچسب فرانت خوانا می‌شود
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_stage: Option<String>,
    /// سیاست پردازش در لحظهٔ اجرا — همیشه true (سیاست خودکارِ یکتا)؛
    /// برای رکوردهای قدیمی حفظ شد تا JSON قدیمی بی‌صدا بارگذاری شود
    #[serde(default)]
    pub auto_mode: bool,
    /// حجم ویدیو هنگام ثبت — پایهٔ تطبیق «قبلاً پردازش‌شده»؛ فایل غایب = None
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_size: Option<u64>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HistoryFile {
    schema_version: u32,
    entries: Vec<HistoryEntry>,
}

/// ورودی ثبت یک run — pipeline خلاصهٔ خودش را به این نگاشت می‌کند؛
/// ماژول تاریخچه وابستگی به pipeline ندارد.
#[derive(Debug)]
pub struct RecordRunInput {
    pub run_id: String,
    pub auto_mode: bool,
    /// لینک زنجیرهٔ retry — پر می‌شود فقط برای اجرای «تلاش دوباره»
    pub retry_of: Option<String>,
    pub completed_at_ms: u64,
    pub duration_ms: u64,
    pub items: Vec<RecordItemInput>,
}

/// ورودی ثبت نتیجهٔ یک آیتم — نگاشت ۱:۱ از outcome واقعی pipeline.
#[derive(Debug)]
pub struct RecordItemInput {
    pub video_path: String,
    pub video_file_name: String,
    pub status: HistoryStatus,
    pub reason: Option<String>,
    pub output_path: Option<String>,
    pub offset_seconds: Option<f64>,
    pub hardsub_provenance: Option<String>,
    pub sync_strategy: Option<String>,
    /// برچسب مرحلهٔ pipeline هنگام نتیجه (variant name مثل "syncing")
    pub failure_stage: Option<String>,
}

/// یک تطبیق «قبلاً پردازش‌شده» — فقط هشدار؛ تصمیم با کاربر است.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrecheckMatch {
    pub video_path: String,
    /// جدیدترین رکورد مطابق برای همان فایل
    pub entry: HistoryEntry,
    /// حجم هر دو سمت معلوم و برابر بود (تطبیق قوی) یا فقط مسیر (تطبیق ضعیف)
    pub size_verified: bool,
}

/// شناسهٔ یکتای رکورد — همان الگوی توکن یکتای پروژه (nanos + شمارنده + pid).
pub fn new_entry_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let counter = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("h-{:x}-{:x}-{}", nanos, counter, std::process::id())
}

/// قفل فرایند-سراسری خواندن/نوشتن فایل — record از worker pipeline و
/// دستورهای query از threads فرانت می‌آیند؛ خواندن همیشه نسخهٔ سازگار می‌بیند.
static HISTORY_IO_LOCK: Mutex<()> = Mutex::new(());

/// مسیر فایل تاریخچه — `<dir>/history.json`.
fn history_file_path(dir: &Path) -> PathBuf {
    dir.join("history.json")
}

/// خواندن تاریخچه — فایل غایب = تاریخچهٔ خالی؛ فایل خراب → بکاپ + خالی
/// (الگوی settings::backup_corrupt). هیچ مسیر panic ای وجود ندارد.
fn load_locked(dir: &Path) -> Vec<HistoryEntry> {
    let path = history_file_path(dir);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(_) => return Vec::new(), // غایب = خالی؛ هر خطای دیگر هم بی‌ضرر
    };
    match serde_json::from_slice::<HistoryFile>(&bytes) {
        Ok(file) => file.entries,
        Err(err) => {
            // بکاپ فایل خراب — هرگز بازنویسی با data گم‌شدهٔ بی‌ردپا
            let backup = dir.join(format!("history.corrupt-{}.json", unique_suffix()));
            if let Err(backup_err) = std::fs::rename(&path, &backup) {
                crate::logging::warn(
                    "history",
                    &format!("بکاپ فایل خراب تاریخچه ناموفق بود: {backup_err}"),
                );
            } else {
                crate::logging::warn(
                    "history",
                    &format!(
                        "فایل تاریخچه خراب بود و به {} بکاپ شد؛ از صفر شروع می‌شود — علت: {err}",
                        backup.display()
                    ),
                );
            }
            Vec::new()
        }
    }
}

/// پسوند یکتا برای بکاپ/tmp — بدون وابستگی به ماژول‌های دیگر.
fn unique_suffix() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{:x}-{:x}", nanos, COUNTER.fetch_add(1, Ordering::Relaxed))
}

/// نوشتن اتمیک تاریخچه — سقف entries اعمال می‌شود (جدیدترین‌ها می‌مانند).
fn save_locked(dir: &Path, mut entries: Vec<HistoryEntry>) -> Result<(), String> {
    if entries.len() > MAX_HISTORY_ENTRIES {
        entries = entries.split_off(entries.len() - MAX_HISTORY_ENTRIES);
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("ساخت پوشهٔ تاریخچه: {e}"))?;
    let file = HistoryFile {
        schema_version: HISTORY_SCHEMA_VERSION,
        entries,
    };
    let data = serde_json::to_vec(&file).map_err(|e| format!("سریال‌سازی تاریخچه: {e}"))?;
    let path = history_file_path(dir);
    let tmp = dir.join(format!(".history.json.tmp-{}", unique_suffix()));
    std::fs::write(&tmp, &data).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("نوشتن tmp تاریخچه: {e}")
    })?;
    if let Err(err) = std::fs::rename(&tmp, &path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("جایگزینی تاریخچه: {err}"));
    }
    Ok(())
}

/// ثبت نتیجهٔ یک run — یک رکورد به‌ازای هر آیتم؛ شکست فقط هشدارِ فراخواننده
/// می‌شود و هرگز نتیجهٔ پردازش را خراب یا منکر نمی‌کند (قرارداد report).
pub fn record_run(dir: &Path, input: &RecordRunInput) -> Result<(), String> {
    let _guard = HISTORY_IO_LOCK
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let mut entries = load_locked(dir);
    let completed_at_ms = input.completed_at_ms;
    let started_at_ms = completed_at_ms.saturating_sub(input.duration_ms);
    for item in &input.items {
        let video_size = std::fs::metadata(&item.video_path).ok().map(|m| m.len());
        entries.push(HistoryEntry {
            id: new_entry_id(),
            run_id: input.run_id.clone(),
            retry_of: input.retry_of.clone(),
            video_path: item.video_path.clone(),
            video_file_name: item.video_file_name.clone(),
            started_at_ms,
            completed_at_ms,
            duration_ms: input.duration_ms,
            status: item.status,
            reason: item.reason.clone(),
            output_path: item.output_path.clone(),
            offset_seconds: item.offset_seconds,
            hardsub_provenance: item.hardsub_provenance.clone(),
            sync_strategy: item.sync_strategy.clone(),
            failure_stage: item.failure_stage.clone(),
            auto_mode: input.auto_mode,
            video_size,
        });
    }
    save_locked(dir, entries)
}

/// خواندن کامل تاریخچه — جدیدترین اول (برای UI).
pub fn load_entries(dir: &Path) -> Vec<HistoryEntry> {
    let _guard = HISTORY_IO_LOCK
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let mut entries = load_locked(dir);
    entries.reverse();
    entries
}

/// نرمال‌سازی مسیر برای تطبیق — ویندوز بی‌حس به حروف؛ جداکننده یکدست می‌شود.
/// هیچ canonicalize ای انجام نمی‌شود (پیشوند `\\?\` و درایو شبکه را کثیف می‌کند).
fn normalize_path_for_match(path: &str) -> String {
    let unified = path.trim().replace('/', "\\");
    if cfg!(windows) {
        unified.to_lowercase()
    } else {
        unified
    }
}

/// هشدار «قبلاً پردازش‌شده» — برای هر مسیر، جدیدترین رکورد مطابق.
///
/// مبنای تطبیق: مسیر کامل (بی‌حس به حروف) + حجم یکسان. حجم معلومِ متفاوت →
/// رد (محتوای فایل جایگزین شده — هشدار positive کاذب می‌بود). حجم نامعلوم
/// هر طرف (فایل غایب هنگام ثبت/بررسی) → تطبیق مسیرمحور با `size_verified=false`.
pub fn find_precheck_matches(dir: &Path, video_paths: &[String]) -> Vec<PrecheckMatch> {
    let _guard = HISTORY_IO_LOCK
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let entries = load_locked(dir);
    let mut matches = Vec::new();
    for requested in video_paths {
        let requested_key = normalize_path_for_match(requested);
        let current_size = std::fs::metadata(requested).ok().map(|m| m.len());
        // جدیدترین اول (append order = قدیمی به جدید)
        let Some(entry) = entries
            .iter()
            .rev()
            .find(|e| normalize_path_for_match(&e.video_path) == requested_key)
        else {
            continue;
        };
        // حجم معلومِ متفاوت = فایل جایگزین شده — رد (positive کاذب)؛
        // هر حجم نامعلوم = تطبیق مسیرمحور ضعیف با پرچم صادقانه
        let size_state = match (entry.video_size, current_size) {
            (Some(recorded), Some(current)) => Some(recorded == current),
            _ => None,
        };
        let size_verified = match size_state {
            Some(false) => continue,
            Some(true) => true,
            None => false,
        };
        matches.push(PrecheckMatch {
            video_path: requested.clone(),
            entry: entry.clone(),
            size_verified,
        });
    }
    matches
}

/// نتیجهٔ اعتبارسنجی retry — ساختاریافته برای UI و fail-closed در اجرا.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RetryValidation {
    pub ok: bool,
    /// علت رد — پیام انسانی با «چه چیزی باید اصلاح شود»
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<HistoryEntry>,
}

/// جدیدترین رکورد تاریخچه برای یک مسیر ویدیو (بی‌حس به بزرگی/کوچکی حروف).
/// `entries` باید جدیدترین‌اول باشد (خروجی `load_entries`).
pub fn find_latest_entry_for_video<'a>(
    entries: &'a [HistoryEntry],
    video_path: &str,
) -> Option<&'a HistoryEntry> {
    let key = normalize_path_for_match(video_path);
    entries
        .iter()
        .find(|entry| normalize_path_for_match(&entry.video_path) == key)
}

/// اعتبارسنجی retry یک آیتم نتیجهٔ ناموفق بر اساس مسیر ویدیو.
///
/// فقط وقتی مجاز است که **جدیدترین** رکورد همان ویدیو Failed باشد؛ اگر بعد از
/// آن نتیجهٔ موفق/تعارض/لغو ثبت شده باشد یا ویدیو پیدا نشود، رد می‌شود تا
/// عملیات موفق تکرار یا خروجی تکراری ساخته نشود.
pub fn validate_retry_for_video_path(
    entries: &[HistoryEntry],
    video_path: &str,
) -> RetryValidation {
    let Some(entry) = find_latest_entry_for_video(entries, video_path) else {
        return RetryValidation {
            ok: false,
            error: Some(
                "رکورد ناموفقی برای این ویدیو در تاریخچه پیدا نشد؛ فقط موارد ناموفق قابل تلاش دوباره هستند."
                    .into(),
            ),
            entry: None,
        };
    };
    if entry.status != HistoryStatus::Failed {
        return RetryValidation {
            ok: false,
            error: Some(
                "آخرین نتیجهٔ این ویدیو ناموفق نبوده است — تلاش دوباره فقط برای موارد ناموفق مجاز است و از تکرار خروجی‌های موفق جلوگیری می‌شود."
                    .into(),
            ),
            entry: None,
        };
    }
    validate_retry(entries, &entry.id)
}

/// اعتبارسنجی retry — fail-closed با دلیل صریح؛ هیچ پیکربندی منسوخی
/// بی‌صدا استفاده نمی‌شود. بررسی‌ها:
/// ۱) رکورد موجود باشد ۲) وضعیت Failed باشد ۳) فایل ویدیو روی دیسک موجود و
/// قابل دسترسی باشد — هر مغایرت = رد با توضیح (نه حدس بی‌صدا). چک پروفایل و
/// حالت اتوماسیون با حذف پروفایل‌ها و یکتاشدن سیاست خودکار برداشته شده‌اند.
pub fn validate_retry(entries: &[HistoryEntry], entry_id: &str) -> RetryValidation {
    let reject = |error: String| RetryValidation {
        ok: false,
        error: Some(error),
        entry: None,
    };
    let Some(entry) = entries.iter().find(|e| e.id == entry_id) else {
        return reject("این رکورد در تاریخچه پیدا نشد — ممکن است حذف شده باشد.".into());
    };
    let entry = entry.clone();
    if entry.status != HistoryStatus::Failed {
        return reject(
            "فقط موارد ناموفق قابل تلاش دوباره هستند — این رکورد شکست نداشته است.".into(),
        );
    }
    let video = Path::new(&entry.video_path);
    if !video.is_file() {
        return reject(format!(
            "فایل ویدیوی اصلی دیگر روی دیسک نیست: {} — ابتدا آن را بازگردانید یا مسیر جدید را پردازش کنید.",
            entry.video_path
        ));
    }
    RetryValidation {
        ok: true,
        error: None,
        entry: Some(entry),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "subsync-history-{tag}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn item(status: HistoryStatus) -> RecordItemInput {
        RecordItemInput {
            video_path: "D:/Media/S01E01.mkv".into(),
            video_file_name: "S01E01.mkv".into(),
            status,
            reason: if status == HistoryStatus::Failed {
                Some("دانلود ناموفق بود".into())
            } else {
                None
            },
            output_path: if status == HistoryStatus::Success {
                Some("D:/Media/S01E01.fa.srt".into())
            } else {
                None
            },
            offset_seconds: None,
            hardsub_provenance: None,
            sync_strategy: None,
            failure_stage: Some("downloading".into()),
        }
    }

    fn run_input(items: Vec<RecordItemInput>) -> RecordRunInput {
        RecordRunInput {
            run_id: "run-1".into(),
            auto_mode: true,
            retry_of: None,
            completed_at_ms: 10_000,
            duration_ms: 4_000,
            items,
        }
    }

    /// ثبت → خواندن در instance جدید (مرز restart) — ماندگاری واقعی فایل.
    #[test]
    fn record_survives_store_reload() {
        let dir = unique_dir("persist");
        record_run(&dir, &run_input(vec![item(HistoryStatus::Success)])).unwrap();
        // خواندن دوم = مثل اجرای دوبارهٔ برنامه (load از دیسک)
        let entries = load_entries(&dir);
        assert_eq!(entries.len(), 1);
        let e = &entries[0];
        assert_eq!(e.video_file_name, "S01E01.mkv");
        assert_eq!(e.status, HistoryStatus::Success);
        assert_eq!(e.output_path.as_deref(), Some("D:/Media/S01E01.fa.srt"));
        assert_eq!(e.started_at_ms, 6_000); // 10000 - 4000
        assert!(e.auto_mode);
        assert!(e.retry_of.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ثبت‌های متوالی append می‌شوند و جدیدترین اول برمی‌گردد.
    #[test]
    fn successive_runs_append_and_load_newest_first() {
        let dir = unique_dir("append");
        record_run(&dir, &run_input(vec![item(HistoryStatus::Success)])).unwrap();
        let mut second = run_input(vec![item(HistoryStatus::Failed)]);
        second.run_id = "run-2".into();
        second.completed_at_ms = 20_000;
        record_run(&dir, &second).unwrap();
        let entries = load_entries(&dir);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].run_id, "run-2", "جدیدترین اول");
        assert_eq!(entries[1].run_id, "run-1");
        assert_eq!(entries[0].status, HistoryStatus::Failed);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// فایل خراب → بکاپ + شروع از صفر — بدون panic و بدون data-loss بی‌ردپا.
    #[test]
    fn corrupt_file_is_backed_up_and_store_resets() {
        let dir = unique_dir("corrupt");
        record_run(&dir, &run_input(vec![item(HistoryStatus::Success)])).unwrap();
        // خراب‌سازی عمدی
        std::fs::write(history_file_path(&dir), b"{ not valid json !!").unwrap();
        let entries = load_entries(&dir);
        assert!(entries.is_empty(), "فایل خراب = خالی، نه panic");
        // بکاپ باقی مانده باشد
        let backups: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().contains("corrupt"))
            .collect();
        assert_eq!(backups.len(), 1);
        // ثبت بعدی سالم کار می‌کند و فایل جدید می‌سازد
        record_run(&dir, &run_input(vec![item(HistoryStatus::Cancelled)])).unwrap();
        assert_eq!(load_entries(&dir).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// سقف entries — قدیمی‌ترین‌ها حذف می‌شوند تا فایل بی‌نهایت رشد نکند.
    #[test]
    fn cap_drops_oldest_entries() {
        let dir = unique_dir("cap");
        for i in 0..(MAX_HISTORY_ENTRIES + 5) {
            let mut input = run_input(vec![item(HistoryStatus::Skipped)]);
            input.run_id = format!("run-{i}");
            input.completed_at_ms = i as u64 + 1;
            record_run(&dir, &input).unwrap();
        }
        let entries = load_entries(&dir);
        assert_eq!(entries.len(), MAX_HISTORY_ENTRIES);
        // جدیدترین (بزرگ‌ترین run_id) سرِ لیست؛ قدیمی‌ترین‌ها حذف شده‌اند
        assert_eq!(
            entries[0].run_id,
            format!("run-{}", MAX_HISTORY_ENTRIES + 4)
        );
        assert_eq!(entries.last().unwrap().run_id, "run-5");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// tmp باقی‌مانده از وقفهٔ نوشتن، هرگز به‌عنوان data خوانده نمی‌شود.
    #[test]
    fn leftover_tmp_file_is_ignored() {
        let dir = unique_dir("tmp");
        record_run(&dir, &run_input(vec![item(HistoryStatus::Success)])).unwrap();
        // شبیه‌سازی tmp نیم‌نوشته از وقفهٔ برنامه
        std::fs::write(
            dir.join(".history.json.tmp-deadbeef"),
            b"{ \"schemaVersion\": 1, \"entries\": [ { \"id\": \"broken",
        )
        .unwrap();
        let entries = load_entries(&dir);
        assert_eq!(entries.len(), 1, "tmp نیم‌نوشته نادیده گرفته می‌شود");
        assert_eq!(entries[0].video_file_name, "S01E01.mkv");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// تطبیق precheck: مسیر بی‌حس به حروف + حجم برابر = تطبیق قوی؛
    /// حجم متفاوت = رد؛ حجم نامعلوم = تطبیق ضعیف با پرچم.
    #[test]
    fn precheck_matches_by_path_and_size() {
        let dir = unique_dir("precheck");
        let video = dir.join("video.mkv");
        std::fs::write(&video, b"0123456789").unwrap();
        let mut input = run_input(vec![item(HistoryStatus::Success)]);
        input.items[0].video_path = video.to_string_lossy().into_owned();
        record_run(&dir, &input).unwrap();

        // همان مسیر با بزرگی/کوچکی متفاوت و همان حجم → تطبیق قوی
        let upper = video.to_string_lossy().to_uppercase();
        let matches = find_precheck_matches(&dir, &[upper]);
        assert_eq!(matches.len(), 1);
        assert!(matches[0].size_verified);
        assert_eq!(matches[0].entry.video_file_name, "S01E01.mkv");

        // حجم متفاوت (فایل جایگزین‌شده) → رد
        std::fs::write(&video, b"different content entirely").unwrap();
        let matches = find_precheck_matches(&dir, &[video.to_string_lossy().into_owned()]);
        assert!(matches.is_empty(), "حجم متفاوت نباید تطبیق بدهد");

        // فایل غایب در سمت فعلی → تطبیق مسیرمحور ضعیف
        let ghost = dir.join("ghost.mkv");
        let mut input2 = run_input(vec![item(HistoryStatus::Failed)]);
        input2.items[0].video_path = ghost.to_string_lossy().into_owned();
        input2.run_id = "run-ghost".into();
        record_run(&dir, &input2).unwrap();
        let matches = find_precheck_matches(&dir, &[ghost.to_string_lossy().into_owned()]);
        assert_eq!(matches.len(), 1);
        assert!(!matches[0].size_verified, "حجم نامعلوم = تطبیق ضعیف");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// چند رکورد برای یک مسیر → جدیدترین برگردانده می‌شود.
    #[test]
    fn precheck_returns_most_recent_entry_for_path() {
        let dir = unique_dir("recent");
        let video = dir.join("video.mkv");
        std::fs::write(&video, b"data").unwrap();
        let mut input = run_input(vec![item(HistoryStatus::Failed)]);
        input.items[0].video_path = video.to_string_lossy().into_owned();
        record_run(&dir, &input).unwrap();
        let mut second = run_input(vec![item(HistoryStatus::Success)]);
        second.items[0].video_path = video.to_string_lossy().into_owned();
        second.run_id = "run-2".into();
        second.completed_at_ms = 99_000;
        record_run(&dir, &second).unwrap();
        let matches = find_precheck_matches(&dir, &[video.to_string_lossy().into_owned()]);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].entry.run_id, "run-2");
        assert_eq!(matches[0].entry.status, HistoryStatus::Success);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// اعتبارسنجی retry — همهٔ مسیرهای fail-closed با دلیل صریح.
    #[test]
    fn retry_validation_rejects_every_invalid_case() {
        let dir = unique_dir("retry");
        let video = dir.join("video.mkv");
        std::fs::write(&video, b"data").unwrap();
        let mut input = run_input(vec![item(HistoryStatus::Failed)]);
        input.items[0].video_path = video.to_string_lossy().into_owned();
        record_run(&dir, &input).unwrap();
        let entries = load_entries(&dir);
        let entry_id = entries[0].id.clone();

        // id ناشناخته
        let v = validate_retry(&entries, "h-nope");
        assert!(!v.ok);
        assert!(v.error.unwrap().contains("پیدا نشد"));

        // وضعیت غیر Failed
        let mut ok_input = run_input(vec![item(HistoryStatus::Success)]);
        ok_input.items[0].video_path = video.to_string_lossy().into_owned();
        ok_input.run_id = "run-ok".into();
        record_run(&dir, &ok_input).unwrap();
        let entries = load_entries(&dir);
        let success_entry = entries
            .iter()
            .find(|e| e.status == HistoryStatus::Success)
            .unwrap();
        let v = validate_retry(&entries, &success_entry.id);
        assert!(!v.ok);
        assert!(v.error.unwrap().contains("ناموفق"));

        // فایل غایب
        let ghost_dir = unique_dir("retry-ghost");
        let mut ghost_input = run_input(vec![item(HistoryStatus::Failed)]);
        ghost_input.items[0].video_path = ghost_dir.join("gone.mkv").to_string_lossy().into_owned();
        record_run(&ghost_dir, &ghost_input).unwrap();
        let ghost_entries = load_entries(&ghost_dir);
        let v = validate_retry(&ghost_entries, &ghost_entries[0].id);
        assert!(!v.ok);
        assert!(v.error.unwrap().contains("دیسک"));
        let _ = std::fs::remove_dir_all(&ghost_dir);

        // همه‌چیز درست → ok
        let v = validate_retry(&entries, &entry_id);
        assert!(v.ok, "{:?}", v.error);
        assert_eq!(v.entry.as_ref().unwrap().id, entry_id);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn retry_for_video_path_rejects_non_failed_latest_and_old_success() {
        let dir = unique_dir("retry-path");
        let video = dir.join("video.mkv");
        std::fs::write(&video, b"data").unwrap();
        let video_path = video.to_string_lossy().into_owned();

        let mut failed = run_input(vec![item(HistoryStatus::Failed)]);
        failed.items[0].video_path = video_path.clone();
        record_run(&dir, &failed).unwrap();
        let entries = load_entries(&dir);
        let ok = validate_retry_for_video_path(&entries, &video_path);
        assert!(ok.ok, "{:?}", ok.error);
        assert_eq!(ok.entry.as_ref().unwrap().video_path, video_path);

        // مسیر با حروف متفاوت هم پیدا می‌شود.
        let upper = video_path.to_uppercase();
        assert!(validate_retry_for_video_path(&entries, &upper).ok);

        // رکورد موفق جدیدتر → تلاش دوباره رد می‌شود (جلوگیری از خروجی تکراری).
        let mut success = run_input(vec![item(HistoryStatus::Success)]);
        success.items[0].video_path = video_path.clone();
        success.run_id = "run-success".into();
        success.completed_at_ms = 50_000;
        record_run(&dir, &success).unwrap();
        let entries = load_entries(&dir);
        assert_eq!(
            find_latest_entry_for_video(&entries, &video_path)
                .unwrap()
                .status,
            HistoryStatus::Success
        );
        let rejected = validate_retry_for_video_path(&entries, &video_path);
        assert!(!rejected.ok);
        assert!(rejected.error.unwrap().contains("ناموفق"));

        // مسیر ناشناخته → رد صریح.
        assert!(!validate_retry_for_video_path(&entries, "D:/nope/ghost.mkv").ok);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// رکورد retry — لینک retry_of حفظ می‌شود؛ رکورد اصلی دست‌نخورده می‌ماند.
    #[test]
    fn retry_link_is_recorded_without_overwriting_original() {
        let dir = unique_dir("retry-link");
        let video = dir.join("video.mkv");
        std::fs::write(&video, b"data").unwrap();
        let mut input = run_input(vec![item(HistoryStatus::Failed)]);
        input.items[0].video_path = video.to_string_lossy().into_owned();
        record_run(&dir, &input).unwrap();
        let original_id = load_entries(&dir)[0].id.clone();

        let mut retry_input = run_input(vec![item(HistoryStatus::Failed)]);
        retry_input.items[0].video_path = video.to_string_lossy().into_owned();
        retry_input.run_id = "run-retry".into();
        retry_input.retry_of = Some(original_id.clone());
        retry_input.completed_at_ms = 50_000;
        record_run(&dir, &retry_input).unwrap();

        let entries = load_entries(&dir);
        assert_eq!(entries.len(), 2, "رکورد جدید — اصلی بازنویسی نمی‌شود");
        let original = entries.iter().find(|e| e.id == original_id).unwrap();
        let retry = entries.iter().find(|e| e.retry_of.is_some()).unwrap();
        assert_eq!(retry.retry_of.as_deref(), Some(original_id.as_str()));
        assert!(original.retry_of.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
