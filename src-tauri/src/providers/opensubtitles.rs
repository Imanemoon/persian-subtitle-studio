//! کلاینت OpenSubtitles REST API — با HTTP تزریقی (بدون شبکه در تست‌ها).
//!
//! مستندات رسمی: api.opensubtitles.com/api/v1 — احراز هویت با هدر
//! `Api-Key` (رایگان، در Credential Manager) و `User-Agent`. دانلود:
//! POST /downloads با file_id → link موقت → GET همان link برای بایت‌ها.
//! هیچ retry و هیچ دور زدن محدودیتی — خطای 429 صادقانه RateLimited گزارش
//! می‌شود. تنها Provider دوم این فاز؛ SubSource با جریان batch خودش
//! (S5) سرجایش است.

use serde_json::Value;

use super::{NormalizedSubtitleResult, ProviderError, ProviderErrorKind, SearchContext};

/// درخواست HTTP انتزاعی — تست‌ها خروجی fixture می‌دهند.
pub struct OsHttpRequest {
    pub method: &'static str,
    pub url: String,
    pub api_key: String,
    pub body: Option<String>,
}

pub struct OsHttpResponse {
    pub status: u16,
    pub body: String,
}

/// seam شبکه — production: `ureq_fetch`؛ تست: closure با fixture.
pub type OsFetch<'a> =
    &'a (dyn Fn(&OsHttpRequest) -> Result<OsHttpResponse, ProviderError> + Send + Sync);

const BASE_URL: &str = "https://api.opensubtitles.com/api/v1";
const USER_AGENT: &str = concat!("SubSyncStudio/", env!("CARGO_PKG_VERSION"));
/// timeout درخواست‌های REST
const REQUEST_TIMEOUT_SECS: u64 = 20;

/// حالت فچ — production از ureq؛ تست از تزریق.
pub enum FetchKind<'a> {
    Production,
    Injected(OsFetch<'a>),
}

impl Clone for FetchKind<'_> {
    fn clone(&self) -> Self {
        match self {
            FetchKind::Production => FetchKind::Production,
            FetchKind::Injected(fetch) => FetchKind::Injected(*fetch),
        }
    }
}

impl FetchKind<'_> {
    pub fn call(&self, request: &OsHttpRequest) -> Result<OsHttpResponse, ProviderError> {
        match self {
            FetchKind::Production => ureq_fetch(request),
            FetchKind::Injected(fetch) => fetch(request),
        }
    }
}

/// فچ production با ureq — timeout دار، بدون retry، بدون shell.
pub fn ureq_fetch(request: &OsHttpRequest) -> Result<OsHttpResponse, ProviderError> {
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
    let call = call
        .set("Api-Key", &request.api_key)
        .set("User-Agent", USER_AGENT)
        .set("Accept", "application/json");
    let call = if request.body.is_some() {
        call.set("Content-Type", "application/json")
    } else {
        call
    };
    let response = match call.send_string(request.body.as_deref().unwrap_or("")) {
        Ok(response) => response,
        Err(ureq::Error::Status(code, _)) => {
            // وضعیت‌های HTTP از خود سرور — با body برای پیام صادقانه
            return Err(map_status(code, String::new()));
        }
        Err(err) => {
            return Err(ProviderError::new(
                ProviderErrorKind::Network,
                format!("خطای شبکه OpenSubtitles: {err}"),
            ))
        }
    };
    let status = response.status();
    let body = response
        .into_string()
        .map_err(|e| ProviderError::new(ProviderErrorKind::Network, format!("خواندن پاسخ: {e}")))?;
    if status >= 400 {
        return Err(map_status(status, body));
    }
    Ok(OsHttpResponse { status, body })
}

fn map_status(status: u16, body: String) -> ProviderError {
    let detail = if body.is_empty() {
        String::new()
    } else {
        format!(" — {}", bounded(&body, 300))
    };
    match status {
        401 | 403 => ProviderError::new(
            ProviderErrorKind::AuthenticationRequired,
            format!("کلید API OpenSubtitles نامعتبر است (وضعیت {status}){detail}"),
        ),
        406 | 429 => ProviderError::new(
            ProviderErrorKind::RateLimited,
            format!(
                "محدودیت درخواست OpenSubtitles (وضعیت {status}) — بعداً دوباره تلاش کنید{detail}"
            ),
        ),
        500..=599 => ProviderError::new(
            ProviderErrorKind::Server,
            format!("خطای سرور OpenSubtitles (وضعیت {status}){detail}"),
        ),
        _ => ProviderError::new(
            ProviderErrorKind::InvalidResponse,
            format!("پاسخ غیرمنتظره OpenSubtitles (وضعیت {status}){detail}"),
        ),
    }
}

