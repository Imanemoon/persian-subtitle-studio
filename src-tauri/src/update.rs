//! بررسی به‌روزرسانی برنامه — **فقط اطلاع‌رسانی**: هیچ دانلود/نصب خودکاری
//! وجود ندارد؛ خروجی فقط نسخهٔ جدید + پیوند صفحهٔ انتشار GitHub است.
//!
//! قراردادها:
//! - منبع نسخهٔ نصب‌شده: `app.package_info().version` (از tauri.conf.json) —
//!   این ماژول نسخه را پارامتر می‌گیرد تا بدون AppHandle تست‌پذیر باشد.
//! - منبع نسخهٔ جدید: API رسمی GitHub Releases برای همین مخزن؛ فقط ریلیزهای
//!   stable (نه draft و نه prerelease)؛ برنده = بیشترین نسخهٔ semver، نه
//!   اولین فهرست.
//! - مقایسهٔ نسخه semver واقعی است (عددی، نه رشته‌ای)؛ برچسب با/بدون `v`
//!   یکسان نرمال می‌شود؛ نسخهٔ برابر یا قدیمی‌تر = «به‌روز» (هیچ اعلان کاذبی).
//! - پیوند صفحهٔ انتشار هرگز از دادهٔ خام قابل اعتماد نیست: یا از پیشوند
//!   allowlist اعتبارسنجی می‌شود یا از برچسب پاک‌سازی‌شده ساخته می‌شود —
//!   هرگز URL کنترل‌نشده به UI نمی‌رسد.
//! - فچ HTTP با seam تزریقی (الگوی providers/opensubtitles) — تست‌ها بدون
//!   شبکه‌ی واقعی و قطعی‌اند؛ production با ureq و timeout.
//! - هیچ secret یا دادهٔ شخصی ارسال نمی‌شود؛ فقط GET عمومی با User-Agent.

use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

const RELEASES_API_URL: &str =
    "https://api.github.com/repos/Imanemoon/persian-subtitle-studio/releases";
/// مبنای allowlist پیوند صفحهٔ انتشار — فقط همین مقصد مجاز است
pub const RELEASES_PAGE_BASE: &str =
    "https://github.com/Imanemoon/persian-subtitle-studio/releases";
const USER_AGENT: &str = concat!("SubSyncStudio/", env!("CARGO_PKG_VERSION"));
const REQUEST_TIMEOUT_SECS: u64 = 15;
/// فاصلهٔ حداقلی دو بررسی خودکار — GitHub در هر اجرای روزانه یک‌بار پرسیده شود
pub const UPDATE_CHECK_COOLDOWN_MS: u64 = 24 * 60 * 60 * 1000;
/// سقف متن یادداشت انتشار — متن خام هرگز کامل به UI نمی‌رود
const NOTES_MAX_CHARS: usize = 600;

/// وضعیت آخرین بررسی — همهٔ حالت‌ها صادقانه و صریح‌اند.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UpdateStatus {
    /// نسخهٔ نصب‌شده به‌روز است (برابر یا جدیدتر از آخرین stable)
    UpToDate,
    /// نسخهٔ stable جدیدتر موجود است
    UpdateAvailable,
    /// ریلیزی برای این مخزن یافت نشد (حتی هیچ stable ای)
    NoReleases,
    /// بررسی ناموفق بود — offline/DNS/HTTP/rate-limit/پاسخ نامعتبر
    Failed,
}

/// وضعیت کامل بررسی — برای UI و ذخیرهٔ نتیجه.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateState {
    pub current_version: String,
    pub status: UpdateStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_version: Option<String>,
    /// پیوند صفحهٔ انتشار — فقط پس از اعتبارسنجی allowlist
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_page_url: Option<String>,
    /// زمان انتشار ریلیز (epoch ms) — از published_at RFC3339 گیت‌هاب
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_at_ms: Option<u64>,
    /// یادداشت انتشار به‌صورت متن ساده سقف‌دار — هرگز HTML نیست
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_notes: Option<String>,
    /// آخرین بررسی **موفق** (epoch ms) — شکست‌ها cooldown نمی‌سازند
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_checked_ms: Option<u64>,
    /// علت صادقانهٔ شکست آخرین بررسی
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// نتیجهٔ ماندگار بررسی موفق — در settings ذخیره می‌شود؛ شکست هرگز persisted
/// نمی‌شود تا بررسی بعدی دوباره تلاش کند (شکستِ هرگز مانع اجرای برنامه نیست).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedUpdateOutcome {
    pub status: UpdateStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_page_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_notes: Option<String>,
}

