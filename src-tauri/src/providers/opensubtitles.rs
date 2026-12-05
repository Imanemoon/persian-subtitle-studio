//! کلاینت OpenSubtitles REST API — با HTTP تزریقی (بدون شبکه در تست‌ها).
//!
//! مستندات رسمی: api.opensubtitles.com/api/v1 — احراز هویت با هدر
//! `Api-Key` (رایگان، در Credential Manager) و `User-Agent`. دانلود:
//! POST /downloads با file_id → link موقت → GET همان link برای بایت‌ها.
//! هیچ retry و هیچ دور زدن محدودیتی — خطای 429 صادقانه RateLimited گزارش
//! می‌شود. روی همان seam یکتای HTTP همهٔ Providerها می‌رود.

use serde_json::Value;

use super::{
    urlencode_component, HttpRequest, NormalizedSubtitleResult, ProviderError, ProviderErrorKind,
    SearchContext, USER_AGENT,
};

const BASE_URL: &str = "https://api.opensubtitles.com/api/v1";

fn os_request(
    method: &'static str,
    url: String,
    api_key: &str,
    body: Option<String>,
) -> HttpRequest {
    HttpRequest {
        method,
        url,
        headers: vec![
            ("Api-Key", api_key.to_string()),
            ("User-Agent", USER_AGENT.to_string()),
            ("Accept", "application/json".to_string()),
        ],
        body: body.map(|b| b.into_bytes()),
    }
}