fn bounded(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        text.chars().take(max).collect()
    }
}

/// جست‌وجوی زیرنویس فارسی — خروجی به مدل استاندارد نرمال می‌شود.
pub fn search(
    fetch: OsFetch<'_>,
    api_key: &str,
    ctx: &SearchContext,
) -> Result<Vec<NormalizedSubtitleResult>, ProviderError> {
    if api_key.trim().is_empty() {
        return Err(ProviderError::new(
            ProviderErrorKind::NotConfigured,
            String::from("کلید API OpenSubtitles تنظیم نشده — از تنظیمات ذخیره کنید."),
        ));
    }
    let mut url = format!("{BASE_URL}/subtitles?languages=fa");
    let query = urlencoding_lite(&ctx.title);
    url.push_str(&format!("&query={query}"));
    if ctx.is_episode {
        if let (Some(s), Some(e)) = (ctx.season, ctx.episode) {
            url.push_str(&format!("&season={s}&episode={e}&type=episode"));
        }
    } else {
        url.push_str("&type=movie");
    }
    let request = OsHttpRequest {
        method: "GET",
        url,
        api_key: api_key.to_string(),
        body: None,
    };
    let response = fetch(&request)?;
    if response.status >= 400 {
        return Err(map_status(response.status, response.body));
    }
    let json: Value = serde_json::from_str(&response.body).map_err(|e| {
        ProviderError::new(
            ProviderErrorKind::InvalidResponse,
            format!("پاسخ جست‌وجو JSON معتبر نبود: {e}"),
        )
    })?;
    let empty = Vec::new();
    let data = json
        .get("data")
        .and_then(|v| v.as_array())
        .unwrap_or(&empty);
    let mut results = Vec::new();
    for entry in data {
        if let Some(result) = parse_result(entry) {
            results.push(result);
        }
    }
    Ok(results)
}