/// جزء خطای فچ — طبقه‌بندی صادقانه برای پیام کاربر.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchErrorKind {
    /// DNS/اتصال/offline/timeout
    Network,
    /// ۴۰۳ — سقف درخواست GitHub
    RateLimited,
    /// ۴۰۴ — هیچ ریلیزی وجود ندارد
    NotFound,
    /// کد وضعیت دیگر یا بدنهٔ نامعتبر
    InvalidResponse,
}

#[derive(Debug, Clone)]
pub struct FetchError {
    pub kind: FetchErrorKind,
    pub message: String,
}

impl FetchError {
    fn new(kind: FetchErrorKind, message: impl Into<String>) -> Self {
        FetchError {
            kind,
            message: message.into(),
        }
    }
}

/// seam شبکه — ورودی URL، خروجی بدنهٔ JSON؛ تست‌ها تزریق می‌کنند.
pub type HttpFetch<'a> = &'a dyn Fn(&str) -> Result<String, FetchError>;

// ---------------------------------------------------------------------
// مقایسهٔ نسخه — semver عددی واقعی، بدون وابستگی جدید
// ---------------------------------------------------------------------

/// نسخهٔ parse‌شده — سه جزء عددی + آیا پسوند prerelease دارد.
/// برچسب‌های `v1.2.3` و `1.2.3` یکسان نرمال می‌شوند؛ build metadata
/// (بعد از `+`) نادیده گرفته می‌شود؛ برچسب نامعتبر None می‌دهد (ریلیز رد).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParsedVersion {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub is_prerelease: bool,
}

/// parse نسخه از برچسب — با/بدون `v`، با پسوند prerelease اختیاری.
pub(crate) fn parse_version(tag: &str) -> Option<ParsedVersion> {
    let trimmed = tag.trim();
    let stripped = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    // build metadata نادیده — در مقایسه بی‌اثر است
    let core_prerelease = stripped.split('+').next()?;
    let (core, is_prerelease) = match core_prerelease.split_once('-') {
        Some((core, suffix)) => {
            // پسوند خالی یا نگشت‌دار معتبر نیست
            if suffix.is_empty()
                || !suffix
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
            {
                return None;
            }
            (core, true)
        }
        None => (core_prerelease, false),
    };
    let mut parts = core.split('.');
    let major = parts.next()?;
    let minor = parts.next()?;
    let patch = parts.next()?;
    if parts.next().is_some() {
        return None; // بیشتر از سه جزء — برچسب غیر semver، رد
    }
    if core.is_empty() || !core.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return None;
    }
    let parse_component = |s: &str| -> Option<u64> {
        if s.is_empty() || (s.len() > 1 && s.starts_with('0')) {
            return None; // خالی یا zero-padded — خارج از نرمال semver
        }
        s.parse().ok()
    };
    Some(ParsedVersion {
        major: parse_component(major)?,
        minor: parse_component(minor)?,
        patch: parse_component(patch)?,
        is_prerelease,
    })
}

/// آیا برچسب کاندیدا **جدیدتر** از نسخهٔ نصب‌شده است؟ برابر یا قدیمی‌تر → false
/// (هیچ اعلان کاذبی برای همان نسخه). stable بر prerelease همان سه‌جزء تقدم دارد.
pub(crate) fn is_newer_version(candidate_tag: &str, current: &str) -> bool {
    let Some(candidate) = parse_version(candidate_tag) else {
        return false;
    };
    let Some(current) = parse_version(current) else {
        return false;
    };
    let (c, u) = (candidate, current);
    if (c.major, c.minor, c.patch) != (u.major, u.minor, u.patch) {
        return (c.major, c.minor, c.patch) > (u.major, u.minor, u.patch);
    }
    // سه‌جزء برابر: فقط stable بر prerelease تقدم دارد
    u.is_prerelease && !c.is_prerelease
}

