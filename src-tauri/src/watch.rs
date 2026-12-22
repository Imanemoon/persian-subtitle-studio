//! پوشهٔ نظارت (Watch Folder) — polling دوره‌ای یک پوشهٔ انتخابی کاربر با
//! ارسال خودکار فایل‌های جدید و **پایدارشده** به pipeline موجود.
//!
//! قراردادهای امنیتی/رفتاری:
//! - نظارت هرگز خودبه‌خود شروع نمی‌شود: پیش‌فرض خاموش است و فقط با انتخاب
//!   صریح کاربر فعال می‌شود (پیکربندی ماندگار جدا از settings.json است —
//!   `config/watch_folder.json` با نوشتن اتمیک؛ نویسندهٔ واحد بک‌اند).
//! - فقط سطح بالای پوشهٔ انتخابی اسکن می‌شود — هیچ recursion ای نیست.
//! - فقط پسوندهای ویدیویی همان pipeline (`scanner::naming::VIDEO_EXTENSIONS`).
//! - **پایداری**: یک فایل فقط وقتی ارسال می‌شود که size + mtime آن در چند
//!   cycle پشت‌سرهم ثابت مانده باشد و حداقل زمان تثبیت گذشته باشد؛ هر تغییر
//!   size/mtime مشاهده را از صفر ریست می‌کند (فایل در حال کپی هرگز زودتر
//!   ارسال نمی‌شود).
//! - ** امنیت مسیر**: symlink/reparse point ها (`is_link_or_reparse`) هرگز
//!   دنبال نمی‌شوند — همان مدل امنیتی آرشیوها؛ هیچ مسیری بیرون پوشهٔ انتخابی
//!   کشف یا ارسال نمی‌شود (فقط خروجی read_dir همان پوشه).
//! - **جلوگیری از تکرار** با هویت «مسیر + حجم» (همان قرارداد precheck تاریخچه؛
//!   بدون content hashing):
//!   ۱) درون سشن: هر فایل ارسال‌شده در set سشن است — تا وقتی برنامه باز است
//!   دوباره ارسال نمی‌شود (حتی اگر ثبت تاریخچه‌اش شکست بخورد).
//!   ۲) بین اجراها: فایلِ دارای رکورد تاریخچهٔ مطابق (مسیر + حجم) رد می‌شود —
//!   پس restart حلقهٔ ارسال دوباره نمی‌سازد. فایلِ تغییر کرده (حجم متفاوت)
//!   فایل «جدید» محسوب می‌شود.
//!   ۳) تعارض admission (pipeline فعال) → فایل Ready می‌ماند و poll بعدی
//!   دوباره تلاش می‌کند؛ شکستِ ارسال هرگز «پردازش‌شده» علامت نمی‌خورد.
//! - هر نتیجه از همان pipeline و تاریخچهٔ موجود عبور می‌کند — هیچ موتور/صف/
//!   تاریخچهٔ دومی وجود ندارد.
//! - فچ‌های قابل‌تزریق (`submit` + زمان) — تست‌ها بدون خواب واقعی و قطعی‌اند.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::scanner::naming::VIDEO_EXTENSIONS;

// ---------------------------------------------------------------------
// پیکربندی ماندگار — جدا از settings.json (نویسندهٔ واحد بک‌اند)
// ---------------------------------------------------------------------

/// فاصلهٔ پیش‌فرض دو بررسی — معقول برای کشف جدیدها بدون فشار فایل‌سیستم.
pub const WATCH_POLL_INTERVAL_DEFAULT_SECS: u32 = 60;
pub const WATCH_POLL_INTERVAL_MIN_SECS: u32 = 15;
pub const WATCH_POLL_INTERVAL_MAX_SECS: u32 = 3600;

/// تعداد cycle پایداری لازم (size+mtime ثابت) قبل از ارسال.
pub(crate) const STABLE_POLLS_REQUIRED: u32 = 2;
/// حداقل زمان تثبیت از اولین مشاهده — حتی اگر polls سریع باشند.
pub(crate) const MIN_SETTLE_MS: u64 = 10_000;
/// سقف فایل‌های ردیابی‌شده در یک scan — پوشه‌های بزرگ هرگز حافظه را نمی‌بندند.
const MAX_TRACKED: usize = 200;
/// سقف فهرست وضعیت فایل‌ها در status برای UI.
const STATUS_FILES_MAX: usize = 30;

/// پیکربندی Watch Folder — ماندگار، فقط بک‌اند می‌نویسد.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct WatchConfig {
    /// فقط با انتخاب صریح کاربر true می‌شود؛ هرگز خودبه‌خود روشن نیست
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default)]
    pub poll_interval_secs: u32,
}

impl WatchConfig {
    /// نرمال‌سازی + اعتبارسنجی — interval کلامپ؛ فعال‌سازی بدون پوشهٔ موجود رد.
    pub fn sanitized(&mut self) -> Result<(), String> {
        self.folder = self
            .folder
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if self.poll_interval_secs == 0 {
            self.poll_interval_secs = WATCH_POLL_INTERVAL_DEFAULT_SECS;
        }
        self.poll_interval_secs = self
            .poll_interval_secs
            .clamp(WATCH_POLL_INTERVAL_MIN_SECS, WATCH_POLL_INTERVAL_MAX_SECS);
        if self.enabled {
            let Some(folder) = &self.folder else {
                return Err("فعال‌سازی نظارت بدون انتخاب پوشه ممکن نیست.".into());
            };
            if !Path::new(folder).is_dir() {
                return Err(format!("پوشهٔ نظارت روی دیسک پیدا نشد: {folder}"));
            }
        }
        Ok(())
    }
}