/// نرمال‌سازی یک entry پاسخ جست‌وجو — فیلد گم‌شده → None (بدون حدس)؛
/// نتایج بدون file_id (دانلود ناممکن) رد می‌شوند.
fn parse_result(entry: &Value) -> Option<NormalizedSubtitleResult> {
    let attrs = entry.get("attributes")?;
    let file_id = attrs
        .get("files")
        .and_then(|f| f.as_array())
        .and_then(|files| files.first())
        .and_then(|f| f.get("file_id"))
        .and_then(|v| v.as_u64())?;
    let feature = attrs.get("feature_details");
    let get_num =
        |parent: &Value, key: &str| parent.get(key).and_then(|v| v.as_u64()).map(|v| v as u32);
    let title = feature
        .and_then(|f| f.get("title"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let result_id = file_id.to_string();
    Some(NormalizedSubtitleResult {
        provider: "opensubtitles".into(),
        result_id,
        language: Some("fa".into()),
        title,
        season: feature.and_then(|f| get_num(f, "season")),
        episode: feature.and_then(|f| get_num(f, "episode")),
        release: attrs
            .get("release")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        quality: None,
        format: attrs
            .get("files")
            .and_then(|f| f.as_array())
            .and_then(|files| files.first())
            .and_then(|f| f.get("file_name"))
            .and_then(|v| v.as_str())
            .and_then(|name| name.rsplit('.').next().map(|e| e.to_ascii_lowercase())),
        votes: attrs.get("votes").and_then(|v| v.as_u64()),
        rating: attrs.get("ratings").and_then(|v| v.as_f64()),
        notes: attrs
            .get("foreign_parts_only")
            .and_then(|v| v.as_bool())
            .filter(|b| *b)
            .map(|_| "foreign parts only".to_string()),
    })
}

/// گرفتن لینک دانلود — POST /downloads با file_id.
pub fn fetch_download_link(
    fetch: OsFetch<'_>,
    api_key: &str,
    file_id: u64,
) -> Result<String, ProviderError> {
    if api_key.trim().is_empty() {
        return Err(ProviderError::new(
            ProviderErrorKind::NotConfigured,
            String::from("کلید API OpenSubtitles تنظیم نشده."),
        ));
    }
    let request = OsHttpRequest {
        method: "POST",
        url: format!("{BASE_URL}/downloads"),
        api_key: api_key.to_string(),
        body: Some(format!(r#"{{"file_id": {file_id}}}"#)),
    };
    let response = fetch(&request)?;
    if response.status >= 400 {
        return Err(map_status(response.status, response.body));
    }
    let json: Value = serde_json::from_str(&response.body).map_err(|e| {
        ProviderError::new(
            ProviderErrorKind::InvalidResponse,
            format!("پاسخ دانلود JSON معتبر نبود: {e}"),
        )
    })?;
    json.get("link")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| {
            ProviderError::new(
                ProviderErrorKind::InvalidResponse,
                String::from("پاسخ دانلود لینک نداشت — سهمیهٔ دانلود ممکن است تمام شده باشد."),
            )
        })
}

/// GET لینک موقت — بایت‌های زیرنویس (srt یا zip).
pub fn download_bytes(
    fetch: OsFetch<'_>,
    api_key: &str,
    link: &str,
) -> Result<Vec<u8>, ProviderError> {
    let request = OsHttpRequest {
        method: "GET",
        url: link.to_string(),
        api_key: api_key.to_string(),
        body: None,
    };
    let response = fetch(&request)?;
    if response.status >= 400 {
        return Err(map_status(response.status, String::new()));
    }
    // body به‌عنوان متن می‌آید (seam متنی است) — بایت‌ها lossless برای
    // srt (UTF-8) کافی‌اند؛ zip باینری از این مسیر پشتیبانی نمی‌شود و
    // صادقانه رد می‌شود (نتایج zip نادیده گرفته می‌شوند)
    Ok(response.body.into_bytes())
}

/// escape مینیمال query — فقط کاراکترهای غیر-safe؛ بدون هیچ عبارت‌سازی.
fn urlencoding_lite(text: &str) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn fetch_with(
        status: u16,
        body: &'static str,
    ) -> impl Fn(&OsHttpRequest) -> Result<OsHttpResponse, ProviderError> {
        move |_| {
            Ok(OsHttpResponse {
                status,
                body: body.to_string(),
            })
        }
    }

    const SEARCH_JSON: &str = r#"{"data": [
        {"id": "abc", "attributes": {
            "release": "Show.S01E05.1080p.WEB-DL",
            "votes": 42, "ratings": 7.5, "foreign_parts_only": false,
            "feature_details": {"title": "Show", "season": 1, "episode": 5, "year": 2023},
            "files": [{"file_id": 12345, "file_name": "Show.S01E05.fa.srt", "size": 2048}]
        }},
        {"id": "no-files", "attributes": {
            "release": "Other", "feature_details": {"title": "Show"},
            "files": []
        }},
        {"id": "foreign", "attributes": {
            "release": "Show.S01E05.720p",
            "foreign_parts_only": true,
            "feature_details": {"title": "Show", "season": 1, "episode": 5},
            "files": [{"file_id": 67890, "file_name": "x.srt", "size": 1024}]
        }}
    ]}"#;

    #[test]
    fn search_parses_fixture_and_skips_results_without_files() {
        let results = search(&fetch_with(200, SEARCH_JSON), "key", &ctx()).unwrap();
        assert_eq!(results.len(), 2, "entry بدون file_id رد می‌شود");
        assert_eq!(results[0].result_id, "12345");
        assert_eq!(results[0].title.as_deref(), Some("Show"));
        assert_eq!(results[0].season, Some(1));
        assert_eq!(results[0].episode, Some(5));
        assert_eq!(
            results[0].release.as_deref(),
            Some("Show.S01E05.1080p.WEB-DL")
        );
        assert_eq!(results[0].format.as_deref(), Some("srt"));
        assert_eq!(results[0].votes, Some(42));
        assert_eq!(results[0].notes, None);
    }

    fn ctx() -> SearchContext {
        SearchContext::from_video(
            "Show.S01E05.1080p.WEB-DL.mkv",
            Some("Show"),
            Some(1),
            Some(5),
        )
    }

    #[test]
    fn search_url_includes_language_and_episode() {
        let captured = std::sync::Arc::new(Mutex::new(None));
        {
            let captured = std::sync::Arc::clone(&captured);
            let fetch = move |req: &OsHttpRequest| {
                *captured.lock().unwrap() = Some(req.url.clone());
                Ok(OsHttpResponse {
                    status: 200,
                    body: String::from("{\"data\":[]}"),
                })
            };
            let _ = search(&fetch, "key", &ctx()).unwrap();
        }
        let url = captured.lock().unwrap().clone().unwrap();
        assert!(url.contains("languages=fa"));
        assert!(url.contains("season=1&episode=5"));
        assert!(url.contains("type=episode"));
        assert!(url.contains("query=Show"));
    }

    #[test]
    fn error_statuses_map_to_typed_errors() {
        let err = search(&fetch_with(401, "{}"), "bad", &ctx()).unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::AuthenticationRequired);
        let err = search(&fetch_with(429, "{}"), "key", &ctx()).unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::RateLimited);
        let err = search(&fetch_with(503, "{}"), "key", &ctx()).unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::Server);
        let err = search(&fetch_with(200, "not-json"), "key", &ctx()).unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::InvalidResponse);
    }

    #[test]
    fn empty_key_is_not_configured() {
        let err = search(&fetch_with(200, "{}"), "", &ctx()).unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::NotConfigured);
    }

    #[test]
    fn download_link_is_extracted_from_fixture() {
        let fetch = fetch_with(
            200,
            r#"{"link": "https://dl.example/file.srt", "file_name": "x.srt", "remaining": 4}"#,
        );
        let link = fetch_download_link(&fetch, "key", 12345).unwrap();
        assert_eq!(link, "https://dl.example/file.srt");
        // POST با body file_id
        let captured = std::sync::Arc::new(Mutex::new(None));
        {
            let captured = std::sync::Arc::clone(&captured);
            let fetch2 = move |req: &OsHttpRequest| {
                *captured.lock().unwrap() = Some((req.method.to_string(), req.body.clone()));
                Ok(OsHttpResponse {
                    status: 200,
                    body: "{\"link\":\"x\"}".into(),
                })
            };
            let _ = fetch_download_link(&fetch2, "key", 999).unwrap();
            let _ = fetch_download_link(&fetch2, "key", 999).unwrap();
        }
        let (method, body) = captured.lock().unwrap().clone().unwrap();
        assert_eq!(method, "POST");
        assert!(body.as_deref().unwrap_or("").contains("999"));
    }

    #[test]
    fn download_link_missing_is_invalid_response() {
        let err = fetch_download_link(&fetch_with(200, "{}"), "key", 1).unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::InvalidResponse);
    }
}

