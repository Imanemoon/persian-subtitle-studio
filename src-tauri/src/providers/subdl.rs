//! کلاینت SubDL — منبع با API رسمی و کلید رایگان (اختیاری برای کاربر).
//!
//! مستندات رسمی: subdl.com/api-doc — جست‌وجو: GET `api.subdl.com/api/v1/subtitles`
//! با `api_key` + `film_name` یا `imdb_id` + `type=tv|movie` + `season_number`/
//! `episode_number` + `languages=fa`؛ دانلود: GET `dl.subdl.com{url}`.
//! کلید رایگان از subdl.com/api — در Credential Manager، هرگز در
//! settings.json/لاگ. بدون کلید، Provider صادقانه NotConfigured می‌دهد و
//! بقیهٔ منابع کارشان را می‌کنند. بسته‌های فصل کامل (full_season) و
//! زیرنویس‌های ترجمهٔ AI در این نسخه عمداً استفاده نمی‌شوند — عضو تک‌قسمتی
//! قطعی‌تر است و ترجمهٔ AI کیفیت متفاوتی دارد.

use serde_json::Value;

use super::{
    urlencode_component, HttpFetchKind, HttpRequest, NormalizedSubtitleResult, ProviderError,
    ProviderErrorKind, SearchContext, USER_AGENT,
};

const API_BASE: &str = "https://api.subdl.com/api/v1";
const DL_BASE: &str = "https://dl.subdl.com";

fn request(url: String) -> HttpRequest {
    HttpRequest {
        method: "GET",
        url,
        headers: vec![
            ("User-Agent", USER_AGENT.to_string()),
            ("Accept", "application/json".to_string()),
        ],
        body: None,
    }
}