fn config_path(config_dir: &Path) -> PathBuf {
    config_dir.join("watch_folder.json")
}

/// ویدیوهای سطحِ پوشهٔ نظارت — فقط زمینهٔ library برای کشف بین‌فایلی؛
/// هیچ پردازشی برایشان ساخته نمی‌شود. لینک/reparse هرگز دنبال نمی‌شود.
pub(crate) fn folder_video_paths(folder: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_file() || crate::archive::listing::is_link_or_reparse(&meta) {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());
        if ext
            .as_deref()
            .is_some_and(|e| VIDEO_EXTENSIONS.contains(&e))
        {
            out.push(path.to_string_lossy().into_owned());
        }
    }
    out.sort();
    out
}

/// خواندن پیکربندی — غایب = پیش‌فرض (خاموش)؛ خراب → بکاپ + پیش‌فرض
/// (الگوی settings/history؛ خرابی هرگز نظارت ناخواسته نمی‌سازد).
pub fn load_config(config_dir: &Path) -> WatchConfig {
    let path = config_path(config_dir);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(_) => return WatchConfig::default(),
    };
    match serde_json::from_slice::<WatchConfig>(&bytes) {
        Ok(mut config) => {
            if config.poll_interval_secs == 0 {
                config.poll_interval_secs = WATCH_POLL_INTERVAL_DEFAULT_SECS;
            }
            config
        }
        Err(err) => {
            let backup = config_dir.join(format!(
                "watch_folder.corrupt-{}.json",
                crate::history::new_entry_id()
            ));
            let _ = std::fs::rename(&path, &backup);
            crate::logging::warn(
                "watch",
                &format!(
                    "پیکربندی نظارت خراب بود و به {} بکاپ شد — علت: {err}",
                    backup.display()
                ),
            );
            WatchConfig::default()
        }
    }
}

/// نوشتن اتمیک پیکربندی (tmp + rename) — یا قدیمی سالم یا جدید کامل.
pub fn save_config(config_dir: &Path, config: &WatchConfig) -> Result<(), String> {
    std::fs::create_dir_all(config_dir).map_err(|e| format!("ساخت پوشهٔ config: {e}"))?;
    let data =
        serde_json::to_vec_pretty(config).map_err(|e| format!("سریال‌سازی پیکربندی نظارت: {e}"))?;
    let path = config_path(config_dir);
    let tmp = config_dir.join(format!(
        ".watch_folder.json.tmp-{}",
        crate::history::new_entry_id()
    ));
    std::fs::write(&tmp, &data).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("نوشتن tmp پیکربندی نظارت: {e}")
    })?;
    if let Err(err) = std::fs::rename(&tmp, &path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("جایگزینی پیکربندی نظارت: {err}"));
    }
    Ok(())
}

// ---------------------------------------------------------------------
// وضعیت زندهٔ نظارت — برای UI
// ---------------------------------------------------------------------

/// وضعیت هر فایل ردیابی‌شده — صادقانه و متمایز.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum WatchedFileState {
    /// دیده شده؛ هنوز پایدار نشده (احتمالاً در حال کپی)
    Waiting,
    /// پایدار شده؛ آمادهٔ ارسال در cycle جاری/بعدی
    Ready,
    /// در همین سشن به pipeline سپرده شده
    Submitted,
    /// رکورد تاریخچهٔ مطابق دارد — عمداً ارسال نمی‌شود
    AlreadyProcessed,
    /// دسترسی/متادیتا در این cycle ناموفق بود — فعلاً کنار گذاشته شد
    Inaccessible,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchedFileInfo {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub stable_polls: u32,
    pub state: WatchedFileState,
}

/// وضعیت زندهٔ watcher — thread می‌نویسد، command می‌خواند.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct WatchStatus {
    /// انتخاب صریح کاربر (از پیکربندی ماندگار؛ thread فقط می‌خواند نه می‌نویسد)
    pub enabled: bool,
    pub active: bool,
    pub folder: Option<String>,
    pub poll_interval_secs: u32,
    /// آخرین scan موفق (epoch ms) — حتی scan بدون فایل جدید
    pub last_scan_ms: Option<u64>,
    pub last_error: Option<String>,
    /// تعداد ارسال موفق در این سشن
    pub submitted_count: u64,
    /// فایل‌های ردیابی‌شده (سقف‌دار) — feedback صریح UI
    pub files: Vec<WatchedFileInfo>,
}

// ---------------------------------------------------------------------
// مشاهدهٔ پایداری — هستهٔ تشخیص «کپی تمام شده»
// ---------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Observation {
    pub size: u64,
    pub modified_ms: u64,
    pub first_seen_ms: u64,
    pub stable_polls: u32,
}

/// ثبت مشاهدهٔ یک cycle — ثابت‌بودن را می‌شمارد؛ هر تغییر size/mtime
/// مشاهده را از صفر ریست می‌کند.
pub(crate) fn observe(
    observations: &mut HashMap<String, Observation>,
    path: &str,
    size: u64,
    modified_ms: u64,
    now_ms: u64,
) {
    match observations.get_mut(path) {
        Some(obs) if obs.size == size && obs.modified_ms == modified_ms => {
            obs.stable_polls += 1;
        }
        Some(obs) => {
            // تغییر size/mtime = فایل هنوز در حال تغییر است — ریست کامل
            obs.size = size;
            obs.modified_ms = modified_ms;
            obs.first_seen_ms = now_ms;
            obs.stable_polls = 1;
        }
        None => {
            observations.insert(
                path.to_string(),
                Observation {
                    size,
                    modified_ms,
                    first_seen_ms: now_ms,
                    stable_polls: 1,
                },
            );
        }
    }
}

