//! کلاینت Podnapisi — منبع کلید-آزاد با API عمومی مستند.
//!
//! مستندات پارامترهای جست‌وجو در فروم رسمی podnapisi منتشر شده و همین
//! مسیر توسط ابزارهای متن‌باز شناخته‌شده (subliminal/Bazarr) استفاده
//! می‌شود — بدون هیچ احراز هویت. جست‌وجو: GET `/subtitles/search/advanced`
//! با `keywords`/`language`/`seasons`/`episodes`/`movie_type`؛ دانلود:
//! GET `/{id}/download?container=zip` (ZIP تک‌فایلی). هیچ retry و هیچ
//! دور زدن محدودیتی — 429 صادقانه RateLimited گزارش می‌شود.

use serde_json::Value;

use super::{
    urlencode_component, HttpRequest, NormalizedSubtitleResult, ProviderError, ProviderErrorKind,
    SearchContext, USER_AGENT,
};

const SERVER_URL: &str = "https://www.podnapisi.net/subtitles";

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

/// جست‌وجوی زیرنویس فارسی — برای قسمت سریال با فیلتر فصل/قسمت رسمی.
pub fn search(
    fetch: super::HttpFetchKind<'_>,
    ctx: &SearchContext,
) -> Result<Vec<NormalizedSubtitleResult>, ProviderError> {
    let mut url = format!("{SERVER_URL}/search/advanced?language=fa");
    let keywords = urlencode_component(&ctx.title);
    url.push_str(&format!("&keywords={keywords}"));
    if ctx.is_episode {
        if let (Some(s), Some(e)) = (ctx.season, ctx.episode) {
            url.push_str(&format!(
                "&seasons={s}&episodes={e}&movie_type=tv-series%2Cmini-series"
            ));
        }
    } else {
        url.push_str("&movie_type=movie");
    }
    let response = fetch.call(&request(url))?;
    if response.status >= 400 {
        return Err(map_status(response.status, response.body));
    }
    let json = parse_json(&response.body)?;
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

/// نرمال‌سازی یک entry پاسخ — فیلد گم‌شده → None (بدون حدس)؛
/// نتایج بدون id (دانلود ناممکن) رد می‌شوند. برچسب «تک‌زبانه بودن» یا
/// hearing-impaired به notes می‌رود؛ زیرنویس چندزبانه هم می‌تواند فارسی
/// داشته باشد — با flag صادقانه گزارش می‌شود.
fn parse_result(entry: &Value) -> Option<NormalizedSubtitleResult> {
    let id = entry.get("id").and_then(|v| v.as_str())?;
    let language = entry
        .get("language")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let movie = entry.get("movie");
    let title = movie
        .and_then(|m| m.get("title"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let episode_info = movie.and_then(|m| m.get("episode_info"));
    let get_num =
        |parent: &Value, key: &str| parent.get(key).and_then(|v| v.as_u64()).map(|v| v as u32);
    let season = episode_info.and_then(|e| get_num(e, "season"));
    let episode = episode_info.and_then(|e| get_num(e, "episode"));
    // رلیزها: releases + custom_releases — اولیِ معتبر به‌عنوان release اصلی
    let releases: Vec<String> = entry
        .get("releases")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|r| r.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    let custom: Vec<String> = entry
        .get("custom_releases")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|r| r.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    let all: Vec<&str> = releases
        .iter()
        .chain(custom.iter())
        .map(|s| s.as_str())
        .collect();
    let release = all.first().map(|s| s.to_string());
    let flags: Vec<String> = entry
        .get("flags")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|f| f.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    let notes = if flags.iter().any(|f| f == "hearing_impaired") {
        Some("hearing impaired".to_string())
    } else {
        None
    };
    Some(NormalizedSubtitleResult {
        provider: "podnapisi".into(),
        result_id: id.to_string(),
        language,
        title,
        season,
        episode,
        release,
        quality: None,
        format: None,
        votes: None,
        rating: None,
        notes,
    })
}

/// دانلود ZIP تک‌فایلی — بایت‌ها؛ استخراج عضو در engine انجام می‌شود.
pub fn download_bytes(
    fetch: super::HttpFetchKind<'_>,
    subtitle_id: &str,
) -> Result<Vec<u8>, ProviderError> {
    // id فقط کاراکترهای امن — بازسازی URL بدون تزریق
    if subtitle_id.is_empty()
        || !subtitle_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err(ProviderError::new(
            ProviderErrorKind::InvalidResponse,
            String::from("شناسهٔ دانلود Podnapisi نامعتبر بود."),
        ));
    }
    let url = format!("{SERVER_URL}/{subtitle_id}/download?container=zip");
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
    ProviderError::new(kind, format!("پاسخ HTTP {status} از Podnapisi: {detail}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::{HttpFetchKind, HttpResponse};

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

    const SEARCH_JSON: &str = r#"{"page": 1, "all_pages": 1, "data": [
        {"id": "p123", "language": "fa", "url": "https://www.podnapisi.net/subtitles/p123/",
         "releases": ["Show.S01E05.1080p.WEB-DL", "Show.S01E05.1080p.NETFLIX"],
         "custom_releases": ["custom-1"],
         "flags": [],
         "movie": {"title": "Show", "year": 2023, "type": "tv-series",
                   "episode_info": {"season": 1, "episode": 5}}},
        {"id": "p-no-release", "language": "fa", "url": "https://www.podnapisi.net/subtitles/p9/",
         "releases": [], "custom_releases": [], "flags": ["hearing_impaired"],
         "movie": {"title": "Show", "year": 2023, "type": "tv-series",
                   "episode_info": {"season": 1, "episode": 5}}}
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
    fn search_parses_fixture_with_release_and_episode() {
        let results = search(
            HttpFetchKind::Injected(&fetch_with(200, SEARCH_JSON)),
            &ctx(),
        )
        .unwrap();
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].provider, "podnapisi");
        assert_eq!(results[0].result_id, "p123");
        assert_eq!(
            results[0].release.as_deref(),
            Some("Show.S01E05.1080p.WEB-DL")
        );
        assert_eq!(results[0].season, Some(1));
        assert_eq!(results[0].episode, Some(5));
        assert_eq!(results[0].title.as_deref(), Some("Show"));
        assert_eq!(results[0].notes, None);
        // دوم: بدون رلیز → None (بدون حدس)؛ flag صادقانه در notes
        assert_eq!(results[1].release, None);
        assert_eq!(results[1].notes.as_deref(), Some("hearing impaired"));
    }

    #[test]
    fn search_url_includes_episode_filters_and_movie_type() {
        let captured = std::sync::Arc::new(std::sync::Mutex::new(None));
        {
            let captured = std::sync::Arc::clone(&captured);
            let fetch = move |req: &HttpRequest| {
                *captured.lock().unwrap() = Some(req.url.clone());
                Ok(HttpResponse {
                    status: 200,
                    body: br#"{"data":[]}"#.to_vec(),
                })
            };
            let _ = search(HttpFetchKind::Injected(&fetch), &ctx()).unwrap();
        }
        let url = captured.lock().unwrap().clone().unwrap();
        assert!(url.contains("language=fa"));
        assert!(url.contains("keywords=Show"));
        assert!(url.contains("seasons=1&episodes=5"));
        assert!(url.contains("movie_type=tv-series%2Cmini-series"));

        // فیلم — بدون فیلتر فصل/قسمت
        let movie_ctx = SearchContext {
            title: "Movie".into(),
            release_text: "Movie.2023.1080p.mkv".into(),
            season: None,
            episode: None,
            is_episode: false,
        };
        let captured2 = std::sync::Arc::new(std::sync::Mutex::new(None));
        {
            let captured2 = std::sync::Arc::clone(&captured2);
            let fetch = move |req: &HttpRequest| {
                *captured2.lock().unwrap() = Some(req.url.clone());
                Ok(HttpResponse {
                    status: 200,
                    body: br#"{"data":[]}"#.to_vec(),
                })
            };
            let _ = search(HttpFetchKind::Injected(&fetch), &movie_ctx).unwrap();
        }
        let url2 = captured2.lock().unwrap().clone().unwrap();
        assert!(url2.contains("movie_type=movie"));
        assert!(!url2.contains("seasons="));
    }

    #[test]
    fn no_api_key_needed_provider_is_keyless() {
        // سند رفتار: podnapisi بدون هیچ کلیدی کار می‌کند — امضای search کلید ندارد
        let results = search(
            HttpFetchKind::Injected(&fetch_with(200, SEARCH_JSON)),
            &ctx(),
        )
        .unwrap();
        assert!(!results.is_empty());
    }

    #[test]
    fn error_statuses_map_to_typed_errors() {
        let err = search(
            HttpFetchKind::Injected(&fetch_with(429, "slow down")),
            &ctx(),
        )
        .unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::RateLimited);
        let err = search(HttpFetchKind::Injected(&fetch_with(503, "down")), &ctx()).unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::Server);
        let err = search(
            HttpFetchKind::Injected(&fetch_with(200, "not-json")),
            &ctx(),
        )
        .unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::InvalidResponse);
    }

    #[test]
    fn download_rejects_injection_and_downloads_valid_id() {
        // id با کاراکتر غیرمجاز — بدون هیچ درخواستی رد می‌شود
        let err = download_bytes(
            HttpFetchKind::Injected(&fetch_with(200, "PK")),
            "../../evil",
        )
        .unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::InvalidResponse);
        // id معتبر — URL درست ساخته می‌شود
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
            let bytes = download_bytes(HttpFetchKind::Injected(&fetch), "p123").unwrap();
            assert_eq!(&bytes[..4], b"PK\x03\x04");
        }
        let url = captured.lock().unwrap().clone().unwrap();
        assert_eq!(
            url,
            "https://www.podnapisi.net/subtitles/p123/download?container=zip"
        );
    }
}