// ---------------------------------------------------------------------
// اعتبارسنجی پیوند صفحهٔ انتشار — allowlist سخت‌گیرانه
// ---------------------------------------------------------------------

/// پیوند مجاز = https به مخزن رسمی، زیر مسیر releases. هر چیز دیگر (پروتکل
/// دیگر، هاست دیگر، مسیر خارج از releases، فاصله/کنترل‌کاراکتر) رد می‌شود.
pub(crate) fn validate_release_page_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 300 {
        return None;
    }
    if !trimmed
        .chars()
        .all(|c| !c.is_whitespace() && !c.is_control() && c != '<' && c != '>' && c != '"')
    {
        return None;
    }
    if !trimmed.starts_with(RELEASES_PAGE_BASE) {
        return None;
    }
    let rest = &trimmed[RELEASES_PAGE_BASE.len()..];
    // یا دقیقاً پایه، یا ادامهٔ مسیر با جداکنندهٔ کامل (بدون رشتهٔ نیمه‌مچ)
    if !(rest.is_empty() || rest.starts_with('/') || rest.starts_with('?') || rest.starts_with('#'))
    {
        return None;
    }
    Some(trimmed.to_string())
}

/// نسخهٔ Result-دار برای مرز command — پیام صریح برای فرانت.
pub fn validate_release_page_url_for_command(raw: &str) -> Result<String, String> {
    validate_release_page_url(raw).ok_or_else(|| {
        "نشانی صفحهٔ انتشار معتبر نیست — فقط صفحهٔ ریلیز رسمی این برنامه مجاز است.".into()
    })
}

/// برچسب امن برای ساخت پیوند — فقط نویسه‌های مجاز برچسب گیت‌هاب.
fn sanitize_tag_for_url(tag: &str) -> Option<&str> {
    let trimmed = tag.trim();
    if trimmed.is_empty()
        || trimmed.len() > 100
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+'))
    {
        return None;
    }
    Some(trimmed)
}

/// پیوند نهایی صفحهٔ انتشار — فقط از مقصدهای مجاز: اولویت با html_url
/// (اگر داخل allowlist بود)، در غیر این صورت ساخت از برچسب پاک‌سازی‌شده،
/// و اگر آن هم ناممکن بود، صفحهٔ فهرست ریلیزها (ثابت امن).
fn resolve_release_page_url(html_url: Option<&str>, tag: &str) -> Option<String> {
    if let Some(url) = html_url {
        if let Some(valid) = validate_release_page_url(url) {
            return Some(valid);
        }
    }
    match sanitize_tag_for_url(tag) {
        Some(tag) => Some(format!("{RELEASES_PAGE_BASE}/tag/{tag}")),
        None => Some(RELEASES_PAGE_BASE.to_string()),
    }
}

// ---------------------------------------------------------------------
// پاسخ GitHub Releases — فقط فیلدهای لازم
// ---------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct GhRelease {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    body: Option<String>,
}

/// زمان انتشار RFC3339 → epoch ms؛ نامعتبر/غایب → None (هیچ ساختگی نیست).
fn parse_published_at_ms(value: &str) -> Option<u64> {
    let parsed = chrono::DateTime::parse_from_rfc3339(value).ok()?;
    let millis = parsed.timestamp_millis();
    if millis < 0 {
        return None;
    }
    Some(millis as u64)
}

/// متن یادداشت انتشار — متن سادهٔ سقف‌دار؛ هرگز HTML رندر نمی‌شود.
fn bounded_notes(body: &Option<String>) -> Option<String> {
    let text = body.as_deref()?.trim();
    if text.is_empty() {
        return None;
    }
    let normalized = text.replace("\r\n", "\n");
    let count = normalized.chars().count();
    if count <= NOTES_MAX_CHARS {
        return Some(normalized);
    }
    let mut cut: String = normalized.chars().take(NOTES_MAX_CHARS).collect();
    cut.push('…');
    Some(cut)
}