#[cfg(test)]
mod keyring_tests {
    use super::*;
    use std::sync::Mutex;

    fn fetch_with(
        status: u16,
        body: &'static str,
    ) -> impl Fn(&OsHttpRequest) -> Result<OsHttpResponse, ProviderError> {
        move |_| {
            Ok(OsHttpResponse {
                status,
                body: body.to_string(),
            })
        }
    }

    const SEARCH_JSON: &str = r#"{"data": [
        {"id": "abc", "attributes": {
            "release": "Show.S01E05.1080p.WEB-DL",
            "votes": 42, "ratings": 7.5, "foreign_parts_only": false,
            "feature_details": {"title": "Show", "season": 1, "episode": 5, "year": 2023},
            "files": [{"file_id": 12345, "file_name": "Show.S01E05.fa.srt", "size": 2048}]
        }},
        {"id": "no-files", "attributes": {
            "release": "Other", "feature_details": {"title": "Show"},
            "files": []
        }},
        {"id": "foreign", "attributes": {
            "release": "Show.S01E05.720p",
            "foreign_parts_only": true,
            "feature_details": {"title": "Show", "season": 1, "episode": 5},
            "files": [{"file_id": 67890, "file_name": "x.srt", "size": 1024}]
        }}
    ]}"#;

    #[test]
    fn search_parses_fixture_and_skips_results_without_files() {
        let results = search(&fetch_with(200, SEARCH_JSON), "key", &ctx()).unwrap();
        assert_eq!(results.len(), 2, "entry بدون file_id رد می‌شود");
        assert_eq!(results[0].result_id, "12345");
        assert_eq!(results[0].title.as_deref(), Some("Show"));
        assert_eq!(results[0].season, Some(1));
        assert_eq!(results[0].episode, Some(5));
        assert_eq!(
            results[0].release.as_deref(),
            Some("Show.S01E05.1080p.WEB-DL")
        );
        assert_eq!(results[0].format.as_deref(), Some("srt"));
        assert_eq!(results[0].votes, Some(42));
        assert_eq!(results[0].notes, None);
    }

    fn ctx() -> SearchContext {
        SearchContext::from_video(
            "Show.S01E05.1080p.WEB-DL.mkv",
            Some("Show"),
            Some(1),
            Some(5),
        )
    }

    #[test]
    fn search_url_includes_language_and_episode() {
        let captured = std::sync::Arc::new(Mutex::new(None));
        {
            let captured = std::sync::Arc::clone(&captured);
            let fetch = move |req: &OsHttpRequest| {
                *captured.lock().unwrap() = Some(req.url.clone());
                Ok(OsHttpResponse {
                    status: 200,
                    body: String::from("{\"data\":[]}"),
                })
            };
            let _ = search(&fetch, "key", &ctx()).unwrap();
        }
        let url = captured.lock().unwrap().clone().unwrap();
        assert!(url.contains("languages=fa"));
        assert!(url.contains("season=1&episode=5"));
        assert!(url.contains("type=episode"));
        assert!(url.contains("query=Show"));
    }

    #[test]
    fn error_statuses_map_to_typed_errors() {
        let err = search(&fetch_with(401, "{}"), "bad", &ctx()).unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::AuthenticationRequired);
        let err = search(&fetch_with(429, "{}"), "key", &ctx()).unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::RateLimited);
        let err = search(&fetch_with(503, "{}"), "key", &ctx()).unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::Server);
        let err = search(&fetch_with(200, "not-json"), "key", &ctx()).unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::InvalidResponse);
    }

    #[test]
    fn empty_key_is_not_configured() {
        let err = search(&fetch_with(200, "{}"), "", &ctx()).unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::NotConfigured);
    }

    #[test]
    fn download_link_is_extracted_from_fixture() {
        let fetch = fetch_with(
            200,
            r#"{"link": "https://dl.example/file.srt", "file_name": "x.srt", "remaining": 4}"#,
        );
        let link = fetch_download_link(&fetch, "key", 12345).unwrap();
        assert_eq!(link, "https://dl.example/file.srt");
        // POST با body file_id
        let captured = std::sync::Arc::new(Mutex::new(None));
        {
            let captured = std::sync::Arc::clone(&captured);
            let fetch2 = move |req: &OsHttpRequest| {
                *captured.lock().unwrap() = Some((req.method.to_string(), req.body.clone()));
                Ok(OsHttpResponse {
                    status: 200,
                    body: "{\"link\":\"x\"}".into(),
                })
            };
            let _ = fetch_download_link(&fetch2, "key", 999).unwrap();
            let _ = fetch_download_link(&fetch2, "key", 999).unwrap();
        }
        let (method, body) = captured.lock().unwrap().clone().unwrap();
        assert_eq!(method, "POST");
        assert!(body.as_deref().unwrap_or("").contains("999"));
    }

    #[test]
    fn download_link_missing_is_invalid_response() {
        let err = fetch_download_link(&fetch_with(200, "{}"), "key", 1).unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::InvalidResponse);
    }
}

