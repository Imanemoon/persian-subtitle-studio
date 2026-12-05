//! معماری چندمنبعهٔ جست‌وجوی زیرنویس — فاز ۴.
//!
//! قراردادها:
//! - هر Provider نتایج را به مدل استاندارد `NormalizedSubtitleResult`
//!   تبدیل می‌کند؛ فیلدی که منبع نمی‌دهد هرگز حدس زده نمی‌شود (Option).
//! - شکست یک Provider گزارش می‌شود ولی نتیجهٔ Provider دیگر را از بین
//!   نمی‌برد — orchestrator خطاها را per-provider جمع می‌کند.
//! - امتیازدهی با قراردادهای موجود پروژه: تطبیق فصل/قسمت از
//!   `scanner::naming::parse_episode_identity`، tier کیفیت از همان
//!   ترتیب `archive::matching::quality_of`. زیر آستانه → NeedsReview.
//! - HTTP از یک seam تزریقی می‌آید (`HttpFetchKind`) — تست‌ها هرگز شبکه
//!   نمی‌زنند؛ production همان `ureq_fetch` است (timeout دار، بدون retry).
//! - منابع: Podnapisi (کلید-آزاد)، OpenSubtitles و SubDL (کلید اختیاری در
//!   Credential Manager). ترتیب جست‌وجو از `ranking` می‌آید: وزن پایهٔ ثابت
//!   + آمار محدود اخیر؛ هیچ منبعی حذف دائمی نمی‌شود.
//!
//! جایگاه در pipeline: مرحلهٔ `ProviderSearch` بعد از آرشیوها فقط برای
//! ویدیوهایی که هنوز زیرنویسی ندارند؛ SubSource قبلاً در S5 batch اجرا
//! شده و گزارشش به همین orchestrator پاس می‌شود.

pub mod opensubtitles;
pub mod podnapisi;
pub mod ranking;
pub mod subdl;

use std::io::Read;

use serde::{Deserialize, Serialize};

use crate::scanner::naming::clean_show_name;

// ---------------------------------------------------------------------
// seam HTTP یکتا برای همهٔ Providerها
// ---------------------------------------------------------------------

/// درخواست HTTP انتزاعی — همهٔ Providerها روی همین seam می‌روند؛
/// تست‌ها خروجی fixture می‌دهند و production همان `ureq_fetch` است.
pub struct HttpRequest {
    pub method: &'static str,
    pub url: String,
    /// هدرهای Provider-محور (Api-Key/User-Agent/Accept) — production ترتیب حفظ می‌کند.
    pub headers: Vec<(&'static str, String)>,
    pub body: Option<Vec<u8>>,
}

pub struct HttpResponse {
    pub status: u16,
    /// بایت‌ها — downloadهای ZIP باینری‌اند؛ متن با utf8 خوانده می‌شود.
    pub body: Vec<u8>,
}

/// seam شبکه — production: `ureq_fetch`؛ تست: closure با fixture.
pub type HttpFetch<'a> =
    &'a (dyn Fn(&HttpRequest) -> Result<HttpResponse, ProviderError> + Send + Sync);

/// حالت فچ — production از ureq؛ تست از تزریق.
#[derive(Clone, Copy)]
pub enum HttpFetchKind<'a> {
    Production,
    Injected(HttpFetch<'a>),
}

impl HttpFetchKind<'_> {
    pub fn call(&self, request: &HttpRequest) -> Result<HttpResponse, ProviderError> {
        match self {
            HttpFetchKind::Production => ureq_fetch(request),
            HttpFetchKind::Injected(fetch) => fetch(request),
        }
    }
}