/// جست‌وجوی زیرنویس فارسی — خروجی به مدل استاندارد نرمال می‌شود.
pub fn search(
    fetch: super::HttpFetchKind<'_>,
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
    let query = urlencode_component(&ctx.title);
    url.push_str(&format!("&query={query}"));
    if ctx.is_episode {
        if let (Some(s), Some(e)) = (ctx.season, ctx.episode) {
            url.push_str(&format!("&season={s}&episode={e}&type=episode"));
        }
    } else {
        url.push_str("&type=movie");
    }
    let response = fetch.call(&os_request("GET", url, api_key, None))?;
    if response.status >= 400 {
        return Err(map_status(response.status, response.body));
    }
    let json: Value = parse_json(&response.body)?;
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

fn parse_json(bytes: &[u8]) -> Result<Value, ProviderError> {
    let text = std::str::from_utf8(bytes).map_err(|_| {
        ProviderError::new(
            ProviderErrorKind::InvalidResponse,
            String::from("پاسخ منبع UTF-8 معتبر نبود."),
        )
    })?;
    serde_json::from_str(text).map_err(|e| {
        ProviderError::new(
            ProviderErrorKind::InvalidResponse,
            format!("پاسخ JSON معتبر نبود: {e}"),
        )
    })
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
    fetch: super::HttpFetchKind<'_>,
    api_key: &str,
    file_id: u64,
) -> Result<String, ProviderError> {
    if api_key.trim().is_empty() {
        return Err(ProviderError::new(
            ProviderErrorKind::NotConfigured,
            String::from("کلید API OpenSubtitles تنظیم نشده."),
        ));
    }
    let request = os_request(
        "POST",
        format!("{BASE_URL}/downloads"),
        api_key,
        Some(format!(r#"{{"file_id": {file_id}}}"#)),
    );
    let response = fetch.call(&request)?;
    if response.status >= 400 {
        return Err(map_status(response.status, response.body));
    }
    let json = parse_json(&response.body)?;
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

/// GET لینک موقت — بایت‌های زیرنویس (srt مستقیم؛ ZIP هم اکنون باینری سالم می‌آید).
pub fn download_bytes(
    fetch: super::HttpFetchKind<'_>,
    api_key: &str,
    link: &str,
) -> Result<Vec<u8>, ProviderError> {
    let request = os_request("GET", link.to_string(), api_key, None);
    let response = fetch.call(&request)?;
    if response.status >= 400 {
        return Err(map_status(response.status, response.body));
    }
    Ok(response.body)
}

fn map_status(status: u16, body: Vec<u8>) -> ProviderError {
    // 406 در OpenSubtitles یعنی سقف دانلود، نه «پاسخ نامعتبر» — مثل 429
    let kind = if status == 406 {
        ProviderErrorKind::RateLimited
    } else {
        super::map_status_kind(status)
    };
    let detail = String::from_utf8_lossy(&body)
        .chars()
        .take(120)
        .collect::<String>();
    ProviderError::new(
        kind,
        format!("پاسخ HTTP {status} از OpenSubtitles: {detail}"),
    )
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::{HttpFetchKind, HttpResponse};
    use std::sync::Mutex;

    fn fetch_with(
        status: u16,
        body: &'static str,
    ) -> impl Fn(&HttpRequest) -> Result<HttpResponse, ProviderError> {
        move |_| {
            Ok(HttpResponse {
                status,
                body: body.as_bytes().to_vec(),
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

    fn ctx() -> SearchContext {
        SearchContext::from_video(
            "Show.S01E05.1080p.WEB-DL.mkv",
            Some("Show"),
            Some(1),
            Some(5),
        )
    }

    #[test]
    fn search_parses_fixture_and_skips_results_without_files() {
        let results = search(
            HttpFetchKind::Injected(&fetch_with(200, SEARCH_JSON)),
            "key",
            &ctx(),
        )
        .unwrap();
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

    #[test]
    fn search_url_includes_language_and_episode() {
        let captured = std::sync::Arc::new(Mutex::new(None));
        {
            let captured = std::sync::Arc::clone(&captured);
            let fetch = move |req: &HttpRequest| {
                *captured.lock().unwrap() = Some(req.url.clone());
                Ok(HttpResponse {
                    status: 200,
                    body: br#"{"data":[]}"#.to_vec(),
                })
            };
            let _ = search(HttpFetchKind::Injected(&fetch), "key", &ctx()).unwrap();
        }
        let url = captured.lock().unwrap().clone().unwrap();
        assert!(url.contains("languages=fa"));
        assert!(url.contains("season=1&episode=5"));
        assert!(url.contains("type=episode"));
        assert!(url.contains("query=Show"));
        // هدر احراز هویت روی درخواست است
        let captured2 = std::sync::Arc::new(Mutex::new(None));
        {
            let captured2 = std::sync::Arc::clone(&captured2);
            let fetch = move |req: &HttpRequest| {
                *captured2.lock().unwrap() = Some(
                    req.headers
                        .iter()
                        .find(|(name, _)| *name == "Api-Key")
                        .map(|(_, v)| v.clone())
                        .unwrap_or_default(),
                );
                Ok(HttpResponse {
                    status: 200,
                    body: br#"{"data":[]}"#.to_vec(),
                })
            };
            let _ = search(HttpFetchKind::Injected(&fetch), "secret-key", &ctx()).unwrap();
        }
        assert_eq!(captured2.lock().unwrap().as_deref(), Some("secret-key"));
    }

    #[test]
    fn error_statuses_map_to_typed_errors() {
        let err = search(
            HttpFetchKind::Injected(&fetch_with(401, "{}")),
            "bad",
            &ctx(),
        )
        .unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::AuthenticationRequired);
        let err = search(
            HttpFetchKind::Injected(&fetch_with(429, "{}")),
            "key",
            &ctx(),
        )
        .unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::RateLimited);
        // 406 در OpenSubtitles = سقف دانلود
        let err = search(
            HttpFetchKind::Injected(&fetch_with(406, "{}")),
            "key",
            &ctx(),
        )
        .unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::RateLimited);
        let err = search(
            HttpFetchKind::Injected(&fetch_with(503, "{}")),
            "key",
            &ctx(),
        )
        .unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::Server);
        let err = search(
            HttpFetchKind::Injected(&fetch_with(200, "not-json")),
            "key",
            &ctx(),
        )
        .unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::InvalidResponse);
    }

    #[test]
    fn empty_key_is_not_configured() {
        let err = search(HttpFetchKind::Injected(&fetch_with(200, "{}")), "", &ctx()).unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::NotConfigured);
    }

    #[test]
    fn download_link_is_extracted_from_fixture() {
        let fetch = fetch_with(
            200,
            r#"{"link": "https://dl.example/file.srt", "file_name": "x.srt", "remaining": 4}"#,
        );
        let link = fetch_download_link(HttpFetchKind::Injected(&fetch), "key", 12345).unwrap();
        assert_eq!(link, "https://dl.example/file.srt");
        // POST با body file_id
        let captured = std::sync::Arc::new(Mutex::new(None));
        {
            let captured = std::sync::Arc::clone(&captured);
            let fetch2 = move |req: &HttpRequest| {
                *captured.lock().unwrap() = Some((
                    req.method.to_string(),
                    req.body
                        .as_ref()
                        .map(|b| String::from_utf8_lossy(b).into_owned()),
                ));
                Ok(HttpResponse {
                    status: 200,
                    body: br#"{"link":"x"}"#.to_vec(),
                })
            };
            let _ = fetch_download_link(HttpFetchKind::Injected(&fetch2), "key", 999).unwrap();
            let _ = fetch_download_link(HttpFetchKind::Injected(&fetch2), "key", 999).unwrap();
        }
        let (method, body) = captured.lock().unwrap().clone().unwrap();
        assert_eq!(method, "POST");
        assert!(body.as_deref().unwrap_or("").contains("999"));
    }

    #[test]
    fn download_link_missing_is_invalid_response() {
        let err = fetch_download_link(HttpFetchKind::Injected(&fetch_with(200, "{}")), "key", 1)
            .unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::InvalidResponse);
    }

    #[test]
    fn download_bytes_pass_through_binary() {
        // ZIP باینری حالا از seam یکتا سالم می‌گذرد (بهبود واقعی مسیر قدیمی)
        let fetch = fetch_with(200, "PK\x03\x04binary-zip");
        let bytes = download_bytes(
            HttpFetchKind::Injected(&fetch),
            "key",
            "https://dl.example/x.zip",
        )
        .unwrap();
        assert_eq!(&bytes[..4], b"PK\x03\x04");
    }
}
