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
//! - منابع فعال: OpenSubtitles و SubDL (کلید اختیاری در Credential Manager).
//!   Podnapisi تا تأیید مجدد دسترسی در چرخهٔ خودکار نیست (دامنهٔ آن DNS ندارد)؛
//!   کدش برای بازگشت آینده حفظ شده است. ترتیب جست‌وجو از `ranking` می‌آید:
//!   وزن پایهٔ ثابت + آمار محدود اخیر؛ هیچ منبع فعالی حذف دائمی نمی‌شود.
//!
//! جایگاه در pipeline: مرحلهٔ `ProviderSearch` بعد از آرشیوها فقط برای
//! ویدیوهایی که هنوز زیرنویسی ندارند؛ SubSource قبلاً در S5 batch اجرا
//! شده و گزارشش به همین orchestrator پاس می‌شود.

pub mod opensubtitles;
pub mod podnapisi;
pub mod ranking;
pub mod subdl;

use std::io::Read;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::scanner::naming::{clean_show_name, parse_movie_identity};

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
///
/// Podnapisi عمداً در این فهرست نیست: دامنهٔ آن در تست واقعی DNS ندارد و
/// هر اجرا یک شکست شبکهٔ قطعی تولید می‌کرد. کد آن برای بازگشت آینده حفظ شده
/// است، ولی تا تأیید مجدد دسترسی وارد چرخهٔ خودکار نمی‌شود.
pub const DEFAULT_PROVIDER_ORDER: [&str; 3] = ["subsource", "opensubtitles", "subdl"];

/// گزارش وضعیت یک Provider برای این جست‌وجو — خطا نتیجهٔ بقیه را نمی‌شکند.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderReport {
    pub provider: String,
    pub results_count: usize,
    /// None = موفق؛ Some = دلیل شکست (شبکه/احراز هویت/محدودیت/…)
    pub error: Option<String>,
    /// نوع ساختاریافتهٔ شکست — برای تشخیص «کلید لازم است» از «شبکه قطع است».
    /// None یعنی موفق یا شکست نامشخص (سازگار با payloadهای قدیمی).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_kind: Option<ProviderErrorKind>,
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
        let is_episode = season.is_some() && episode.is_some();
        let stem = Path::new(file_name)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| file_name.to_string());
        let title = if is_episode {
            // نام سریال از اسکن معتبر است؛ فقط در نبودش stem پاک‌سازی می‌شود.
            show_name
                .map(str::to_string)
                .unwrap_or_else(|| clean_show_name(&stem))
        } else {
            // فیلم در پوشهٔ مشترک، show_name پوشه است — عنوان باید از خود فایل
            // بیاید؛ وگرنه جست‌وجوی همهٔ فیلم‌های یک پوشه با نام پوشه انجام می‌شد.
            parse_movie_identity(&stem)
                .map(|identity| identity.title)
                .filter(|title| !title.is_empty())
                .unwrap_or_else(|| clean_show_name(&stem))
        };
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

/// نرمال‌سازی عنوان برای تطبیق — جداکننده‌ها به فاصله، حروف کوچک، بدون
/// تغییر حروف فارسی. نام رلیزهایی مثل `Movie.A.2023.1080p` هم قابل‌مقایسه
/// می‌شوند (نقطه/خط تیره دیگر تطبیق را نمی‌شکنند).
fn normalize_title_for_match(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last_space = false;
    for ch in text.to_lowercase().chars() {
        if ch.is_alphanumeric() {
            out.push(ch);
            last_space = false;
        } else if !last_space && !out.is_empty() {
            out.push(' ');
            last_space = true;
        }
    }
    out.trim().to_string()
}

