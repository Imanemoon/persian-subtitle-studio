//! فضای موقت واحدِ برنامه.
//!
//! همهٔ آثار موقتِ عملیات (staging دانلود، workspace تشخیص هاردساب و…)
//! زیر یک ریشهٔ ثابت ساخته می‌شوند:
//!
//! `%LOCALAPPDATA%\SubSync Studio\Temp`
//!
//! هر پوشهٔ موقت یک فایل نشانه (`.subsync-studio-temp`) دارد تا پاک‌سازی
//! خودکار فقط مسیرهایی را حذف کند که مالکیتشان قطعی است. پوشه‌های قدیمی‌تر از
//! حد آستانه در شروع اجرا پاک می‌شوند؛ هیچ مسیر ناشناسی حذف نمی‌شود.
//!
//! برای تست/E2E می‌توان با `SUBSYNC_TEMP_ROOT` ریشه را ایزوله کرد.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::logging;

/// نام فایل نشانهٔ مالکیت — فقط پوشه‌های دارای این فایل قابل پاک‌سازی خودکارند.
pub const MARKER_FILE: &str = ".subsync-studio-temp";
/// نسخهٔ قالب نشانه؛ تغییر ناسازگار باید قدیمی‌ها را ناشناخته کند.
const MARKER_VERSION: &str = "subsync-studio-temp-v1";

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// ریشهٔ فضای موقت برنامه — قابل override برای تست و E2E.
pub fn root() -> PathBuf {
    if let Some(path) = std::env::var_os("SUBSYNC_TEMP_ROOT") {
        if !path.is_empty() {
            return PathBuf::from(path);
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        if !local.is_empty() {
            return PathBuf::from(local).join("SubSync Studio").join("Temp");
        }
    }
    std::env::temp_dir().join("SubSync Studio").join("Temp")
}

/// ریشه را می‌سازد و برمی‌گرداند.
pub fn ensure_root() -> Result<PathBuf, String> {
    let root = root();
    std::fs::create_dir_all(&root)
        .map_err(|e| format!("ساخت فضای موقت برنامه ناموفق بود ({}): {e}", root.display()))?;
    Ok(root)
}

/// شناسهٔ یکتای سبک برای نام پوشه.
fn unique_token() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{nanos:x}-{n:x}-{}", std::process::id())
}

/// ساخت پوشهٔ موقتِ جدید با نشانهٔ مالکیت.
///
/// پوشه از قبل نباید وجود داشته باشد. در صورت شکست ساخت نشانه، پوشهٔ نیمه‌کاره
/// حذف می‌شود تا چیزی بدون مالکیت باقی نماند.
pub fn create_dir(prefix: &str) -> Result<PathBuf, String> {
    let base = ensure_root()?;
    create_dir_in(&base, prefix)
}

/// همان `create_dir` روی ریشهٔ مشخص — برای تست بدون تغییر env سراسری.
pub fn create_dir_in(base: &Path, prefix: &str) -> Result<PathBuf, String> {
    std::fs::create_dir_all(base)
        .map_err(|e| format!("ساخت ریشهٔ موقت ناموفق بود ({}): {e}", base.display()))?;
    for _ in 0..16 {
        let dir = base.join(format!("{prefix}{}", unique_token()));
        match std::fs::create_dir(&dir) {
            Ok(()) => {
                if let Err(e) = write_marker(&dir) {
                    let _ = std::fs::remove_dir_all(&dir);
                    return Err(e);
                }
                return Ok(dir);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(format!(
                    "ساخت پوشهٔ موقت ناموفق بود ({}): {e}",
                    dir.display()
                ))
            }
        }
    }
    Err("ساخت پوشهٔ موقت یکتا ناموفق بود".into())
}

/// نوشتن فایل نشانه در پوشهٔ موقت — مالکیت صریح برنامه.
pub fn write_marker(dir: &Path) -> Result<(), String> {
    let body = format!(
        "{MARKER_VERSION}\npid={}\ncreated_ms={}\n",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    );
    std::fs::write(dir.join(MARKER_FILE), body)
        .map_err(|e| format!("نوشتن نشانهٔ فضای موقت ناموفق بود ({}): {e}", dir.display()))
}

/// آیا این پوشه به‌طور قطعی متعلق به برنامه است؟
pub fn is_owned_dir(dir: &Path) -> bool {
    let marker = dir.join(MARKER_FILE);
    let Ok(text) = std::fs::read_to_string(&marker) else {
        return false;
    };
    text.lines().next() == Some(MARKER_VERSION)
}

/// پاک‌سازی امن پوشه‌های کهنهٔ زیر ریشهٔ موقت.
///
/// فقط پوشه‌های هم‌سطح ریشه که نشانهٔ معتبر دارند و از `max_age` قدیمی‌ترند
/// حذف می‌شوند. پوشه‌های خالیِ بدون نشانه هم (مثلاً پس از crash بین ساخت و
/// نوشتن نشانه) فقط اگر واقعاً خالی باشند حذف می‌شوند.
pub fn cleanup_stale(max_age: Duration) -> CleanupReport {
    cleanup_stale_in(&root(), max_age)
}