/// آیا مشاهده پایدار شده؟ (پایهٔ زمانی: اولین مشاهدهٔ پس از آخرین تغییر)
pub(crate) fn is_ready(obs: &Observation, now_ms: u64) -> bool {
    obs.stable_polls >= STABLE_POLLS_REQUIRED
        && now_ms.saturating_sub(obs.first_seen_ms) >= MIN_SETTLE_MS
}

// ---------------------------------------------------------------------
// cycle اسکن + ارسال — قابل‌تزریق و قطعی
// ---------------------------------------------------------------------

/// seam ارسال — production همان هستهٔ مشترک pipeline است؛ تست تزریق می‌کند.
pub type WatchSubmit<'a> = &'a mut dyn FnMut(&[String]) -> Result<(), String>;

/// یک cycle کامل: اسکن سطح بالا → مشاهدهٔ پایداری → حذف تکرارها → ارسال
/// آماده‌ها (حداکثر یکی در cycle — pipeline تک‌اسلات است). هیچ panic ای از
/// این مسیر بیرون نمی‌زند؛ خطاها صادقانه در status می‌نشینند.
pub(crate) fn poll_once(
    folder: &Path,
    observations: &mut HashMap<String, Observation>,
    submitted: &mut HashSet<String>,
    history_dir: Option<&Path>,
    now_ms: u64,
    submit: WatchSubmit<'_>,
    status: &mut WatchStatus,
) {
    status.last_error = None;
    let mut seen: HashSet<String> = HashSet::new();
    let dir = match std::fs::read_dir(folder) {
        Ok(dir) => dir,
        Err(err) => {
            // پوشه غایب/بدون دسترسی — بدون crash؛ observationها حفظ می‌شوند
            status.last_error = Some(format!("خواندن پوشهٔ نظارت ناموفق بود: {err}"));
            return;
        }
    };
    let mut files: Vec<WatchedFileInfo> = Vec::new();
    for entry in dir.flatten() {
        let path = entry.path();
        let Some(path_str) = path.to_str().map(str::to_string) else {
            continue; // مسیر غیر-UTF — خارج از قرارداد pipeline
        };
        // امنیت: symlink/reparse هرگز دنبال نمی‌شود (مدل امنیتی آرشیوها)
        let meta = match std::fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(err) => {
                crate::logging::warn(
                    "watch",
                    &format!("متادیتای {} خوانده نشد: {err}", path.display()),
                );
                continue;
            }
        };
        if crate::archive::listing::is_link_or_reparse(&meta) {
            continue;
        }
        if !meta.is_file() {
            continue; // فقط سطح بالا، فقط فایل
        }
        let Some(ext) = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_lowercase())
        else {
            continue;
        };
        if !VIDEO_EXTENSIONS.contains(&ext.as_str()) {
            continue; // فقط انواع پشتیبانی‌شدهٔ pipeline فعلی
        }
        seen.insert(path_str.clone());
        let size = meta.len();
        let modified_ms = match meta.modified() {
            Ok(time) => time
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0),
            Err(_) => {
                // mtime نامعلوم — مشاهده دست نمی‌خورد (نه reset نه پیشروی)
                files.push(WatchedFileInfo {
                    name: entry.file_name().to_string_lossy().into_owned(),
                    path: path_str.clone(),
                    size,
                    stable_polls: observations
                        .get(&path_str)
                        .map(|o| o.stable_polls)
                        .unwrap_or(0),
                    state: WatchedFileState::Inaccessible,
                });
                continue;
            }
        };
        observe(observations, &path_str, size, modified_ms, now_ms);
        if observations.len() > MAX_TRACKED {
            break;
        }
    }
    // فایل‌هایی که دیگر نیستند — observationشان حذف می‌شود
    observations.retain(|path, _| seen.contains(path));

    // فهرست وضعیت UI + انتخاب آماده‌ها (قطعی: ترتیب مسیر) — یک خواندن
    // تاریخچه برای همهٔ فایل‌ها، نه یکی برای هر فایل
    let tracked_paths: Vec<String> = observations.keys().cloned().collect();
    let history_matched: HashSet<String> = history_dir
        .map(|dir| {
            crate::history::find_precheck_matches(dir, &tracked_paths)
                .into_iter()
                .map(|m| m.video_path)
                .collect()
        })
        .unwrap_or_default();
    let mut ready: Vec<(String, u64)> = Vec::new();
    for (path, obs) in observations.iter() {
        let name = Path::new(path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.clone());
        let state = if submitted.contains(path) {
            WatchedFileState::Submitted
        } else if history_matched.contains(path) {
            WatchedFileState::AlreadyProcessed
        } else if is_ready(obs, now_ms) {
            WatchedFileState::Ready
        } else {
            WatchedFileState::Waiting
        };
        if state == WatchedFileState::Ready {
            ready.push((path.clone(), obs.size));
        }
        files.push(WatchedFileInfo {
            name,
            path: path.clone(),
            size: obs.size,
            stable_polls: obs.stable_polls,
            state,
        });
    }
    files.sort_by(|a, b| a.name.cmp(&b.name));
    files.truncate(STATUS_FILES_MAX);
    status.last_scan_ms = Some(now_ms);
    status.files = files;

    // ارسال — حداکثر یکی در cycle؛ تعارض admission = تلاش poll بعدی
    ready.sort();
    for (path, observed_size) in ready {
        // بازبینی فوری پیش از ارسال — کاهش race حذف/تغییر بین مشاهده و ارسال
        let meta = match std::fs::metadata(&path) {
            Ok(meta) if meta.is_file() => meta,
            _ => {
                if let Some(obs) = observations.get_mut(&path) {
                    obs.stable_polls = 0; // فایل ناپایدار شد — از صفر
                }
                status.last_error =
                    Some("فایل آمادهٔ ارسال پیش از ارسال در دسترس نبود — در poll بعدی دوباره بررسی می‌شود.".into());
                continue;
            }
        };
        if meta.len() != observed_size {
            if let Some(obs) = observations.get_mut(&path) {
                obs.stable_polls = 0;
            }
            status.last_error =
                Some("حجم فایل بین مشاهده و ارسال تغییر کرد — مشاهدهٔ پایداری ریست شد.".into());
            continue;
        }
        match submit(std::slice::from_ref(&path)) {
            Ok(()) => {
                submitted.insert(path.clone());
                status.submitted_count += 1;
                if let Some(file) = status.files.iter_mut().find(|f| f.path == path) {
                    file.state = WatchedFileState::Submitted;
                }
                return; // pipeline تک‌اسلات است — cycle تمام
            }
            Err(err) => {
                // شکست ارسال (معمولاً pipeline فعال) — «پردازش‌شده» علامت نمی‌خورد
                status.last_error = Some(format!("ارسال به pipeline انجام نشد: {err}"));
                return;
            }
        }
    }
}