/// تطبیق عنوان در سطح توکن — عنوان کوتاه باید به‌صورت پیوسته در عنوان بلند
/// بیاید. «Show» با «Show 2023» می‌خواند ولی با «Showme» یا «Show Me Too»
/// نه؛ دنبالهٔ فیلم («Movie A 2» برای «Movie A») هم عمداً رد می‌شود.
fn title_tokens_match(a: &str, b: &str) -> bool {
    if a.is_empty() || b.is_empty() {
        return false;
    }
    if a == b {
        return true;
    }
    let a_tokens: Vec<&str> = a.split(' ').collect();
    let b_tokens: Vec<&str> = b.split(' ').collect();
    let (short, long) = if a_tokens.len() <= b_tokens.len() {
        (&a_tokens, &b_tokens)
    } else {
        (&b_tokens, &a_tokens)
    };
    !short.is_empty()
        && long
            .windows(short.len())
            .any(|window| window == short.as_slice())
}

/// سالِ چهاررقمیِ معقول از متن (نام فایل/رلیز) — برای جلوگیری از تطبیق
/// ریمیک/نسخهٔ سال دیگر. `1080`/`2160` سال نیستند.
fn release_year(text: &str) -> Option<u32> {
    text.split(|c: char| !c.is_ascii_digit())
        .filter(|token| token.len() == 4)
        .filter_map(|token| token.parse::<u32>().ok())
        .find(|year| (1900..=2100).contains(year))
}

/// شمارهٔ جزء فیلم از نام فایل/رلیز — `Part 2`/`جزء ۲`؛ برای جلوگیری از
/// تطبیق قسمت ۱ با زیرنویس قسمت ۲ وقتی عنوان نرمال‌شده یکی است.
fn movie_part(text: &str) -> Option<u32> {
    let stem = Path::new(text)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| text.to_string());
    parse_movie_identity(&stem).and_then(|identity| identity.part)
}

/// امتیاز تطبیق نتیجه با ویدیو — `None` یعنی نتیجه **رد** می‌شود
/// (فصل/قسمت یا عنوانِ قطعاً متضاد). هر فیلد گم‌شده امتیاز نمی‌گیرد ولی رد
/// هم نمی‌شود — حدس زده نمی‌شود.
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

    // ۲) عنوان — برای فیلم تنها شناسهٔ اصلی است، پس وزن بیشتری دارد.
    // عنوانِ متضاد در فیلم قطعاً رد می‌شود؛ در سریال فصل/قسمت گیت اصلی است و
    // عنوانِ ناهم‌خوان فقط امتیاز نمی‌گیرد (تنوع عنوان‌های محلی).
    let ctx_title = normalize_title_for_match(&ctx.title);
    if let Some(result_title) = result.title.as_deref() {
        let result_title = normalize_title_for_match(result_title);
        if !result_title.is_empty() && !ctx_title.is_empty() {
            if result_title == ctx_title {
                score += if ctx.is_episode { 0.3 } else { 0.5 };
            } else if title_tokens_match(&result_title, &ctx_title) {
                // عنوان جزئی (مثلاً بدون سال) برای فیلم هنوز شناسهٔ قوی است.
                score += if ctx.is_episode { 0.3 } else { 0.45 };
            } else if !ctx.is_episode {
                return None;
            }
        }
    }

    // ۲.۵) سال — فقط فیلم؛ ریمیک/نسخهٔ سال دیگر هرگز با هم اشتباه نمی‌شوند.
    if !ctx.is_episode {
        let video_year = release_year(&ctx.release_text);
        let result_year = result
            .release
            .as_deref()
            .and_then(release_year)
            .or_else(|| result.title.as_deref().and_then(release_year));
        if let (Some(video_year), Some(result_year)) = (video_year, result_year) {
            if video_year != result_year {
                return None;
            }
        }
        // جزء فیلم — اگر ویدیو جزء دارد، نتیجه باید همان جزء را اعلام کند؛
        // نبودِ جزء در نتیجه «شواهد کافی نیست» و fail-closed است.
        if let Some(video_part) = movie_part(&ctx.release_text) {
            let result_part = result
                .release
                .as_deref()
                .and_then(movie_part)
                .or_else(|| result.title.as_deref().and_then(movie_part));
            if result_part != Some(video_part) {
                return None;
            }
        }
    }

    // ۳) کیفیت رلیز — هم‌tier با ویدیو
    if let Some(release) = &result.release {
        let result_tier = quality_tier(release);
        let video_tier = quality_tier(&ctx.release_text);
        if result_tier == video_tier {
            score += 0.15;
        } else if result_tier != "other" && video_tier != "other" {
            // tier متفاوت شناخته‌شده — برای فیلم زیرنویس 1080p روی ویدیوی
            // 720p کاملاً قابل‌استفاده است؛ امتیاز جزئی می‌گیرد.
            score += if ctx.is_episode { 0.05 } else { 0.10 };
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

/// کلید یکتای یک نتیجه برای dedup — رلیز نرمال‌شده یا شناسهٔ نتیجه.
fn dedup_key(result: &NormalizedSubtitleResult) -> String {
    match result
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
    }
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
        if seen.insert(dedup_key(result)) {
            deduped.push(result.clone());
        }
    }
    deduped
}

