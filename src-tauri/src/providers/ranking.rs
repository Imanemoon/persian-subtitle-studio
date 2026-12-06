//! رتبه‌بندی منابع زیرنویس — وزن پایهٔ قطعی + آمار چرخشی محدود.
//!
//! اصول:
//! - **همیشه قطعی و توضیح‌پذیر**: وزن = وزن پایهٔ ثابت هر منبع (پوشش فارسی،
//!   پوشش سریال/فیلم، پایداری) + تأثیر محدود آمار اخیر. هیچ ML و هیچ عدد
//!   ابهام‌آمیزی نیست.
//! - **محدود و بدون حذف دائمی**: تأثیر آمار با clamp ±۰٫۲۵ بسته شده و کف
//!   وزن ۰٫۳۵ دارد — منبعی با بدترین آمار هم در چرخش می‌ماند، فقط آخر می‌رود.
//! - **پیش‌فرض قطعی در نبود داده**: منابع تازه‌نصب بدون هیچ آماری همان ترتیب
//!   پیش‌فرض را می‌گیرند (`DEFAULT_PROVIDER_ORDER`).
//! - آمار فقط در همین فایل JSON زیر دادهٔ برنامه persist می‌شود (atomic) و
//!   هرگز به UI/تنظیمات کاربر نشت نمی‌کند.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::DEFAULT_PROVIDER_ORDER;

/// فایل آمار زیر دادهٔ برنامه.
const STATS_FILE: &str = "provider-stats.json";

/// α میانگین متحرک نمایی — هر نتیجه جدید وزن بیشتری از گذشته می‌گیرد.
const EWMA_ALPHA: f64 = 0.35;

/// مقدار خنثی ewma_success وقتی داده‌ای نیست — هم‌ارز ۶۰٪ موفقیت.
const NEUTRAL_SUCCESS: f64 = 0.6;

/// بازهٔ مجاز تأثیر آمار روی وزن پایه — بدون حذف دائمی.
const BONUS_RANGE: f64 = 0.25;
const PENALTY_FLOOR: f64 = 0.35;

/// وزن پایهٔ هر منبع — قوی‌تر اول. تعیین‌کنندهٔ ترتیب در نبود آمار.
fn base_weight(provider: &str) -> f64 {
    match provider {
        // SubSource: منبع اصلی فارسی، دانلود batch پایدار؛ کلید اختیاری است
        // ولی سرویس ممکن است اجرای ناشناس را با 401 رد کند (صادقانه گزارش می‌شود).
        "subsource" => 0.95,
        // Podnapisi: کلید-آزاد، پوشش جهانی فیلم+سریال، API مستند
        "podnapisi" => 0.90,
        // OpenSubtitles: بزرگ‌ترین آرشیو، کلید رایگان لازم دارد
        "opensubtitles" => 0.85,
        // SubDL: کلید رایگان لازم دارد، پوشش خوب سریال
        "subdl" => 0.80,
        // منبع ناشناخته — آخرِ صف، نه حذف
        _ => 0.5,
    }
}

/// یک نتیجهٔ ثبت‌شده برای یک منبع.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderOutcome {
    /// زیرنویس از این منبع انتخاب و با موفقیت جانمایی شد
    Success,
    /// جست‌وجو موفق بود ولی نتیجهٔ قابل‌استفاده نداشت (پوشش این عنوان)
    NoResults,
    /// محدودیت نرخ سرویس
    RateLimited,
    /// خطای دیگر (شبکه/سرعت/پاسخ بد/کلید)
    Failure,
}

/// آمار چرخشی یک منبع.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProviderStat {
    pub attempts: u64,
    pub successes: u64,
    /// میانگین متحرک موفقیت ۰..۱ — شاخص رتبه‌بندی
    pub ewma_success: f64,
    /// میانگین متحرک زمان پاسخ (ms) — فقط برای توضیح‌پذیری لاگ
    pub ewma_ms: f64,
    /// آخرین نتیجه — برای جریمهٔ محدودِ RateLimit/خطا
    pub last_outcome: Option<String>,
    pub updated_at_ms: u64,
}