// ---------------------------------------------------------------------
// حلقهٔ watcher + سیگنال توقف
// ---------------------------------------------------------------------

/// دستگیرهٔ حلقهٔ فعال — request_stop حلقه را فوری بیدار و خارج می‌کند (RAII نیست؛
/// فراخوانی صریح در مسیر stop؛ Drop خودکار thread را نمی‌کشد چون detached است).
pub struct WatchHandle {
    stop: Arc<StopSignal>,
}

impl WatchHandle {
    pub(crate) fn new(stop: Arc<StopSignal>) -> Self {
        WatchHandle { stop }
    }

    /// درخواست توقف — حلقه در مرز wait فوری بیدار می‌شود و تمیز خارج می‌شود.
    pub fn request_stop(&self) {
        self.stop.stop();
    }
}

/// سیگنال توقف — Mutex+Condvar؛ wait بدون polling بیدار می‌شود.
pub struct StopSignal {
    stopped: Mutex<bool>,
    gate: Condvar,
}

impl StopSignal {
    pub(crate) fn new() -> Self {
        StopSignal {
            stopped: Mutex::new(false),
            gate: Condvar::new(),
        }
    }

    pub(crate) fn stop(&self) {
        let mut stopped = self.stopped.lock().unwrap_or_else(PoisonError::into_inner);
        *stopped = true;
        self.gate.notify_all();
    }

    pub(crate) fn is_stopped(&self) -> bool {
        *self.stopped.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// انتظار به مدت data با بیدارسازی فوری روی stop — true = stop شده.
    pub(crate) fn wait_timeout(&self, duration: Duration) -> bool {
        let mut stopped = self.stopped.lock().unwrap_or_else(PoisonError::into_inner);
        let deadline = std::time::Instant::now() + duration;
        loop {
            if *stopped {
                return true;
            }
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                return false;
            }
            let (guard, result) = self
                .gate
                .wait_timeout(stopped, remaining)
                .unwrap_or_else(PoisonError::into_inner);
            stopped = guard;
            if result.timed_out() && !*stopped {
                return false;
            }
        }
    }
}