/// حذف تکراری‌ها **پس از امتیازدهی** — برای یک رلیز تکراری، بالاترین امتیاز
/// نگه داشته می‌شود، نه صرفاً اولین Provider. ورودی باید خروجی `rank_results`
/// باشد (نزولی و پایدار)؛ در امتیاز برابر، ترتیب Provider حفظ می‌شود.
///
/// این ترتیب مهم است: dedup پیش از امتیازدهی می‌توانست نتیجهٔ ضعیف‌ترِ یک
/// Provider را نگه دارد و نتیجهٔ کامل‌ترِ Provider بعدی را حذف کند.
pub fn dedup_scored_results(scored: Vec<ScoredResult>) -> Vec<ScoredResult> {
    let mut seen = std::collections::HashSet::new();
    let mut deduped = Vec::with_capacity(scored.len());
    for result in scored {
        if seen.insert(dedup_key(&result.result)) {
            deduped.push(result);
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

    fn ctx_movie() -> SearchContext {
        SearchContext {
            title: "movie a 2023".into(),
            release_text: "Movie.A.2023.1080p.WEB-DL.mkv".into(),
            season: None,
            episode: None,
            is_episode: false,
        }
    }

    #[test]
    fn movie_exact_title_and_quality_is_confident() {
        let r = result(
            "opensubtitles",
            "m1",
            Some("Movie A"),
            None,
            None,
            Some("Movie.A.2023.1080p.WEB-DL"),
            None,
        );
        let scored = score_result(&r, &ctx_movie()).expect("عنوان هم‌سال نباید رد شود");
        assert!(
            scored.confident,
            "فیلم با عنوان/کیفیت منطبق باید از آستانه بگذرد: {}",
            scored.score
        );
        assert!(scored.score >= 0.55, "score={}", scored.score);
    }

    #[test]
    fn movie_missing_title_is_not_confident() {
        let r = result(
            "opensubtitles",
            "m2",
            None,
            None,
            None,
            Some("Movie.A.2023.1080p.WEB-DL"),
            None,
        );
        let scored = score_result(&r, &ctx_movie()).expect("نبودِ عنوان رد قطعی نیست");
        assert!(!scored.confident, "بدون عنوان هرگز confident نیست");
    }

    #[test]
    fn movie_conflicting_title_is_disqualified() {
        let r = result(
            "opensubtitles",
            "m3",
            Some("Movie B"),
            None,
            None,
            Some("Movie.B.2023.1080p"),
            None,
        );
        assert!(
            score_result(&r, &ctx_movie()).is_none(),
            "فیلم متفاوت نباید با فیلم هدف تطبیق شود"
        );
    }

    #[test]
    fn movie_year_mismatch_is_disqualified() {
        let r = result(
            "opensubtitles",
            "m4",
            Some("Movie A"),
            None,
            None,
            Some("Movie.A.2019.1080p"),
            None,
        );
        assert!(
            score_result(&r, &ctx_movie()).is_none(),
            "ریمیک/سال دیگر نباید تطبیق شود"
        );
    }

    #[test]
    fn movie_part_must_match_and_missing_part_fails_closed() {
        let ctx = SearchContext {
            title: "movie 2023".into(),
            release_text: "Movie.Part.1.2023.1080p.mkv".into(),
            season: None,
            episode: None,
            is_episode: false,
        };
        let same_part = result(
            "opensubtitles",
            "p1",
            Some("Movie"),
            None,
            None,
            Some("Movie.Part.1.2023.1080p"),
            None,
        );
        assert!(
            score_result(&same_part, &ctx).is_some_and(|scored| scored.confident),
            "همان جزء باید قابل انتخاب باشد"
        );
        let other_part = result(
            "opensubtitles",
            "p2",
            Some("Movie"),
            None,
            None,
            Some("Movie.Part.2.2023.1080p"),
            None,
        );
        assert!(
            score_result(&other_part, &ctx).is_none(),
            "زیرنویس جزء ۲ نباید برای جزء ۱ انتخاب شود"
        );
        let no_part = result(
            "opensubtitles",
            "p3",
            Some("Movie"),
            None,
            None,
            Some("Movie.2023.1080p"),
            None,
        );
        assert!(
            score_result(&no_part, &ctx).is_none(),
            "نبودِ شواهد جزء = رد (fail-closed)"
        );
    }

    #[test]
    fn dotted_release_title_matches_episode() {
        // SubDL عنوان را از releaseName می‌سازد؛ نقطه/خط تیره نباید تطبیق را بشکند.
        let r = result(
            "subdl",
            "s1",
            Some("Show.S01E05.1080p.WEB-DL"),
            Some(1),
            Some(5),
            Some("Show.S01E05.1080p.WEB-DL"),
            None,
        );
        let scored = score_result(&r, &ctx_episode()).expect("عنوان نقطه‌دار معتبر است");
        assert!(scored.confident, "score={}", scored.score);
    }

    #[test]
    fn search_context_movie_uses_file_title_not_folder_name() {
        let ctx = SearchContext::from_video(
            "Movie.A.2023.1080p.BluRay.x264.mkv",
            Some("Movies"),
            None,
            None,
        );
        assert_eq!(ctx.title, "movie a 2023");
        assert!(!ctx.is_episode);
        // پوشهٔ سریال هنوز نام سریال را می‌دهد
        let ep = SearchContext::from_video("Show.S01E05.1080p.mkv", Some("Show"), Some(1), Some(5));
        assert_eq!(ep.title, "Show");
        assert!(ep.is_episode);
    }

    #[test]
    fn dedup_scored_keeps_higher_score_and_provider_tiebreak() {
        let ctx = ctx_episode();
        // Provider اول نتیجهٔ ناقص (بدون فصل/قسمت) از همان رلیز دارد؛ Provider
        // دوم همان رلیز را کامل گزارش می‌کند. dedup پیش از امتیازدهی نتیجهٔ
        // کامل را حذف می‌کرد و انتخاب را به NeedsReview می‌برد.
        let poor = result(
            "podnapisi",
            "p1",
            Some("Show"),
            None,
            None,
            Some("Show.S01E05.1080p"),
            None,
        );
        let rich = result(
            "opensubtitles",
            "o1",
            Some("Show"),
            Some(1),
            Some(5),
            Some("Show.S01E05.1080p"),
            Some(50),
        );
        let ranked = rank_results(&[poor.clone(), rich.clone()], &ctx);
        let deduped = dedup_scored_results(ranked);
        assert_eq!(deduped.len(), 1);
        assert_eq!(deduped[0].result.provider, "opensubtitles");
        assert!(deduped[0].confident);

        // امتیاز برابر → Provider با اولویت بالاتر (ورودی اول) می‌ماند.
        let first = result(
            "podnapisi",
            "p2",
            Some("Show"),
            Some(1),
            Some(5),
            Some("Show.S01E05.1080p"),
            None,
        );
        let second = result(
            "opensubtitles",
            "o2",
            Some("Show"),
            Some(1),
            Some(5),
            Some("Show.S01E05.1080p"),
            None,
        );
        let ranked = rank_results(&[first, second], &ctx);
        let deduped = dedup_scored_results(ranked);
        assert_eq!(deduped.len(), 1);
        assert_eq!(deduped[0].result.provider, "podnapisi");
    }
}