/// انتخاب ریلیز stable معتبر — draft/prerelease و برچسب‌های ناقص رد می‌شوند؛
/// برنده بیشترین نسخه است نه اولین فهرست.
fn select_latest_stable(releases: &[GhRelease]) -> Option<&GhRelease> {
    let mut best: Option<(&GhRelease, ParsedVersion)> = None;
    for release in releases {
        if release.draft || release.prerelease || release.tag_name.trim().is_empty() {
            continue;
        }
        let Some(version) = parse_version(&release.tag_name) else {
            continue;
        };
        let replace = match &best {
            None => true,
            Some((_, current_best)) => {
                (version.major, version.minor, version.patch)
                    > (current_best.major, current_best.minor, current_best.patch)
                    || ((version.major, version.minor, version.patch)
                        == (current_best.major, current_best.minor, current_best.patch)
                        && !version.is_prerelease
                        && current_best.is_prerelease)
            }
        };
        if replace {
            best = Some((release, version));
        }
    }
    best.map(|(release, _)| release)
}

// ---------------------------------------------------------------------
// بررسی کامل — از فچ تا وضعیت نهایی
// ---------------------------------------------------------------------

/// بررسی به‌روزرسانی — بی‌fallback؛ هر شکست صادقانه Failed با علت است.
/// `current_version` از package_info می‌آید؛ `fetch` production یا تزریقی.
pub fn check(current_version: &str, fetch: HttpFetch<'_>) -> UpdateState {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    match fetch(RELEASES_API_URL) {
        Err(err) => UpdateState {
            current_version: current_version.to_string(),
            status: UpdateStatus::Failed,
            latest_version: None,
            release_page_url: None,
            published_at_ms: None,
            release_notes: None,
            last_checked_ms: None,
            error: Some(match err.kind {
                FetchErrorKind::Network => {
                    format!("اتصال به GitHub برقرار نشد (آفلاین یا DNS): {}", err.message)
                }
                FetchErrorKind::RateLimited => {
                    "سقف درخواست‌های GitHub پر شده است؛ بعداً دوباره تلاش کنید.".to_string()
                }
                FetchErrorKind::NotFound => "هیچ ریلیزی برای این برنامه یافت نشد.".to_string(),
                FetchErrorKind::InvalidResponse => {
                    format!("پاسخ نامعتبر از GitHub: {}", err.message)
                }
            }),
        },
        Ok(body) => {
            let releases: Vec<GhRelease> = match serde_json::from_str(&body) {
                Ok(releases) => releases,
                Err(err) => {
                    return UpdateState {
                        current_version: current_version.to_string(),
                        status: UpdateStatus::Failed,
                        latest_version: None,
                        release_page_url: None,
                        published_at_ms: None,
                        release_notes: None,
                        last_checked_ms: None,
                        error: Some(format!("پاسخ GitHub قابل parse نبود: {err}")),
                    };
                }
            };
            let Some(latest) = select_latest_stable(&releases) else {
                return UpdateState {
                    current_version: current_version.to_string(),
                    status: UpdateStatus::NoReleases,
                    latest_version: None,
                    release_page_url: None,
                    published_at_ms: None,
                    release_notes: None,
                    last_checked_ms: Some(now_ms),
                    error: Some("هیچ ریلیز stable ای منتشر نشده است.".to_string()),
                };
            };
            let release_page_url =
                resolve_release_page_url(latest.html_url.as_deref(), &latest.tag_name);
            let published_at_ms = latest
                .published_at
                .as_deref()
                .and_then(parse_published_at_ms);
            let release_notes = bounded_notes(&latest.body);
            let is_newer = is_newer_version(&latest.tag_name, current_version);
            UpdateState {
                current_version: current_version.to_string(),
                status: if is_newer {
                    UpdateStatus::UpdateAvailable
                } else {
                    UpdateStatus::UpToDate
                },
                latest_version: Some(
                    latest
                        .tag_name
                        .trim()
                        .trim_start_matches(['v', 'V'])
                        .to_string(),
                ),
                release_page_url,
                published_at_ms,
                release_notes,
                last_checked_ms: Some(now_ms),
                error: None,
            }
        }
    }
}