/// فچ production با ureq — timeout دار، بدون retry، بدون shell؛
/// پاسخ کامل (حتی باینری ZIP) را می‌خواند.
pub fn ureq_fetch(request: &HttpRequest) -> Result<HttpResponse, ProviderError> {
    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(REQUEST_TIMEOUT_SECS))
        .build();
    let call = match request.method {
        "GET" => agent.get(&request.url),
        "POST" => agent.post(&request.url),
        _ => {
            return Err(ProviderError::new(
                ProviderErrorKind::InvalidResponse,
                format!("متد HTTP پشتیبانی‌نشده: {}", request.method),
            ))
        }
    };
    let mut call = call.set("Accept-Encoding", "identity");
    for (name, value) in &request.headers {
        call = call.set(name, value);
    }
    let call = if request.body.is_some() {
        call.set("Content-Type", "application/json")
    } else {
        call
    };
    let response = if let Some(body) = &request.body {
        call.send_bytes(body)
    } else {
        call.call()
    };
    match response {
        Ok(ok) => {
            let status = ok.status();
            let mut bytes = Vec::new();
            ok.into_reader()
                .take(64 * 1024 * 1024)
                .read_to_end(&mut bytes)
                .map_err(|e| {
                    ProviderError::new(
                        ProviderErrorKind::Network,
                        format!("خواندن پاسخ ناموفق بود: {e}"),
                    )
                })?;
            Ok(HttpResponse {
                status,
                body: bytes,
            })
        }
        Err(ureq::Error::Status(code, response)) => {
            let mut bytes = Vec::new();
            let _ = std::io::Read::take(response.into_reader(), 1 << 20).read_to_end(&mut bytes);
            Err(ProviderError::new(
                map_status_kind(code),
                format!("پاسخ HTTP {code} از منبع"),
            ))
        }
        Err(ureq::Error::Transport(t)) => Err(ProviderError::new(
            ProviderErrorKind::Network,
            format!("خطای شبکه: {t}"),
        )),
    }
}

/// timeout درخواست‌های HTTP همهٔ منابع
pub const REQUEST_TIMEOUT_SECS: u64 = 20;

/// User-Agent همهٔ منابع — نسخهٔ برنامه برای شفافیت نزد سرویس‌ها.
pub const USER_AGENT: &str = concat!("SubSyncStudio/", env!("CARGO_PKG_VERSION"));

/// escape مینیمال کامپوننت URL — فقط کاراکترهای غیر-safe؛ بدون هیچ عبارت‌سازی.
pub fn urlencode_component(text: &str) -> String {
    let mut out = String::new();
    for byte in text.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn map_status_kind(status: u16) -> ProviderErrorKind {
    match status {
        401 | 403 => ProviderErrorKind::AuthenticationRequired,
        429 => ProviderErrorKind::RateLimited,
        500..=599 => ProviderErrorKind::Server,
        _ => ProviderErrorKind::InvalidResponse,
    }
}

// ---------------------------------------------------------------------
// مدل استاندارد نتایج
// ---------------------------------------------------------------------

/// یک نتیجهٔ نرمال‌شده از هر Provider — فقط متادیتایی که منبع واقعاً داده.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NormalizedSubtitleResult {
    /// شناسهٔ Provider (مثل "opensubtitles")
    pub provider: String,
    /// شناسهٔ نتیجه نزد خود Provider (مثلاً file_id)
    pub result_id: String,
    pub language: Option<String>,
    /// عنوان اثر (فیلم/سریال) از متادیتای Provider
    pub title: Option<String>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    /// رلیز که Provider گزارش کرده (مثل "Show.S01E05.1080p.WEB-DL")
    pub release: Option<String>,
    /// tier کیفیت نتیجه‌گیری‌شده از رلیز — 1080p/720p/other
    pub quality: Option<String>,
    /// فرمت زیرنویس اگر Provider گفته (srt/ass/…)
    pub format: Option<String>,
    pub votes: Option<u64>,
    pub rating: Option<f64>,
    /// توضیحات صادقانه — مثلاً "foreign parts only"
    pub notes: Option<String>,
}

/// ترتیب پیش‌فرض قطعی منابع وقتی دادهٔ تاریخی کافی نیست — قوی‌تر اول.
pub const DEFAULT_PROVIDER_ORDER: [&str; 4] = ["subsource", "podnapisi", "opensubtitles", "subdl"];