/// همان پاک‌سازی کهنه روی ریشهٔ مشخص — برای تست.
pub fn cleanup_stale_in(root: &Path, max_age: Duration) -> CleanupReport {
    let Ok(entries) = std::fs::read_dir(root) else {
        return CleanupReport::default();
    };
    let now = SystemTime::now();
    let mut report = CleanupReport::default();
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_dir() || meta.file_type().is_symlink() {
            continue;
        }
        let owned = is_owned_dir(&path);
        let stale = owned
            && meta
                .modified()
                .ok()
                .and_then(|m| now.duration_since(m).ok())
                .map(|age| age >= max_age)
                .unwrap_or(false);
        if stale {
            match std::fs::remove_dir_all(&path) {
                Ok(()) => report.removed += 1,
                Err(e) => report.failed.push((path, e.to_string())),
            }
            continue;
        }
        // پوشهٔ کاملاً خالی و بدون نشانه — بازماندهٔ crash پیش از نوشتن نشانه
        // فقط اگر نامش الگوی موقت خودِ برنامه را داشته باشد (مالکیت مثبت).
        let name = entry.file_name().to_string_lossy().to_string();
        let known_prefix = name.starts_with("_subsource_batch_") || name.starts_with("subsync-");
        if !owned && known_prefix {
            let empty = std::fs::read_dir(&path)
                .map(|mut it| it.next().is_none())
                .unwrap_or(false);
            if empty {
                match std::fs::remove_dir(&path) {
                    Ok(()) => report.removed += 1,
                    Err(e) => report.failed.push((path, e.to_string())),
                }
            }
        }
    }
    if report.removed > 0 || !report.failed.is_empty() {
        logging::info(
            "temp",
            &format!(
                "پاک‌سازی فضای موقت: {} پوشه حذف شد، {} مورد ناموفق",
                report.removed,
                report.failed.len()
            ),
        );
    }
    report
}

/// پاک‌سازی یک پوشهٔ موقتِ مشخص — فقط با نشانهٔ معتبر و نام شناخته‌شده.
///
/// برای پوشه‌های staging، همین تابع مالکیت را دوباره بررسی می‌کند تا هیچ
/// مسیر ناشناسی به‌صورت بازگشتی حذف نشود.
pub fn remove_owned_dir(dir: &Path, prefix: &str) -> Result<(), String> {
    let name = dir
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    if !name.starts_with(prefix) {
        return Err(format!(
            "نام پوشه «{}» الگوی موقت برنامه را ندارد",
            dir.display()
        ));
    }
    if !is_owned_dir(dir) {
        return Err(format!(
            "مالکیت پوشه «{}» تأیید نشد — حذف انجام نشد",
            dir.display()
        ));
    }
    std::fs::remove_dir_all(dir)
        .map_err(|e| format!("حذف پوشهٔ موقت «{}» ناموفق بود: {e}", dir.display()))
}

#[derive(Debug, Default)]
pub struct CleanupReport {
    pub removed: usize,
    pub failed: Vec<(PathBuf, String)>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn isolated_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "subsync-temp-root-{tag}-{}-{}",
            std::process::id(),
            unique_token()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn creates_owned_dir_and_removes_only_with_marker() {
        let root = isolated_root("owned");
        let owned = create_dir_in(&root, "_subsource_batch_").unwrap();
        assert!(is_owned_dir(&owned));
        assert!(owned.starts_with(&root));
        let foreign = root.join("_subsource_batch_foreign");
        std::fs::create_dir_all(&foreign).unwrap();
        assert!(!is_owned_dir(&foreign));
        assert!(remove_owned_dir(&foreign, "_subsource_batch_").is_err());
        assert!(foreign.is_dir());
        remove_owned_dir(&owned, "_subsource_batch_").unwrap();
        assert!(!owned.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn stale_cleanup_is_age_and_marker_gated() {
        let root = isolated_root("stale");
        let fresh = create_dir_in(&root, "_subsource_batch_").unwrap();
        let foreign = root.join("foreign-dir");
        std::fs::create_dir_all(&foreign).unwrap();
        // پوشهٔ مالکیت‌دار تازه نباید حذف شود
        let report = cleanup_stale_in(&root, Duration::from_secs(3600));
        assert_eq!(report.removed, 0);
        assert!(fresh.is_dir());
        assert!(foreign.is_dir());
        // با آستانهٔ صفر، فقط پوشهٔ دارای نشانه حذف می‌شود
        let report = cleanup_stale_in(&root, Duration::ZERO);
        assert_eq!(report.removed, 1);
        assert!(!fresh.exists());
        assert!(foreign.is_dir());
        let _ = std::fs::remove_dir_all(&root);
    }
}