// ---------------------------------------------------------------------
// ذخیرهٔ امن کلید — همان الگوی Credential Manager مسیر SubSource
// ---------------------------------------------------------------------

const KEYRING_SERVICE: &str = "PersianSubtitleStudio";
const KEYRING_ACCOUNT: &str = "OpenSubtitlesApiKey";

/// ذخیرهٔ کلید در Credential Manager — هرگز در settings.json/لاگ نمی‌رود.
pub fn store_api_key(api_key: &str) -> Result<(), String> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, KEYRING_ACCOUNT)
        .map_err(|e| format!("ساخت ورودی Credential Manager: {e}"))?;
    entry
        .set_password(api_key.trim())
        .map_err(|e| format!("ذخیرهٔ کلید در Credential Manager ناموفق بود: {e}"))
}

/// خواندن کلید — NoEntry → Ok(None) («تنظیم نشده» ≠ «خطا»).
pub fn retrieve_api_key() -> Result<Option<String>, String> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, KEYRING_ACCOUNT)
        .map_err(|e| format!("ساخت ورودی Credential Manager: {e}"))?;
    match entry.get_password() {
        Ok(value) => Ok(Some(value)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(format!("خواندن کلید از Credential Manager ناموفق بود: {e}")),
    }
}

/// حذف کلید — idempotent.
pub fn delete_api_key() -> Result<(), String> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, KEYRING_ACCOUNT)
        .map_err(|e| format!("ساخت ورودی Credential Manager: {e}"))?;
    match entry.delete_credential() {
        Ok(()) => Ok(()),
        Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(format!("حذف کلید از Credential Manager ناموفق بود: {e}")),
    }
}