/// حلقهٔ watcher — poll دوره‌ای؛ توقف فوری روی سیگنال (بدون leaked task).
/// مالکیت observations/submitted محلی حلقه است؛ restart سشن تازه می‌سازد.
pub(crate) fn run_watch_loop(
    folder: PathBuf,
    poll_interval_secs: u32,
    status: Arc<Mutex<WatchStatus>>,
    stop: Arc<StopSignal>,
    history_dir: Option<PathBuf>,
    submit: WatchSubmit<'_>,
) {
    let mut observations: HashMap<String, Observation> = HashMap::new();
    let mut submitted: HashSet<String> = HashSet::new();
    {
        let mut guard = status.lock().unwrap_or_else(PoisonError::into_inner);
        guard.active = true;
        guard.folder = Some(folder.to_string_lossy().into_owned());
        guard.poll_interval_secs = poll_interval_secs;
    }
    while !stop.is_stopped() {
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let mut guard = status.lock().unwrap_or_else(PoisonError::into_inner);
        poll_once(
            &folder,
            &mut observations,
            &mut submitted,
            history_dir.as_deref(),
            now_ms,
            &mut *submit,
            &mut guard,
        );
        drop(guard);
        if stop.wait_timeout(Duration::from_secs(poll_interval_secs.max(1) as u64)) {
            break;
        }
    }
    let mut guard = status.lock().unwrap_or_else(PoisonError::into_inner);
    guard.active = false;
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
            "subsync-watch-{tag}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn empty_status() -> WatchStatus {
        WatchStatus::default()
    }

    // ---------------- پیکربندی ----------------

    #[test]
    fn config_roundtrip_and_corrupt_backup() {
        let dir = unique_dir("config");
        let config = WatchConfig {
            enabled: true,
            folder: Some(dir.to_string_lossy().into_owned()),
            poll_interval_secs: 120,
        };
        save_config(&dir, &config).unwrap();
        assert_eq!(load_config(&dir), config);
        // خراب → بکاپ + پیش‌فرض خاموش
        std::fs::write(config_path(&dir), b"{ broken").unwrap();
        let loaded = load_config(&dir);
        assert!(!loaded.enabled, "پیکربندی خراب = خاموش، نه نظارت ناخواسته");
        assert!(loaded.folder.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn config_sanitized_rejects_enable_without_folder() {
        let mut config = WatchConfig {
            enabled: true,
            folder: None,
            poll_interval_secs: 0,
        };
        assert!(config.sanitized().is_err());
        config.folder = Some(unique_dir("sanitized").to_string_lossy().into_owned());
        assert!(config.sanitized().is_ok());
        assert_eq!(config.poll_interval_secs, WATCH_POLL_INTERVAL_DEFAULT_SECS);
        // کلامپ interval
        config.poll_interval_secs = 1;
        config.sanitized().unwrap();
        assert_eq!(config.poll_interval_secs, WATCH_POLL_INTERVAL_MIN_SECS);
        config.poll_interval_secs = 99_999;
        config.sanitized().unwrap();
        assert_eq!(config.poll_interval_secs, WATCH_POLL_INTERVAL_MAX_SECS);
        // فعال با پوشهٔ غایب
        config.folder = Some("Z:/definitely/missing".into());
        assert!(config.sanitized().is_err());
    }

    // ---------------- پایداری ----------------

    #[test]
    fn folder_video_paths_lists_only_regular_supported_files() {
        let dir = unique_dir("folder-videos");
        std::fs::create_dir_all(dir.join("nested")).unwrap();
        std::fs::write(dir.join("A.mkv"), b"a").unwrap();
        std::fs::write(dir.join("B.MP4"), b"b").unwrap();
        std::fs::write(dir.join("C.srt"), b"c").unwrap();
        std::fs::write(dir.join("nested").join("D.mkv"), b"d").unwrap();
        let paths = folder_video_paths(&dir);
        let names: Vec<String> = paths
            .iter()
            .map(|p| {
                Path::new(p)
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(names, vec!["A.mkv", "B.MP4"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stability_across_polls_and_reset_on_change() {
        let mut obs: HashMap<String, Observation> = HashMap::new();
        let path = "D:/Media/new.mkv";
        observe(&mut obs, path, 100, 5_000, 0);
        observe(&mut obs, path, 100, 5_000, 1_000);
        // دو poll ثابت ولی هنوز زمان تثبیت تمام نشده
        assert!(!is_ready(&obs[path], 5_000), "زمان تثبیت کمتر از حداقل");
        observe(&mut obs, path, 100, 5_000, 10_000);
        assert!(is_ready(&obs[path], 10_000), "پایدار + تثبیت‌شده");
        // تغییر size → ریست کامل
        observe(&mut obs, path, 250, 5_000, 11_000);
        assert_eq!(obs[path].stable_polls, 1);
        assert_eq!(obs[path].first_seen_ms, 11_000);
        assert!(!is_ready(&obs[path], 11_000));
        // تغییر mtime هم ریست می‌کند
        observe(&mut obs, path, 250, 5_000, 12_000);
        observe(&mut obs, path, 250, 6_000, 13_000);
        assert_eq!(obs[path].stable_polls, 1);
        assert_eq!(obs[path].first_seen_ms, 13_000);
    }

    #[test]
    fn file_being_copied_is_never_submitted_prematurely() {
        // شبیه‌سازی کپی تدریجی: size در هر poll بزرگ‌تر می‌شود → هرگز ready
        let dir = unique_dir("copying");
        let video = dir.join("movie.mkv");
        let mut obs: HashMap<String, Observation> = HashMap::new();
        let mut submitted: HashSet<String> = HashSet::new();
        let mut status = empty_status();
        let submit_calls = std::cell::RefCell::new(Vec::<Vec<String>>::new());
        let mut submit = |paths: &[String]| -> Result<(), String> {
            submit_calls.borrow_mut().push(paths.to_vec());
            Ok(())
        };
        for i in 0..5usize {
            std::fs::write(&video, vec![0u8; (i + 1) * 1000]).unwrap();
            poll_once(
                &dir,
                &mut obs,
                &mut submitted,
                None,
                i as u64 * 1_000,
                &mut submit,
                &mut status,
            );
            // size در هر poll تغییر می‌کند → مشاهده ریست → هرگز ready نمی‌شود
            assert!(
                submit_calls.borrow().is_empty(),
                "فایل در حال کپی هرگز ارسال نمی‌شود"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---------------- poll_once سناریوها ----------------

    const NOW_STEP_MS: u64 = 12_000; // هر poll = ۱۲ ثانیه (پایداری + تثبیت در دو poll)

    fn advance(
        dir: &Path,
        obs: &mut HashMap<String, Observation>,
        submitted: &mut HashSet<String>,
        now: u64,
        submit: WatchSubmit<'_>,
        status: &mut WatchStatus,
    ) {
        poll_once(dir, obs, submitted, None, now, submit, status);
    }

    #[test]
    fn new_supported_file_is_discovered_and_submitted_once() {
        let dir = unique_dir("discover");
        std::fs::write(dir.join("Show.S01E01.mkv"), b"data").unwrap();
        let mut obs: HashMap<String, Observation> = HashMap::new();
        let mut submitted: HashSet<String> = HashSet::new();
        let mut status = empty_status();
        let calls = std::cell::RefCell::new(Vec::<Vec<String>>::new());
        let mut submit = |paths: &[String]| -> Result<(), String> {
            calls.borrow_mut().push(paths.to_vec());
            Ok(())
        };

        advance(
            &dir,
            &mut obs,
            &mut submitted,
            NOW_STEP_MS,
            &mut submit,
            &mut status,
        );
        assert!(calls.borrow().is_empty(), "poll اول فقط مشاهده است");
        assert_eq!(status.files.len(), 1);
        assert_eq!(status.files[0].state, WatchedFileState::Waiting);

        advance(
            &dir,
            &mut obs,
            &mut submitted,
            NOW_STEP_MS * 2,
            &mut submit,
            &mut status,
        );
        assert_eq!(
            calls.borrow().len(),
            1,
            "poll دوم: پایدار + تثبیت‌شده → ارسال"
        );
        assert_eq!(calls.borrow()[0].len(), 1);
        assert!(calls.borrow()[0][0].ends_with("Show.S01E01.mkv"));
        assert_eq!(status.submitted_count, 1);

        // poll سوم: تکرار ارسال ممنوع
        advance(
            &dir,
            &mut obs,
            &mut submitted,
            NOW_STEP_MS * 3,
            &mut submit,
            &mut status,
        );
        assert_eq!(calls.borrow().len(), 1, "فایل ارسال‌شده دوباره ارسال نمی‌شود");
        assert_eq!(status.files[0].state, WatchedFileState::Submitted);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unsupported_files_are_excluded() {
        let dir = unique_dir("unsupported");
        std::fs::write(dir.join("notes.txt"), b"x").unwrap();
        std::fs::write(dir.join("subs.srt"), b"1").unwrap();
        std::fs::write(dir.join("image.jpg"), b"y").unwrap();
        // زیرپوشه با نام ویدیویی — فقط سطح بالا، فقط فایل
        std::fs::create_dir_all(dir.join("movie.mkv")).unwrap();
        std::fs::write(dir.join("Real.mkv"), b"z").unwrap();
        let mut obs: HashMap<String, Observation> = HashMap::new();
        let mut submitted: HashSet<String> = HashSet::new();
        let mut status = empty_status();
        let calls = std::cell::RefCell::new(Vec::<Vec<String>>::new());
        let mut submit = |paths: &[String]| -> Result<(), String> {
            calls.borrow_mut().push(paths.to_vec());
            Ok(())
        };
        advance(
            &dir,
            &mut obs,
            &mut submitted,
            NOW_STEP_MS,
            &mut submit,
            &mut status,
        );
        advance(
            &dir,
            &mut obs,
            &mut submitted,
            NOW_STEP_MS * 2,
            &mut submit,
            &mut status,
        );
        assert_eq!(calls.borrow().len(), 1);
        assert!(
            calls.borrow()[0][0].ends_with("Real.mkv"),
            "فقط ویدیوی واقعی: {:?}",
            calls.borrow()[0]
        );
        assert_eq!(status.files.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn history_match_blocks_resubmission_size_is_identity() {
        let dir = unique_dir("history-dedup");
        let video = dir.join("Done.S01E01.mkv");
        std::fs::write(&video, b"payload").unwrap();
        // تاریخچهٔ موقت با رکورد مطابق همان مسیر+حجم
        let history_dir = unique_dir("history-dedup-hist");
        let mut input = crate::history::RecordRunInput {
            run_id: "run-hist".into(),
            auto_mode: true,
            retry_of: None,
            completed_at_ms: 1,
            duration_ms: 0,
            items: Vec::new(),
        };
        input.items.push(crate::history::RecordItemInput {
            video_path: video.to_string_lossy().into_owned(),
            video_file_name: "Done.S01E01.mkv".into(),
            status: crate::history::HistoryStatus::Success,
            reason: None,
            output_path: None,
            offset_seconds: None,
            hardsub_provenance: None,
            sync_strategy: None,
            failure_stage: None,
        });
        crate::history::record_run(&history_dir, &input).unwrap();

        let mut obs: HashMap<String, Observation> = HashMap::new();
        let mut submitted: HashSet<String> = HashSet::new();
        let mut status = empty_status();
        let calls = std::cell::RefCell::new(Vec::<Vec<String>>::new());
        let mut submit = |paths: &[String]| -> Result<(), String> {
            calls.borrow_mut().push(paths.to_vec());
            Ok(())
        };
        advance_with_history(
            &dir,
            &mut obs,
            &mut submitted,
            Some(&history_dir),
            NOW_STEP_MS,
            &mut submit,
            &mut status,
        );
        advance_with_history(
            &dir,
            &mut obs,
            &mut submitted,
            Some(&history_dir),
            NOW_STEP_MS * 2,
            &mut submit,
            &mut status,
        );
        assert!(
            calls.borrow().is_empty(),
            "فایل پردازش‌شدهٔ تاریخچه ارسال نمی‌شود"
        );
        assert_eq!(status.files[0].state, WatchedFileState::AlreadyProcessed);

        // تغییر حجم = فایل جدید → ارسال انجام می‌شود
        std::fs::write(&video, b"payload-changed-size").unwrap();
        // observation قدیمی با حجم قدیمی prune/reset می‌شود (size عوض شده → ریست)
        advance_with_history(
            &dir,
            &mut obs,
            &mut submitted,
            Some(&history_dir),
            NOW_STEP_MS * 3,
            &mut submit,
            &mut status,
        );
        advance_with_history(
            &dir,
            &mut obs,
            &mut submitted,
            Some(&history_dir),
            NOW_STEP_MS * 4,
            &mut submit,
            &mut status,
        );
        assert_eq!(
            calls.borrow().len(),
            1,
            "فایل تغییر‌یافته دوباره ویدیوی جدید است"
        );
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&history_dir);
    }

    fn advance_with_history(
        dir: &Path,
        obs: &mut HashMap<String, Observation>,
        submitted: &mut HashSet<String>,
        history_dir: Option<&Path>,
        now: u64,
        submit: WatchSubmit<'_>,
        status: &mut WatchStatus,
    ) {
        poll_once(dir, obs, submitted, history_dir, now, submit, status);
    }

    #[test]
    fn admission_conflict_retries_next_poll_without_marking_processed() {
        let dir = unique_dir("busy");
        std::fs::write(dir.join("Wait.mkv"), b"data").unwrap();
        let mut obs: HashMap<String, Observation> = HashMap::new();
        let mut submitted: HashSet<String> = HashSet::new();
        let mut status = empty_status();
        let calls = std::cell::RefCell::new(Vec::<Vec<String>>::new());
        let mut submit = |paths: &[String]| -> Result<(), String> {
            calls.borrow_mut().push(paths.to_vec());
            Err("یک pipeline در حال اجراست؛ صبر کنید تا تمام شود.".into())
        };
        advance(
            &dir,
            &mut obs,
            &mut submitted,
            NOW_STEP_MS,
            &mut submit,
            &mut status,
        );
        advance(
            &dir,
            &mut obs,
            &mut submitted,
            NOW_STEP_MS * 2,
            &mut submit,
            &mut status,
        );
        assert_eq!(calls.borrow().len(), 1);
        // فایل «پردازش‌شده» علامت نخورده — poll بعدی دوباره تلاش می‌کند
        advance(
            &dir,
            &mut obs,
            &mut submitted,
            NOW_STEP_MS * 3,
            &mut submit,
            &mut status,
        );
        assert_eq!(
            calls.borrow().len(),
            2,
            "تعارض admission در poll بعدی retry می‌شود"
        );
        assert!(status.last_error.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn deleted_file_is_pruned_without_submission() {
        let dir = unique_dir("deleted");
        let video = dir.join("Gone.mkv");
        std::fs::write(&video, b"data").unwrap();
        let mut obs: HashMap<String, Observation> = HashMap::new();
        let mut submitted: HashSet<String> = HashSet::new();
        let mut status = empty_status();
        let calls = std::cell::RefCell::new(Vec::<Vec<String>>::new());
        let mut submit = |paths: &[String]| -> Result<(), String> {
            calls.borrow_mut().push(paths.to_vec());
            Ok(())
        };
        advance(
            &dir,
            &mut obs,
            &mut submitted,
            NOW_STEP_MS,
            &mut submit,
            &mut status,
        );
        assert_eq!(obs.len(), 1);
        // حذف بین cycleها — prune بدون ارسال
        std::fs::remove_file(&video).unwrap();
        advance(
            &dir,
            &mut obs,
            &mut submitted,
            NOW_STEP_MS * 2,
            &mut submit,
            &mut status,
        );
        assert!(calls.borrow().is_empty());
        assert!(obs.is_empty(), "observation فایل حذف‌شده prune می‌شود");
        assert!(status.files.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn folder_deletion_is_graceful_and_recovers() {
        let dir = unique_dir("folder-gone");
        std::fs::write(dir.join("A.mkv"), b"data").unwrap();
        let mut obs: HashMap<String, Observation> = HashMap::new();
        let mut submitted: HashSet<String> = HashSet::new();
        let mut status = empty_status();
        let calls = std::cell::RefCell::new(Vec::<Vec<String>>::new());
        let mut submit = |paths: &[String]| -> Result<(), String> {
            calls.borrow_mut().push(paths.to_vec());
            Ok(())
        };
        advance(
            &dir,
            &mut obs,
            &mut submitted,
            NOW_STEP_MS,
            &mut submit,
            &mut status,
        );
        // پوشه حذف می‌شود
        let _ = std::fs::remove_dir_all(&dir);
        advance(
            &dir,
            &mut obs,
            &mut submitted,
            NOW_STEP_MS * 2,
            &mut submit,
            &mut status,
        );
        assert!(calls.borrow().is_empty());
        assert!(status
            .last_error
            .as_deref()
            .unwrap()
            .contains("خواندن پوشه"));
        // scan ناموفق آخرین scan موفق را از بین نمی‌برد (last_error علت را می‌گوید)
        assert_eq!(status.last_scan_ms, Some(NOW_STEP_MS));
        // پوشه برمی‌گردد — ادامهٔ کار بدون panic
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("A.mkv"), b"data").unwrap();
        advance(
            &dir,
            &mut obs,
            &mut submitted,
            NOW_STEP_MS * 3,
            &mut submit,
            &mut status,
        );
        advance(
            &dir,
            &mut obs,
            &mut submitted,
            NOW_STEP_MS * 4,
            &mut submit,
            &mut status,
        );
        assert_eq!(calls.borrow().len(), 1, "بازگشت پوشه → جریان عادی");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn one_submission_per_cycle_when_batch_appears() {
        let dir = unique_dir("batch");
        for name in ["A.mkv", "B.mkv", "C.mkv"] {
            std::fs::write(dir.join(name), b"data").unwrap();
        }
        let mut obs: HashMap<String, Observation> = HashMap::new();
        let mut submitted: HashSet<String> = HashSet::new();
        let mut status = empty_status();
        let calls = std::cell::RefCell::new(Vec::<Vec<String>>::new());
        let mut submit = |paths: &[String]| -> Result<(), String> {
            calls.borrow_mut().push(paths.to_vec());
            Ok(())
        };
        advance(
            &dir,
            &mut obs,
            &mut submitted,
            NOW_STEP_MS,
            &mut submit,
            &mut status,
        );
        advance(
            &dir,
            &mut obs,
            &mut submitted,
            NOW_STEP_MS * 2,
            &mut submit,
            &mut status,
        );
        assert_eq!(
            calls.borrow().len(),
            1,
            "در هر cycle حداکثر یکی (pipeline تک‌اسلات)"
        );
        assert_eq!(
            status
                .files
                .iter()
                .filter(|f| f.state == WatchedFileState::Submitted)
                .count(),
            1
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(windows)]
    fn symlinked_video_is_never_followed() {
        let dir = unique_dir("symlink");
        let outside = unique_dir("symlink-outside");
        let target = outside.join("target.mkv");
        std::fs::write(&target, b"secret").unwrap();
        let link = dir.join("link.mkv");
        match std::os::windows::fs::symlink_file(&target, &link) {
            Ok(()) => {
                let mut obs: HashMap<String, Observation> = HashMap::new();
                let mut submitted: HashSet<String> = HashSet::new();
                let mut status = empty_status();
                let calls = std::cell::RefCell::new(Vec::<Vec<String>>::new());
                let mut submit = |paths: &[String]| -> Result<(), String> {
                    calls.borrow_mut().push(paths.to_vec());
                    Ok(())
                };
                advance(
                    &dir,
                    &mut obs,
                    &mut submitted,
                    NOW_STEP_MS,
                    &mut submit,
                    &mut status,
                );
                advance(
                    &dir,
                    &mut obs,
                    &mut submitted,
                    NOW_STEP_MS * 2,
                    &mut submit,
                    &mut status,
                );
                assert!(calls.borrow().is_empty(), "symlink هرگز دنبال/ارسال نمی‌شود");
                assert!(obs.is_empty(), "symlink اصلاً ردیابی نمی‌شود");
            }
            Err(err) => {
                // ساخت symlink روی ویندوز privilege می‌خواهد — بدون آن، خودِ
                // منطق skip با تست واحد is_link_or_reparse پوشش داده می‌شود
                crate::logging::warn(
                    "watch-test",
                    &format!("ساخت symlink ممکن نشد (privilege): {err}"),
                );
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&outside);
    }

    // ---------------- سیگنال توقف ----------------

    #[test]
    fn stop_signal_wakes_immediately_and_thread_exits() {
        let stop = Arc::new(StopSignal::new());
        let stop2 = Arc::clone(&stop);
        let handle = std::thread::spawn(move || {
            // شبیه‌سازی حلقه با interval طولانی — توقف باید فوری باشد
            let _ = stop2.wait_timeout(Duration::from_secs(60));
            stop2.is_stopped()
        });
        std::thread::sleep(Duration::from_millis(100));
        let started = std::time::Instant::now();
        stop.stop();
        let exited = handle.join().unwrap();
        assert!(exited);
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "توقف باید فوری باشد"
        );
    }

    #[test]
    fn stop_signal_times_out_without_stop() {
        let stop = StopSignal::new();
        let started = std::time::Instant::now();
        assert!(!stop.wait_timeout(Duration::from_millis(120)));
        assert!(started.elapsed() >= Duration::from_millis(100));
    }

    #[test]
    fn watch_loop_stops_promptly_and_reports_inactive() {
        let dir = unique_dir("loop");
        let loop_dir = dir.clone();
        let status_arc = Arc::new(Mutex::new(WatchStatus::default()));
        let stop = Arc::new(StopSignal::new());
        let stop2 = Arc::clone(&stop);
        let status2 = Arc::clone(&status_arc);
        let mut submit = |_: &[String]| -> Result<(), String> { Ok(()) };
        let handle = std::thread::spawn(move || {
            run_watch_loop(loop_dir, 1, status2, stop2, None, &mut submit);
        });
        std::thread::sleep(Duration::from_millis(300));
        assert!(status_arc.lock().unwrap().active, "حلقه فعال است");
        stop.stop();
        handle.join().unwrap();
        assert!(
            !status_arc.lock().unwrap().active,
            "پس از توقف، active=false"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---------------- status serialization ----------------

    #[test]
    fn status_and_states_serialize_camel_case() {
        let status = WatchStatus {
            enabled: true,
            active: true,
            folder: Some("D:/Watch".into()),
            poll_interval_secs: 60,
            last_scan_ms: Some(123),
            last_error: None,
            submitted_count: 2,
            files: vec![WatchedFileInfo {
                name: "a.mkv".into(),
                path: "D:/Watch/a.mkv".into(),
                size: 10,
                stable_polls: 2,
                state: WatchedFileState::Waiting,
            }],
        };
        let value = serde_json::to_value(&status).unwrap();
        assert_eq!(value["pollIntervalSecs"], 60);
        assert_eq!(value["submittedCount"], 2);
        assert_eq!(value["files"][0]["state"], "waiting");
        assert_eq!(value["lastScanMs"], 123);
    }
}