impl Default for ProviderStat {
    fn default() -> Self {
        Self {
            attempts: 0,
            successes: 0,
            ewma_success: NEUTRAL_SUCCESS,
            ewma_ms: 0.0,
            last_outcome: None,
            updated_at_ms: 0,
        }
    }
}

/// مخزن آمار همهٔ منابع — JSON ساده و اتمیک زیر دادهٔ برنامه.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProviderStats {
    pub providers: HashMap<String, ProviderStat>,
}

impl ProviderStats {
    fn stat(&mut self, provider: &str) -> &mut ProviderStat {
        self.providers.entry(provider.to_string()).or_default()
    }

    /// ثبت یک نتیجه — EWMA با α ثابت؛ بدون انفجار داده (سرورها ثابت‌اند).
    pub fn record(&mut self, provider: &str, outcome: ProviderOutcome, elapsed_ms: u64) {
        let stat = self.stat(provider);
        stat.attempts += 1;
        let success_value = match outcome {
            ProviderOutcome::Success => 1.0,
            ProviderOutcome::NoResults => 0.3, // پوشش این عنوان نداشت — جریمهٔ ملایم
            ProviderOutcome::RateLimited => 0.0,
            ProviderOutcome::Failure => 0.0,
        };
        stat.ewma_success = EWMA_ALPHA * success_value + (1.0 - EWMA_ALPHA) * stat.ewma_success;
        if stat.ewma_ms == 0.0 {
            stat.ewma_ms = elapsed_ms as f64;
        } else {
            stat.ewma_ms = EWMA_ALPHA * elapsed_ms as f64 + (1.0 - EWMA_ALPHA) * stat.ewma_ms;
        }
        stat.last_outcome = Some(
            match outcome {
                ProviderOutcome::Success => "success",
                ProviderOutcome::NoResults => "noResults",
                ProviderOutcome::RateLimited => "rateLimited",
                ProviderOutcome::Failure => "failure",
            }
            .to_string(),
        );
        stat.updated_at_ms = now_epoch_ms();
    }

    /// وزن مؤثر یک منبع — پایه + تأثیر محدود آمار؛ همیشه ۰٫۳۵..۱٫۰.
    pub fn effective_weight(&self, provider: &str) -> f64 {
        let base = base_weight(provider);
        let Some(stat) = self.providers.get(provider) else {
            return base; // بدون دادهٔ تاریخی — پیش‌فرض قطعی
        };
        let bonus = ((stat.ewma_success - NEUTRAL_SUCCESS) * 0.8).clamp(-BONUS_RANGE, BONUS_RANGE);
        let rate_penalty = if stat.last_outcome.as_deref() == Some("rateLimited") {
            0.15
        } else {
            0.0
        };
        (base + bonus - rate_penalty).clamp(PENALTY_FLOOR, 1.0)
    }