/// فچ production با ureq — timeout دار، بدون retry، بدون shell، بدون secret.
pub fn production_fetch(url: &str) -> Result<String, FetchError> {
    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(REQUEST_TIMEOUT_SECS))
        .build();
    let response = agent
        .get(url)
        .set("User-Agent", USER_AGENT)
        .set("Accept", "application/json")
        .call();
    match response {
        Ok(response) => {
            let status = response.status();
            if status != 200 {
                return Err(FetchError::new(
                    FetchErrorKind::InvalidResponse,
                    format!("کد وضعیت {status}"),
                ));
            }
            response.into_string().map_err(|err| {
                FetchError::new(
                    FetchErrorKind::InvalidResponse,
                    format!("خواندن بدنه: {err}"),
                )
            })
        }
        Err(ureq::Error::Status(code, response)) => {
            let kind = match code {
                403 => FetchErrorKind::RateLimited,
                404 => FetchErrorKind::NotFound,
                _ => FetchErrorKind::InvalidResponse,
            };
            let detail = response
                .header("X-RateLimit-Remaining")
                .map(|v| format!(" — باقی‌ماندهٔ سقف: {v}"))
                .unwrap_or_default();
            Err(FetchError::new(
                kind,
                format!("کد وضعیت HTTP {code}{detail}"),
            ))
        }
        Err(err) => Err(FetchError::new(FetchErrorKind::Network, err.to_string())),
    }
}

/// بخش ماندگار در settings — سازگار با settings.jsonهای قدیمی (serde default).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckSettings {
    /// آخرین بررسی **موفق** (epoch ms)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_checked_ms: Option<u64>,
    /// نتیجهٔ ماندگار آخرین بررسی موفق
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_outcome: Option<PersistedUpdateOutcome>,
}

// ---------------------------------------------------------------------
// cooldown و گارد درخواست هم‌زمان
// ---------------------------------------------------------------------

/// آیا بررسی خودکار لازم است؟ فقط بررسی **موفقِ ذخیره‌شده** cooldown می‌سازد؛
/// شکست → همیشه دوباره تلاش (شکست آفلاین سریع و بی‌هزینه است).
pub(crate) fn within_cooldown(
    last_checked_ms: Option<u64>,
    has_outcome: bool,
    now_ms: u64,
) -> bool {
    match (last_checked_ms, has_outcome) {
        (Some(last), true) => {
            let elapsed = now_ms.saturating_sub(last);
            elapsed < UPDATE_CHECK_COOLDOWN_MS
        }
        _ => false,
    }
}

/// گارد درخواست هم‌زمان — فقط یک بررسی شبکه‌ای در هر لحظه.
static CHECK_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

/// گرفتن گارد بررسی — در حال بررسی بودن → None (فراخواننده پیام می‌دهد).
pub(crate) fn acquire_check_guard() -> bool {
    CHECK_IN_FLIGHT
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
}

/// رهاکردن گارد بررسی — در Drop گاردِ ساخت‌یافته.
pub(crate) struct CheckGuard;