/// جست‌وجوی زیرنویس فارسی — بدون کلید همیشه NotConfigured (بدون شبکه).
pub fn search(
    fetch: HttpFetchKind<'_>,
    api_key: Option<&str>,
    ctx: &SearchContext,
) -> Result<Vec<NormalizedSubtitleResult>, ProviderError> {
    let Some(api_key) = api_key.map(str::trim).filter(|k| !k.is_empty()) else {
        return Err(ProviderError::new(
            ProviderErrorKind::NotConfigured,
            String::from("کلید API SubDL تنظیم نشده — بدون آن این منبع در جست‌وجو نیست."),
        ));
    };
    let mut url = format!(
        "{API_BASE}/subtitles?api_key={}",
        urlencode_component(api_key)
    );
    url.push_str("&languages=fa&releases=1");
    if ctx.is_episode {
        url.push_str("&type=tv");
        if let (Some(s), Some(e)) = (ctx.season, ctx.episode) {
            url.push_str(&format!("&season_number={s}&episode_number={e}"));
        }
    } else {
        url.push_str("&type=movie");
    }
    url.push_str(&format!("&film_name={}", urlencode_component(&ctx.title)));
    let response = fetch.call(&request(url))?;
    if response.status >= 400 {
        return Err(map_status(response.status, response.body));
    }
    let json = parse_json(&response.body)?;
    // خطای سطح API (مثل کلید نامعتبر) در JSON 200 هم می‌آید
    if let Some(error) = json.get("error").and_then(|v| v.as_str()) {
        return Err(ProviderError::new(
            ProviderErrorKind::InvalidResponse,
            format!("پاسخ خطای SubDL: {error}"),
        ));
    }
    let empty = Vec::new();
    let data = json
        .get("subtitles")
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

/// نرمال‌سازی یک entry پاسخ — فیلد گم‌شده → None (بدون حدس)؛
/// نتایج بدون url دانلود یا ترجمهٔ AI یا بستهٔ فصل کامل رد می‌شوند.
fn parse_result(entry: &Value) -> Option<NormalizedSubtitleResult> {
    if entry.get("ai_translated").and_then(|v| v.as_bool()) == Some(true) {
        return None;
    }
    if entry.get("full_season").and_then(|v| v.as_bool()) == Some(true) {
        return None;
    }
    let url_path = entry.get("url").and_then(|v| v.as_str())?;
    if !url_path.starts_with('/') || url_path.contains("..") {
        return None; // مسیر دانلود باید نسبی و امن باشد — بازسازی در دانلود
    }
    let result_id = url_path.to_string();
    let season_raw = entry.get("season").and_then(|v| v.as_u64()).unwrap_or(0);
    let episode_raw = entry.get("episode").and_then(|v| v.as_u64()).unwrap_or(0);
    // API فصل/قسمتِ خالی را 0 می‌فرستد — 0 یعنی «ندارد»، نه فصل صفر واقعی
    let season = (season_raw > 0).then_some(season_raw as u32);
    let episode = (episode_raw > 0).then_some(episode_raw as u32);
    let release = entry
        .get("releaseName")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .or_else(|| {
            entry
                .get("releases")
                .and_then(|v| v.as_array())
                .and_then(|a| a.first())
                .and_then(|r| r.as_str())
                .map(|s| s.to_string())
        });
    // عنوانِ قابل‌مقایسه از نام رلیز — نه رشتهٔ خام با نقطه/گروه رلیز؛
    // وگرنه نتیجهٔ فیلمِ SubDL هرگز با عنوان ویدیو تطبیق نمی‌خورد.
    let title = release
        .as_deref()
        .and_then(|release| {
            crate::scanner::naming::parse_movie_identity(release).map(|identity| identity.title)
        })
        .filter(|title| !title.is_empty())
        .or_else(|| {
            entry
                .get("name")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
        });
    Some(NormalizedSubtitleResult {
        provider: "subdl".into(),
        result_id,
        language: Some("fa".into()),
        title,
        season,
        episode,
        release,
        quality: None,
        format: None,
        votes: None,
        rating: None,
        notes: None,
    })
}

/// دانلود مستقیم از dl.subdl.com — مسیر نسبی از پاسخ جست‌وجو (opaque).
pub fn download_bytes(fetch: HttpFetchKind<'_>, url_path: &str) -> Result<Vec<u8>, ProviderError> {
    if !url_path.starts_with('/') || url_path.contains("..") {
        return Err(ProviderError::new(
            ProviderErrorKind::InvalidResponse,
            String::from("مسیر دانلود SubDL نامعتبر بود."),
        ));
    }
    let url = format!("{DL_BASE}{url_path}");
    let response = fetch.call(&request(url))?;
    if response.status >= 400 {
        return Err(map_status(response.status, response.body));
    }
    Ok(response.body)
}

fn map_status(status: u16, body: Vec<u8>) -> ProviderError {
    let kind = super::map_status_kind(status);
    let detail = String::from_utf8_lossy(&body)
        .chars()
        .take(120)
        .collect::<String>();
    ProviderError::new(kind, format!("پاسخ HTTP {status} از SubDL: {detail}"))
}

// ---------------------------------------------------------------------
// ذخیرهٔ امن کلید — همان الگوی Credential Manager مسیر OpenSubtitles
// ---------------------------------------------------------------------

const KEYRING_SERVICE: &str = "PersianSubtitleStudio";
const KEYRING_ACCOUNT: &str = "SubdlApiKey";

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
    use crate::providers::HttpResponse;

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

    const SEARCH_JSON: &str = r#"{"status": true, "subtitles": [
        {"name": "Show.S01E05.Persian.srt", "url": "/s/abc/file.srt", "language": "FA",
         "releaseName": "Show.S01E05.1080p.WEB-DL", "season": 1, "episode": 5},
        {"name": "ai-one", "url": "/s/def/ai.srt", "language": "FA",
         "ai_translated": true, "season": 1, "episode": 5},
        {"name": "season-pack", "url": "/s/pack/zip.zip", "language": "FA",
         "full_season": true, "season": 1, "episode": 0},
        {"name": "no-url", "language": "FA", "season": 1, "episode": 5}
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
    fn without_key_is_not_configured_without_any_request() {
        // حتماً باید بدون تماس شبکه باشد — closure هر تماسی را panic می‌کند
        let fetch = |_: &HttpRequest| -> Result<HttpResponse, ProviderError> {
            panic!("بدون کلید نباید درخواستی برود");
        };
        let fetch = HttpFetchKind::Injected(&fetch);
        let err = search(fetch, None, &ctx()).unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::NotConfigured);
        let err = search(fetch, Some("   "), &ctx()).unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::NotConfigured);
    }

    #[test]
    fn search_parses_fixture_and_filters_ai_and_season_packs() {
        let results = search(
            HttpFetchKind::Injected(&fetch_with(200, SEARCH_JSON)),
            Some("key"),
            &ctx(),
        )
        .unwrap();
        assert_eq!(results.len(), 1, "AI و بستهٔ فصل و بی‌url رد می‌شوند");
        assert_eq!(results[0].provider, "subdl");
        assert_eq!(
            results[0].result_id, "/s/abc/file.srt",
            "شناسهٔ دانلود باید مسیر نسبی امن باشد، نه نام فایل"
        );
        assert_eq!(
            results[0].release.as_deref(),
            Some("Show.S01E05.1080p.WEB-DL")
        );
        assert_eq!(results[0].season, Some(1));
        assert_eq!(results[0].episode, Some(5));
    }

    #[test]
    fn movie_release_name_becomes_searchable_title() {
        let entry = serde_json::json!({
            "name": "Movie.A.2023.fa.srt",
            "url": "/s/movie/file.srt",
            "releaseName": "Movie.A.2023.1080p.BluRay.x264-GROUP",
            "season": 0,
            "episode": 0
        });
        let result = parse_result(&entry).expect("entry معتبر");
        assert_eq!(result.title.as_deref(), Some("movie a 2023"));
        assert_eq!(
            result.release.as_deref(),
            Some("Movie.A.2023.1080p.BluRay.x264-GROUP")
        );
        assert_eq!(result.season, None);
        assert_eq!(result.episode, None);
    }

    #[test]
    fn api_error_payload_is_reported_even_with_http_200() {
        let err = search(
            HttpFetchKind::Injected(&fetch_with(200, r#"{"error": "invalid api key"}"#)),
            Some("bad"),
            &ctx(),
        )
        .unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::InvalidResponse);
    }

    #[test]
    fn search_url_includes_episode_params_and_keeps_key_in_url() {
        let captured = std::sync::Arc::new(std::sync::Mutex::new(None));
        {
            let captured = std::sync::Arc::clone(&captured);
            let fetch = move |req: &HttpRequest| {
                *captured.lock().unwrap() = Some(req.url.clone());
                Ok(HttpResponse {
                    status: 200,
                    body: br#"{"subtitles": []}"#.to_vec(),
                })
            };
            let _ = search(HttpFetchKind::Injected(&fetch), Some("secret"), &ctx()).unwrap();
        }
        let url = captured.lock().unwrap().clone().unwrap();
        assert!(url.contains("api_key=secret"));
        assert!(url.contains("type=tv"));
        assert!(url.contains("season_number=1&episode_number=5"));
        assert!(url.contains("languages=fa"));
        assert!(url.contains("film_name=Show"));
        // کلید هرگز در پیام خطا نمی‌آید
        let err = search(
            HttpFetchKind::Injected(&fetch_with(403, "forbidden")),
            Some("secret"),
            &ctx(),
        )
        .unwrap_err();
        assert!(!err.message.contains("secret"), "{}", err.message);
    }

    #[test]
    fn error_statuses_map_to_typed_errors() {
        let err = search(
            HttpFetchKind::Injected(&fetch_with(429, "slow")),
            Some("key"),
            &ctx(),
        )
        .unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::RateLimited);
        let err = search(
            HttpFetchKind::Injected(&fetch_with(503, "down")),
            Some("key"),
            &ctx(),
        )
        .unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::Server);
    }

    #[test]
    fn download_rejects_path_traversal_and_joins_dl_base() {
        let err = download_bytes(HttpFetchKind::Injected(&fetch_with(200, "PK")), "/../evil")
            .unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::InvalidResponse);
        let captured = std::sync::Arc::new(std::sync::Mutex::new(None));
        {
            let captured = std::sync::Arc::clone(&captured);
            let fetch = move |req: &HttpRequest| {
                *captured.lock().unwrap() = Some(req.url.clone());
                Ok(HttpResponse {
                    status: 200,
                    body: b"PK\x03\x04zip".to_vec(),
                })
            };
            let bytes = download_bytes(HttpFetchKind::Injected(&fetch), "/s/abc/file.zip").unwrap();
            assert_eq!(&bytes[..4], b"PK\x03\x04");
        }
        let url = captured.lock().unwrap().clone().unwrap();
        assert_eq!(url, "https://dl.subdl.com/s/abc/file.zip");
    }
}