/// گزارش وضعیت یک Provider برای این جست‌وجو — خطا نتیجهٔ بقیه را نمی‌شکند.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderReport {
    pub provider: String,
    pub results_count: usize,
    /// None = موفق؛ Some = دلیل شکست (شبکه/احراز هویت/محدودیت/…)
    pub error: Option<String>,
}

/// متن جست‌وجو از متادیتای واقعی ویدیو (اسکن) — هیچ حدسی اینجا نیست.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchContext {
    /// نام نمایشی سریال یا نام پاک‌شدهٔ فایل (برای query)
    pub title: String,
    /// stem کامل فایل ویدیو — برای تطبیق رلیز/کیفیت
    pub release_text: String,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub is_episode: bool,
}

impl SearchContext {
    pub fn from_video(
        file_name: &str,
        show_name: Option<&str>,
        season: Option<u32>,
        episode: Option<u32>,
    ) -> Self {
        let title = show_name
            .map(|s| s.to_string())
            .unwrap_or_else(|| clean_show_name(file_name));
        let is_episode = season.is_some() && episode.is_some();
        SearchContext {
            title,
            release_text: file_name.to_string(),
            season,
            episode,
            is_episode,
        }
    }
}

// ---------------------------------------------------------------------
// خطا
// ---------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProviderErrorKind {
    Network,
    /// کلید تنظیم نشده یا نامعتبر
    AuthenticationRequired,
    /// محدودیت درخواست سرویس
    RateLimited,
    Server,
    /// پاسخ قابل parse/تفسیر نبود
    InvalidResponse,
    /// Provider در این اجرا فعال نیست (مثلاً کلید تنظیم نشده)
    NotConfigured,
}

#[derive(Debug, Clone)]
pub struct ProviderError {
    pub kind: ProviderErrorKind,
    pub message: String,
}

impl ProviderError {
    pub fn new(kind: ProviderErrorKind, message: impl Into<String>) -> Self {
        ProviderError {
            kind,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for ProviderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

// ---------------------------------------------------------------------
// جست‌وجو و امتیازدهی مشترک
// ---------------------------------------------------------------------

/// نتیجهٔ امتیازگرفته — امتیاز ۰..۱ فقط برای ترتیب‌دهی است.
#[derive(Debug, Clone, PartialEq)]
pub struct ScoredResult {
    pub result: NormalizedSubtitleResult,
    pub score: f64,
    /// نتیجه از آستانهٔ اطمینان عبور کرده؟
    pub confident: bool,
}

/// آستانهٔ اطمینان انتخاب خودکار — زیر این → NeedsReview.
pub const MIN_SELECT_SCORE: f64 = 0.55;

/// tier کیفیت با همان ترتیب `archive::matching::quality_of`.
fn quality_tier(release: &str) -> &'static str {
    let lower = release.to_lowercase();
    if lower.contains("1080") {
        "1080p"
    } else if lower.contains("720") {
        "720p"
    } else {
        "other"
    }
}

/// امتیاز تطبیق نتیجه با ویدیو — `None` یعنی نتیجه **رد** می‌شود
/// (فصل/قسمتِ قطعیِ متضاد). هر فیلد گم‌شده امتیاز نمی‌گیرد ولی رد هم
/// نمی‌شود — حدس زده نمی‌شود.
pub fn score_result(
    result: &NormalizedSubtitleResult,
    ctx: &SearchContext,
) -> Option<ScoredResult> {
    let mut score: f64 = 0.0;

    // ۱) فصل/قسمت — سنگین‌ترین معیار
    if ctx.is_episode {
        match (ctx.season, ctx.episode, result.season, result.episode) {
            (Some(vs), Some(ve), Some(rs), Some(re)) if rs == vs && re == ve => score += 0.5,
            (Some(_), Some(_), Some(_), Some(_)) => return None, // متضاد قطعی
            _ => {} // Provider فیلد نداده — نه امتیاز، نه رد
        }
    } else if result.season.is_some() || result.episode.is_some() {
        return None; // ویدیو فیلم است ولی نتیجه قسمت‌محور — متضاد
    }

    // ۲) عنوان
    if let (Some(rt), true) = (result.title.as_deref(), !ctx.title.is_empty()) {
        let rt_lower = rt.to_lowercase();
        let title_lower = ctx.title.to_lowercase();
        if rt_lower.contains(&title_lower) || title_lower.contains(&rt_lower) {
            score += 0.3;
        }
    }

    // ۳) کیفیت رلیز — هم‌tier با ویدیو
    if let Some(release) = &result.release {
        let result_tier = quality_tier(release);
        let video_tier = quality_tier(&ctx.release_text);
        if result_tier == video_tier {
            score += 0.15;
        } else if result_tier != "other" && video_tier != "other" {
            score += 0.05; // tier متفاوت شناخته‌شده — هم‌پوشانی جزئی
        }
    }

    // ۴) اعتبار اجتماع
    if matches!(result.votes, Some(v) if v > 10) {
        score += 0.05;
    }
    if matches!(result.notes.as_deref(), Some(n) if n.contains("foreign parts only")) {
        score -= 0.3; // زیرنویس بخش‌های خارجی — برای دیالوگ نامطمئن
    }

    let score = score.clamp(0.0, 1.0);
    Some(ScoredResult {
        result: result.clone(),
        score,
        confident: score >= MIN_SELECT_SCORE,
    })
}

/// رتبه‌بندی قطعی: امتیاز نزولی، بعد votes نزولی، بعد release صعودی.
pub fn rank_results(
    results: &[NormalizedSubtitleResult],
    ctx: &SearchContext,
) -> Vec<ScoredResult> {
    let mut scored: Vec<ScoredResult> = results
        .iter()
        .filter_map(|r| score_result(r, ctx))
        .collect();
    scored.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                b.result
                    .votes
                    .unwrap_or(0)
                    .cmp(&a.result.votes.unwrap_or(0))
            })
            .then_with(|| a.result.release.cmp(&b.result.release))
    });
    scored
}