impl Drop for CheckGuard {
    fn drop(&mut self) {
        CHECK_IN_FLIGHT.store(false, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn release_json(tag: &str, opts: &[(&str, serde_json::Value)]) -> serde_json::Value {
        let mut value = json!({
            "tag_name": tag,
            "html_url": format!("{RELEASES_PAGE_BASE}/tag/{tag}"),
            "prerelease": false,
            "draft": false,
            "published_at": "2026-01-15T10:00:00Z",
            "body": "یادداشت انتشار",
        });
        if let Some(map) = value.as_object_mut() {
            for (key, val) in opts {
                map.insert(key.to_string(), val.clone());
            }
        }
        value
    }

    fn fetch_ok(payload: serde_json::Value) -> impl Fn(&str) -> Result<String, FetchError> {
        move |_| Ok(payload.to_string())
    }

    fn fetch_err(
        kind: FetchErrorKind,
        message: &str,
    ) -> impl Fn(&str) -> Result<String, FetchError> + '_ {
        move |_| Err(FetchError::new(kind, message))
    }

    // ---------------- مقایسهٔ نسخه ----------------

    #[test]
    fn version_comparison_is_semver_numeric() {
        // عددی، نه رشته‌ای — 0.10.0 > 0.9.0 (رشته‌ای برعکس می‌داد)
        assert!(is_newer_version("0.10.0", "0.9.0"));
        assert!(is_newer_version("1.0.0", "0.99.99"));
        assert!(is_newer_version("0.3.3", "0.3.2"));
        assert!(is_newer_version("0.4.0", "0.3.9"));
        // برابر و قدیمی‌تر — هیچ اعلان کاذبی
        assert!(!is_newer_version("0.3.2", "0.3.2"));
        assert!(!is_newer_version("0.3.1", "0.3.2"));
        assert!(!is_newer_version("0.2.0", "0.3.2"));
        // برچسب با و بدون v
        assert!(is_newer_version("v0.4.0", "0.3.2"));
        assert!(is_newer_version("0.4.0", "v0.3.2"));
        assert!(is_newer_version("V0.4.0", "v0.3.2"));
        assert!(!is_newer_version("v0.3.2", "v0.3.2"));
        // component-wise: patch < minor < major
        assert!(!is_newer_version("0.3.1", "0.3.2"));
        assert!(is_newer_version("0.3.10", "0.3.9"));
    }

    #[test]
    fn invalid_tags_never_report_update() {
        assert!(!is_newer_version("not-a-version", "0.3.2"));
        assert!(!is_newer_version("", "0.3.2"));
        assert!(!is_newer_version("1.2", "0.3.2"));
        assert!(!is_newer_version("1.2.3.4", "0.3.2"));
        assert!(!is_newer_version("01.2.3", "0.3.2"));
        // prerelease با سه‌جزء بالاتر عددی است — فیلتر prerelease در
        // select_latest_stable قبل از این تابع انجام می‌شود
        assert!(is_newer_version("0.4.0-beta.1", "0.3.2"));
        // نسخهٔ فعلی نامعتبر هم اعلان نمی‌دهد (fail-closed)
        assert!(!is_newer_version("9.9.9", "garbage"));
    }

    #[test]
    fn prerelease_loses_to_stable_with_same_numbers() {
        // هر دو 0.4.0: stable بر prerelease تقدم دارد
        assert!(is_newer_version("0.4.0", "0.4.0-beta.1"));
        assert!(!is_newer_version("0.4.0-beta.1", "0.4.0"));
        assert!(
            !is_newer_version("0.4.0-rc.1", "0.4.0-rc.2"),
            "دو prerelease = برابر"
        );
        // prerelease با سه‌جزء بالاتر نسخهٔ جدید است
        assert!(is_newer_version("0.4.1-beta.1", "0.4.0"));
    }

    // ---------------- انتخاب ریلیز ----------------

    #[test]
    fn drafts_and_prereleases_are_ignored() {
        let payload = json!([
            release_json("0.5.0", &[("draft", json!(true))]),
            release_json("0.6.0", &[("prerelease", json!(true))]),
            release_json("0.4.0", &[]),
        ]);
        let releases: Vec<GhRelease> = serde_json::from_value(payload).unwrap();
        let latest = select_latest_stable(&releases).unwrap();
        assert_eq!(latest.tag_name, "0.4.0");
    }

    #[test]
    fn highest_version_wins_not_first_in_list() {
        // فهرست GitHub بر اساس تاریخ ساخت است — برچسب قدیمی‌تر ممکن است اول بیاید
        let payload = json!([
            release_json("0.3.0", &[]),
            release_json("0.10.0", &[]),
            release_json("0.9.0", &[]),
        ]);
        let releases: Vec<GhRelease> = serde_json::from_value(payload).unwrap();
        let latest = select_latest_stable(&releases).unwrap();
        assert_eq!(latest.tag_name, "0.10.0");
    }

    #[test]
    fn releases_with_invalid_tags_are_skipped() {
        let payload = json!([
            release_json("سامانه-بد", &[]),
            release_json("v", &[]),
            release_json("0.5.0", &[]),
        ]);
        let releases: Vec<GhRelease> = serde_json::from_value(payload).unwrap();
        let latest = select_latest_stable(&releases).unwrap();
        assert_eq!(latest.tag_name, "0.5.0");
    }

    // ---------------- بررسی کامل ----------------

    #[test]
    fn check_reports_update_available_with_details() {
        let payload = json!([release_json(
            "v0.4.0",
            &[("published_at", json!("2026-02-01T12:30:00Z"))]
        )]);
        let fetch = fetch_ok(payload);
        let state = check("0.3.2", &fetch);
        assert_eq!(state.status, UpdateStatus::UpdateAvailable);
        assert_eq!(state.latest_version.as_deref(), Some("0.4.0"));
        assert_eq!(
            state.release_page_url.as_deref(),
            Some("https://github.com/Imanemoon/persian-subtitle-studio/releases/tag/v0.4.0")
        );
        assert!(state.published_at_ms.is_some());
        assert_eq!(state.release_notes.as_deref(), Some("یادداشت انتشار"));
        assert!(state.last_checked_ms.is_some());
        assert!(state.error.is_none());
        assert_eq!(state.current_version, "0.3.2");
    }

    #[test]
    fn equal_or_older_version_is_up_to_date() {
        let fetch = fetch_ok(json!([release_json("0.3.2", &[])]));
        let state = check("0.3.2", &fetch);
        assert_eq!(state.status, UpdateStatus::UpToDate);
        assert!(!matches!(state.status, UpdateStatus::UpdateAvailable));

        let fetch = fetch_ok(json!([release_json("v0.3.1", &[])]));
        let state = check("0.3.2", &fetch);
        assert_eq!(state.status, UpdateStatus::UpToDate);
    }

    #[test]
    fn network_and_rate_limit_and_missing_are_honest() {
        let state = check(
            "0.3.2",
            &fetch_err(FetchErrorKind::Network, "DNS شکست خورد"),
        );
        assert_eq!(state.status, UpdateStatus::Failed);
        assert!(state.error.unwrap().contains("اتصال"));

        let state = check(
            "0.3.2",
            &fetch_err(FetchErrorKind::RateLimited, "کد وضعیت HTTP 403"),
        );
        assert_eq!(state.status, UpdateStatus::Failed);
        assert!(state.error.unwrap().contains("سقف درخواست"));

        let state = check("0.3.2", &fetch_err(FetchErrorKind::NotFound, "۴۰۴"));
        assert_eq!(state.status, UpdateStatus::Failed);
        assert!(state.error.unwrap().contains("ریلیزی"));

        // ۴۰۴ با فهرست خالی → NoReleases (نه Failed)
        let fetch = fetch_ok(json!([]));
        let state = check("0.3.2", &fetch);
        assert_eq!(state.status, UpdateStatus::NoReleases);
    }

    #[test]
    fn malformed_json_and_missing_metadata_are_safe() {
        let malformed = |_: &str| -> Result<String, FetchError> { Ok("{ not json".to_string()) };
        let state = check("0.3.2", &malformed);
        assert_eq!(state.status, UpdateStatus::Failed);
        assert!(state.error.unwrap().contains("parse"));

        // رکوردهای ناقص: بدون html_url و بدون published_at و بدون body
        let payload = json!([{
            "tag_name": "0.4.0",
        }]);
        let fetch = fetch_ok(payload);
        let state = check("0.3.2", &fetch);
        assert_eq!(state.status, UpdateStatus::UpdateAvailable);
        // پیوند از برچسب ساخته می‌شود
        assert_eq!(
            state.release_page_url.as_deref(),
            Some("https://github.com/Imanemoon/persian-subtitle-studio/releases/tag/0.4.0")
        );
        assert!(state.published_at_ms.is_none());
        assert!(state.release_notes.is_none());
    }

    // ---------------- اعتبارسنجی URL ----------------

    #[test]
    fn release_url_allowlist_is_strict() {
        let base = "https://github.com/Imanemoon/persian-subtitle-studio/releases";
        assert!(validate_release_page_url(base).is_some());
        assert!(validate_release_page_url(&format!("{base}/tag/v0.4.0")).is_some());
        assert!(validate_release_page_url(&format!("{base}/latest")).is_some());
        // پروتکل/هاست/مسیر دیگر
        assert!(validate_release_page_url(
            "http://github.com/Imanemoon/persian-subtitle-studio/releases"
        )
        .is_none());
        assert!(validate_release_page_url("https://evil.example.com/releases").is_none());
        assert!(validate_release_page_url(
            "https://github.com/Imanemoon/persian-subtitle-studio/releases-evil/x"
        )
        .is_none());
        assert!(validate_release_page_url("https://github.com/other/repo/releases").is_none());
        // نویسه‌های کنترلی/فاصله
        assert!(validate_release_page_url(&format!("{base}/tag/x y")).is_none());
        assert!(validate_release_page_url("").is_none());
    }

    #[test]
    fn untrusted_html_url_falls_back_to_sanitized_tag() {
        // html_url خارج از allowlist → ساخت از برچسب پاک‌سازی‌شده
        let payload = json!([release_json(
            "0.4.0",
            &[("html_url", json!("https://evil.example.com/steal"))]
        )]);
        let releases: Vec<GhRelease> = serde_json::from_value(payload).unwrap();
        let url = resolve_release_page_url(releases[0].html_url.as_deref(), &releases[0].tag_name);
        assert_eq!(
            url.as_deref(),
            Some("https://github.com/Imanemoon/persian-subtitle-studio/releases/tag/0.4.0")
        );

        // برچسب هم ناامن → صفحهٔ فهرست امن
        let url = resolve_release_page_url(Some("https://evil.example.com"), "bad tag!");
        assert_eq!(url.as_deref(), Some(RELEASES_PAGE_BASE));
    }

    // ---------------- یادداشت و زمان ----------------

    #[test]
    fn notes_are_bounded_and_plain() {
        let long = "a".repeat(700);
        let notes = bounded_notes(&Some(long));
        assert!(notes.unwrap().chars().count() <= 601);
        assert!(bounded_notes(&Some("   ".into())).is_none());
        assert!(bounded_notes(&None).is_none());
    }

    #[test]
    fn published_at_parses_rfc3339_only() {
        assert!(parse_published_at_ms("2026-02-01T12:30:00Z").is_some());
        assert!(parse_published_at_ms("نه-تاریخ").is_none());
        assert!(parse_published_at_ms("2026-13-40T99:99:99Z").is_none());
    }

    // ---------------- cooldown ----------------

    #[test]
    fn cooldown_applies_only_to_successful_checks() {
        let now = 1_000_000_000u64;
        // بررسی موفق تازه → داخل cooldown
        assert!(within_cooldown(Some(now - 1000), true, now));
        // بررسی موفق قدیمی‌تر از ۲۴ ساعت → خارج cooldown
        assert!(!within_cooldown(
            Some(now - UPDATE_CHECK_COOLDOWN_MS - 1),
            true,
            now
        ));
        // بدون نتیجهٔ ذخیره‌شده (شکست) → همیشه بررسی
        assert!(!within_cooldown(Some(now - 1000), false, now));
        assert!(!within_cooldown(None, false, now));
    }

    #[test]
    fn in_flight_guard_is_exclusive() {
        assert!(acquire_check_guard(), "اول باید بگیرد");
        assert!(!acquire_check_guard(), "دوم باید رد شود");
        drop(CheckGuard); // رهاکردن دستی — گارد دوم قابل گرفتن شود
        assert!(acquire_check_guard());
        drop(CheckGuard);
    }
}