    /// ترتیب قطعی منابعِ فعال این اجرا — قوی‌تر اول؛ tie → ترتیب پیش‌فرض.
    pub fn ranked_order(&self, available: &[&str]) -> Vec<String> {
        let mut scored: Vec<(String, f64, usize)> = available
            .iter()
            .enumerate()
            .map(|(i, p)| ((*p).to_string(), self.effective_weight(p), i))
            .collect();
        scored.sort_by(|a, b| {
            b.1.partial_cmp(&a.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                // tie: ترتیب پیش‌فرض قطعی — هیچ‌چیز نامشخص نمی‌ماند
                .then_with(|| default_order_index(&a.0).cmp(&default_order_index(&b.0)))
                .then_with(|| a.2.cmp(&b.2))
        });
        scored.into_iter().map(|(name, _, _)| name).collect()
    }
}

fn default_order_index(provider: &str) -> usize {
    DEFAULT_PROVIDER_ORDER
        .iter()
        .position(|p| *p == provider)
        .unwrap_or(usize::MAX)
}

fn now_epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// مسیر فایل آمار زیر پوشهٔ داده.
pub fn stats_file_path(data_dir: &Path) -> PathBuf {
    data_dir.join(STATS_FILE)
}

/// بارگذاری آمار — فایل غایب/خراب → پیش‌فرض خالی (هیچ panic و هیچ از دست رفتنی).
pub fn load_stats(data_dir: &Path) -> ProviderStats {
    let path = stats_file_path(data_dir);
    match std::fs::read(&path) {
        Ok(bytes) => match serde_json::from_slice::<ProviderStats>(&bytes) {
            Ok(stats) => stats,
            Err(err) => {
                crate::logging::warn(
                    "providers",
                    &format!("فایل آمار منابع خوانا نبود ({err}) — آمار صفر شروع می‌شود"),
                );
                ProviderStats::default()
            }
        },
        Err(_) => ProviderStats::default(),
    }
}

/// ذخیرهٔ اتمیک آمار — tmp + rename؛ شکست فقط لاگ می‌شود (آمار حیاتی نیست).
pub fn save_stats(data_dir: &Path, stats: &ProviderStats) {
    let path = stats_file_path(data_dir);
    if let Err(e) = std::fs::create_dir_all(data_dir) {
        crate::logging::warn("providers", &format!("ساخت پوشهٔ دادهٔ آمار: {e}"));
        return;
    }
    let tmp = data_dir.join(format!("{STATS_FILE}.tmp"));
    match serde_json::to_vec_pretty(stats)
        .map_err(|e| e.to_string())
        .and_then(|data| std::fs::write(&tmp, &data).map_err(|e| e.to_string()))
        .and_then(|_| std::fs::rename(&tmp, &path).map_err(|e| e.to_string()))
    {
        Ok(()) => {}
        Err(err) => {
            let _ = std::fs::remove_file(&tmp);
            crate::logging::warn("providers", &format!("ذخیرهٔ آمار منابع ناموفق بود: {err}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stats_with(provider: &str, outcome: ProviderOutcome, times: usize) -> ProviderStats {
        let mut stats = ProviderStats::default();
        for _ in 0..times {
            stats.record(provider, outcome, 500);
        }
        stats
    }

    #[test]
    fn empty_stats_give_deterministic_default_order() {
        let order = ProviderStats::default().ranked_order(&[
            "opensubtitles",
            "subdl",
            "subsource",
            "podnapisi",
        ]);
        assert_eq!(
            order,
            vec!["subsource", "podnapisi", "opensubtitles", "subdl"]
        );
    }

    #[test]
    fn success_history_lifts_provider_but_stays_bounded() {
        let stats = stats_with("subdl", ProviderOutcome::Success, 6);
        let weight = stats.effective_weight("subdl");
        // پایهٔ subdl = 0.8 + حداکثر bonus 0.25 — هرگز از 1.0 و از سقف بازه بیرون نمی‌رود
        assert!(weight <= 0.8 + BONUS_RANGE + 1e-9, "{weight}");
        assert!(weight > 0.8, "تاریخ موفق باید بالا ببرد: {weight}");
        // subdl با آمار عالی از podnapisiِ بی‌آمار جلو می‌زند؛ تأثیر آمار
        // محدود است ولی می‌تواند اختلاف نزدیک وزن پایه را جبران کند.
        let order = stats.ranked_order(&["podnapisi", "subdl"]);
        assert_eq!(order[0], "subdl");
        let order2 = stats.ranked_order(&["subdl", "subsource"]);
        assert_eq!(order2[0], "subdl", "تاریخ عالی رتبهٔ اول را می‌گیرد");
        assert!(
            stats.effective_weight("subdl") <= 1.0 + 1e-9,
            "وزن هرگز از ۱ بیشتر نمی‌شود"
        );
    }

    #[test]
    fn failures_lower_provider_but_never_exclude_it() {
        let stats = stats_with("podnapisi", ProviderOutcome::Failure, 8);
        let weight = stats.effective_weight("podnapisi");
        // کف ۰٫۳۵ — منبع همیشه در چرخش می‌ماند
        assert!(weight >= PENALTY_FLOOR, "{weight}");
        let order = stats.ranked_order(&["podnapisi", "subsource", "opensubtitles", "subdl"]);
        assert_eq!(order.len(), 4, "هیچ منبعی حذف نمی‌شود");
        assert_eq!(order[3], "podnapisi", "ضعیف‌تر آخر می‌رود، نه حذف");
        // حتی با بدترین آمار ممکن، بعد از چند نتیجهٔ موفق دوباره بالا می‌آید
        let mut stats2 = stats;
        for _ in 0..6 {
            stats2.record("podnapisi", ProviderOutcome::Success, 500);
        }
        let order2 = stats2.ranked_order(&["podnapisi", "subsource", "opensubtitles", "subdl"]);
        assert!(
            order2.iter().position(|p| p == "podnapisi").unwrap() < 3,
            "EWMA بازگشت‌پذیر است — حذف دائمی وجود ندارد"
        );
    }

    #[test]
    fn rate_limit_penalizes_once_and_is_recorded() {
        let mut stats = ProviderStats::default();
        stats.record("opensubtitles", ProviderOutcome::RateLimited, 120);
        assert_eq!(
            stats.providers["opensubtitles"].last_outcome.as_deref(),
            Some("rateLimited")
        );
        let penalized = stats.effective_weight("opensubtitles");
        let mut stats2 = stats.clone();
        stats2.record("opensubtitles", ProviderOutcome::Success, 120);
        let recovered = stats2.effective_weight("opensubtitles");
        assert!(recovered > penalized, "نتیجهٔ بعدی جریمهٔ قبلی را عوض می‌کند");
    }

    #[test]
    fn no_results_penalizes_mildly_not_like_failure() {
        let mut no_results = stats_with("subdl", ProviderOutcome::NoResults, 4);
        no_results.record("subdl", ProviderOutcome::NoResults, 300);
        let mut failures = stats_with("subdl", ProviderOutcome::Failure, 4);
        failures.record("subdl", ProviderOutcome::Failure, 300);
        assert!(
            no_results.effective_weight("subdl") > failures.effective_weight("subdl"),
            "بدون نتیجه ≠ شکست — پوشش عنوان است، نه خرابی"
        );
    }

    #[test]
    fn unknown_provider_gets_base_weight_and_last_rank() {
        let stats = ProviderStats::default();
        assert!((stats.effective_weight("mystery") - 0.5).abs() < 1e-9);
        let order = stats.ranked_order(&["mystery", "subsource"]);
        assert_eq!(order, vec!["subsource", "mystery"]);
    }

    #[test]
    fn stats_roundtrip_through_disk() {
        let dir = std::env::temp_dir().join(format!(
            "subsync-ranking-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut stats = ProviderStats::default();
        stats.record("podnapisi", ProviderOutcome::Success, 480);
        stats.record("podnapisi", ProviderOutcome::Success, 520);
        stats.record("subdl", ProviderOutcome::RateLimited, 90);
        save_stats(&dir, &stats);
        let loaded = load_stats(&dir);
        assert_eq!(
            loaded.providers["podnapisi"].attempts, 2,
            "آمار باید atomic و کامل برگردد"
        );
        assert!(
            (loaded.providers["podnapisi"].ewma_success
                - stats.providers["podnapisi"].ewma_success)
                .abs()
                < 1e-9
        );
        assert!(
            !dir.join("provider-stats.json.tmp").exists(),
            "tmp باقی نمی‌ماند"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_stats_file_loads_empty_not_panic() {
        let dir = std::env::temp_dir().join(format!(
            "subsync-ranking-corrupt-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("provider-stats.json"), b"{not json").unwrap();
        let loaded = load_stats(&dir);
        assert!(loaded.providers.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