/// حذف نتایج تکراری — رلیز یکسان (بدون حساسیت به اندازه/فاصله) → بهترین.
///
/// ترتیب ورودی حفظ می‌شود (نه HashMap): ورودی به ترتیب رتبهٔ منابع آمده و
/// خروجی قطعی باید همین ترتیب را نگه دارد؛ tie-break رتبه‌بندی هم پایدار بماند.
pub fn dedup_results(results: &[NormalizedSubtitleResult]) -> Vec<NormalizedSubtitleResult> {
    let mut seen = std::collections::HashSet::new();
    let mut deduped = Vec::with_capacity(results.len());
    for result in results {
        // رلیز یکسان (نرمال‌شده) = همان زیرنویس تکراری؛ بدون رلیز، ادغام
        // بی‌مورد است (شواهد کافی برای تطبیق نیست) → result_id متمایز می‌کند
        let key = match result
            .release
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(release) => release
                .to_lowercase()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" "),
            None => format!("id:{}", result.result_id),
        };
        if seen.insert(key) {
            deduped.push(result.clone());
        }
    }
    deduped
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(
        provider: &str,
        id: &str,
        title: Option<&str>,
        season: Option<u32>,
        episode: Option<u32>,
        release: Option<&str>,
        votes: Option<u64>,
    ) -> NormalizedSubtitleResult {
        NormalizedSubtitleResult {
            provider: provider.into(),
            result_id: id.into(),
            language: Some("fa".into()),
            title: title.map(|s| s.into()),
            season,
            episode,
            release: release.map(|s| s.into()),
            quality: None,
            format: Some("srt".into()),
            votes,
            rating: None,
            notes: None,
        }
    }

    fn ctx_episode() -> SearchContext {
        SearchContext {
            title: "Show".into(),
            release_text: "Show.S01E05.1080p.WEB-DL.mkv".into(),
            season: Some(1),
            episode: Some(5),
            is_episode: true,
        }
    }

    #[test]
    fn exact_episode_and_title_and_quality_scores_high() {
        let r = result(
            "opensubtitles",
            "1",
            Some("Show"),
            Some(1),
            Some(5),
            Some("Show.S01E05.1080p.WEB-DL"),
            Some(50),
        );
        let scored = score_result(&r, &ctx_episode()).unwrap();
        assert!(scored.confident, "score={}", scored.score);
        // 0.5 + 0.3 + 0.15 + 0.05 = 1.0
        assert!((scored.score - 1.0).abs() < 1e-9);
    }

    #[test]
    fn mismatched_episode_is_disqualified_not_scored() {
        let r = result(
            "opensubtitles",
            "2",
            Some("Show"),
            Some(1),
            Some(9),
            None,
            None,
        );
        assert!(score_result(&r, &ctx_episode()).is_none());
    }

    #[test]
    fn movie_video_rejects_episode_result() {
        let ctx = SearchContext {
            title: "Movie".into(),
            release_text: "Movie.2023.1080p.mkv".into(),
            season: None,
            episode: None,
            is_episode: false,
        };
        let r = result(
            "opensubtitles",
            "3",
            Some("Movie"),
            Some(1),
            Some(2),
            None,
            None,
        );
        assert!(score_result(&r, &ctx).is_none());
    }

    #[test]
    fn missing_metadata_earns_no_points_but_is_not_disqualified() {
        let r = result("opensubtitles", "4", None, None, None, None, None);
        let scored = score_result(&r, &ctx_episode()).unwrap();
        assert_eq!(scored.score, 0.0);
        assert!(!scored.confident, "بدون شواهد هرگز confident");
    }

    #[test]
    fn foreign_parts_only_note_penalizes() {
        let mut r = result(
            "opensubtitles",
            "5",
            Some("Show"),
            Some(1),
            Some(5),
            Some("Show.S01E05.1080p"),
            None,
        );
        r.notes = Some("foreign parts only".into());
        let with = score_result(&r, &ctx_episode()).unwrap();
        r.notes = None;
        let without = score_result(&r, &ctx_episode()).unwrap();
        assert!(with.score < without.score);
    }

    #[test]
    fn dedup_keeps_first_by_release_key() {
        let a = result(
            "opensubtitles",
            "1",
            Some("Show"),
            Some(1),
            Some(5),
            Some("Show.S01E05.1080p"),
            None,
        );
        let mut b = result(
            "opensubtitles",
            "2",
            Some("Show"),
            Some(1),
            Some(5),
            Some("show.s01e05.1080p"),
            None,
        );
        b.result_id = "2".into();
        let deduped = dedup_results(&[a, b]);
        assert_eq!(deduped.len(), 1);
        assert_eq!(deduped[0].result_id, "1");
    }

    #[test]
    fn dedup_preserves_input_order_for_distinct_results() {
        // ترتیب منابع (رتبه‌بندی) باید بعد از dedup هم قطعی و حفظ‌شده بماند؛
        // HashMap قبلی ترتیب را تصادفی می‌کرد و tie-break را غیرقطعی می‌ساخت.
        let first = result(
            "podnapisi",
            "10",
            Some("Show"),
            Some(1),
            Some(5),
            None,
            None,
        );
        let second = result(
            "opensubtitles",
            "20",
            Some("Show"),
            Some(1),
            Some(5),
            None,
            None,
        );
        let deduped = dedup_results(&[first, second]);
        assert_eq!(deduped.len(), 2);
        assert_eq!(deduped[0].result_id, "10");
        assert_eq!(deduped[1].result_id, "20");
    }

    #[test]
    fn rank_is_deterministic_by_score_then_release() {
        let ctx = ctx_episode();
        let low = result(
            "opensubtitles",
            "1",
            Some("Show"),
            Some(1),
            Some(5),
            Some("Show.S01E05.720p"),
            None,
        );
        let high = result(
            "opensubtitles",
            "2",
            Some("Show"),
            Some(1),
            Some(5),
            Some("Show.S01E05.1080p"),
            None,
        );
        let ranked = rank_results(&[low, high], &ctx);
        assert_eq!(ranked[0].result.result_id, "2");
        assert_eq!(ranked[1].result.result_id, "1");
    }
}
