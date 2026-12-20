//! تشخیص زودهنگام عنوان و پوستر رسانه — مستقل از پردازش سنگین pipeline.
//!
//! - عنوان و نوع (فیلم/سریال/فصل/قسمت) از نام فایل/پوشه و همان قواعد Scanner
//!   گرفته می‌شود؛ بدون شبکه و API key و قابل استفاده پیش از شروع پردازش.
//! - پوستر ابتدا از فایل محلی کنار ویدیو (`poster.jpg`، `folder.jpg`، ...)
//!   خوانده می‌شود؛ در نبود آن، منابع رایگان و بدون کلید (AniList و Wikipedia)
//!   با timeout کوتاه امتحان می‌شوند. هر خطا/آفلاین‌بودن/نبود نتیجه = fallback
//!   صادقانهٔ بدون پوستر؛ هیچ‌گاه مانع پردازش نمی‌شود.
//! - تصویر پوستر پس از اعتبارسنجی magic bytes و سقف حجم به data URL تبدیل
//!   می‌شود تا CSP فعلی WebView بدون تغییر باقی بماند.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::providers::{
    urlencode_component, HttpRequest, HttpResponse, ProviderError, ProviderErrorKind, USER_AGENT,
};
use crate::scanner::naming::{
    clean_show_name, is_video_file, parse_episode, parse_season_dir, series_title_from_stem,
};

const MAX_JSON_BYTES: usize = 2 * 1024 * 1024;
const MAX_POSTER_BYTES: usize = 2 * 1024 * 1024;
const METADATA_HTTP_TIMEOUT_SECS: u64 = 7;
const MAX_CACHE_ENTRIES: usize = 128;

/// نوع رسانهٔ شناسایی‌شده برای نمایش کارت عنوان/پوستر.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MediaKind {
    Movie,
    Series,
    Unknown,
}

/// هویت اولیهٔ رسانه — فقط از نام مسیرها؛ سریع و بدون شبکه.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaIdentity {
    pub title: String,
    pub kind: MediaKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub season: Option<u32>,
    pub episode_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub episode_min: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub episode_max: Option<u32>,
    /// پوستر محلی کنار ویدیو (در صورت وجود) به‌صورت data URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poster_data_url: Option<String>,
    /// `filename` | `folder` | `fallback`
    pub title_source: String,
}

/// نتیجهٔ تلاش برای یافتن پوستر (شبکه/محلی/fallback).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaPoster {
    pub available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poster_data_url: Option<String>,
    /// `anilist` | `wikipedia` | `local` | `none`
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// تابع شبکهٔ تزریق‌شدنی — تست‌ها هرگز شبکهٔ واقعی نمی‌زنند.
pub type MetadataFetch<'a> =
    &'a (dyn Fn(&HttpRequest) -> Result<HttpResponse, ProviderError> + Send + Sync);

#[derive(Debug, Clone)]
struct DetectedPath {
    title: String,
    kind: MediaKind,
    year: Option<u32>,
    season: Option<u32>,
    episode: Option<u32>,
    title_source: &'static str,
}

/// تشخیص سریع هویت رسانه از مسیر ویدیوها/پوشه‌ها — بدون IO شبکه و بدون ابزار.
pub fn detect_identity(paths: &[String]) -> MediaIdentity {
    let mut unique: Vec<String> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for raw in paths {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = if cfg!(windows) {
            trimmed.replace('/', "\\").to_lowercase()
        } else {
            trimmed.to_string()
        };
        if seen.insert(key) {
            unique.push(trimmed.to_string());
        }
    }
    if unique.is_empty() {
        return MediaIdentity {
            title: String::new(),
            kind: MediaKind::Unknown,
            year: None,
            season: None,
            episode_count: 0,
            episode_min: None,
            episode_max: None,
            poster_data_url: None,
            title_source: "fallback".into(),
        };
    }

    let detected: Vec<Option<DetectedPath>> = unique
        .iter()
        .map(|path| detect_path_identity(Path::new(path)))
        .collect();
    let mut counts: std::collections::HashMap<(String, MediaKind), (usize, usize)> =
        std::collections::HashMap::new();
    for (index, item) in detected.iter().enumerate() {
        let Some(item) = item else { continue };
        let key = (
            item.title.to_lowercase(),
            if item.kind == MediaKind::Unknown {
                MediaKind::Unknown
            } else {
                item.kind
            },
        );
        let entry = counts.entry(key).or_insert((0, index));
        entry.0 += 1;
    }
    let primary_key = counts
        .into_iter()
        .max_by(|a, b| a.1 .0.cmp(&b.1 .0).then_with(|| b.1 .1.cmp(&a.1 .1)))
        .map(|(key, _)| key);

    let mut chosen: Vec<&DetectedPath> = Vec::new();
    let mut fallback_item: Option<&DetectedPath> = None;
    for item in detected.iter().flatten() {
        if fallback_item.is_none() {
            fallback_item = Some(item);
        }
        if let Some((key_title, key_kind)) = &primary_key {
            if item.title.to_lowercase() == *key_title
                && (item.kind == *key_kind
                    || item.kind == MediaKind::Unknown
                    || *key_kind == MediaKind::Unknown)
            {
                chosen.push(item);
            }
        }
    }
    if chosen.is_empty() {
        if let Some(item) = fallback_item {
            chosen.push(item);
        }
    }
    let Some(primary) = chosen.first().copied() else {
        // مسیرهای بدون نام قابل‌خواندن — عنوان پایدار از نام فایل/پوشه.
        let first = Path::new(&unique[0]);
        let title = first
            .file_stem()
            .or_else(|| first.file_name())
            .map(|name| name.to_string_lossy().trim().to_string())
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| "ویدیو".into());
        return MediaIdentity {
            title,
            kind: MediaKind::Unknown,
            year: None,
            season: None,
            episode_count: unique.len(),
            episode_min: None,
            episode_max: None,
            poster_data_url: find_local_poster(&unique),
            title_source: "fallback".into(),
        };
    };

    let kind = if chosen.iter().any(|item| item.kind == MediaKind::Series) {
        MediaKind::Series
    } else if chosen.iter().any(|item| item.kind == MediaKind::Movie) {
        MediaKind::Movie
    } else {
        MediaKind::Unknown
    };
    let year = chosen.iter().find_map(|item| item.year);
    let seasons: std::collections::BTreeSet<u32> =
        chosen.iter().filter_map(|item| item.season).collect();
    let season = if seasons.len() == 1 {
        seasons.into_iter().next()
    } else {
        None
    };
    let episodes: Vec<u32> = chosen.iter().filter_map(|item| item.episode).collect();
    let episode_min = episodes.iter().copied().min();
    let episode_max = episodes.iter().copied().max();
    MediaIdentity {
        title: primary.title.clone(),
        kind,
        year,
        season,
        episode_count: unique.len(),
        episode_min,
        episode_max,
        poster_data_url: find_local_poster(&unique),
        title_source: primary.title_source.to_string(),
    }
}

fn detect_path_identity(path: &Path) -> Option<DetectedPath> {
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().trim().to_string())
        .filter(|name| !name.is_empty())?;

    if path.is_dir() || (path.extension().is_none() && !is_video_file(&file_name)) {
        let folder_title = clean_media_title(&file_name);
        if folder_title.is_empty() {
            return None;
        }
        // اگر پوشه مستقیماً چند ویدیوی سریالی دارد، همان‌ها را برای شمارش
        // قسمت/فصل بخوان (سطحی و سریع؛ بدون اسکن بازگشتی).
        let mut episodes: Vec<u32> = Vec::new();
        let mut seasons: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
        let mut video_count = 0usize;
        if let Ok(read) = std::fs::read_dir(path) {
            for entry in read.flatten() {
                let child = entry.path();
                let Some(child_name) = child.file_name().map(|n| n.to_string_lossy().to_string())
                else {
                    continue;
                };
                if !child.is_file() || !is_video_file(&child_name) {
                    continue;
                }
                video_count += 1;
                let stem = Path::new(&child_name)
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if let Some(m) = parse_episode(&stem) {
                    episodes.push(m.episode);
                    seasons.insert(m.season);
                }
            }
        }
        let kind = if video_count > 1 || !episodes.is_empty() {
            MediaKind::Series
        } else {
            MediaKind::Movie
        };
        let season = if seasons.len() == 1 {
            seasons.into_iter().next()
        } else {
            parse_season_dir(&file_name)
        };
        return Some(DetectedPath {
            title: folder_title,
            kind,
            year: None,
            season,
            episode: episodes.first().copied(),
            title_source: "folder",
        });
    }

    let stem = Path::new(&file_name)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| file_name.clone());
    let parent = path.parent();
    let parent_folder_title = || -> Option<(String, Option<u32>)> {
        let parent = parent?;
        let name = parent.file_name()?.to_string_lossy().to_string();
        let season_dir = parse_season_dir(&name);
        let mut title_source = parent.to_path_buf();
        let season = season_dir;
        if season_dir.is_some() {
            if let Some(grand) = parent.parent() {
                title_source = grand.to_path_buf();
            }
        }
        let title_name = title_source.file_name()?.to_string_lossy().to_string();
        let cleaned = clean_media_title(&title_name);
        (!cleaned.is_empty()).then_some((cleaned, season))
    };

    if let Some(m) = parse_episode(&stem) {
        let folder_season = parent.and_then(|p| {
            p.file_name()
                .and_then(|name| parse_season_dir(&name.to_string_lossy()))
        });
        let season = if !m.explicit_season {
            folder_season.or(Some(m.season))
        } else {
            Some(m.season)
        };
        let filename_title = series_title_from_stem(&stem, m.token_start);
        let (title, title_source) = match filename_title {
            Some(title) => (title, "filename"),
            None => match parent_folder_title() {
                Some((title, _)) => (title, "folder"),
                None => (clean_media_title(&stem), "filename"),
            },
        };
        if title.is_empty() {
            return None;
        }
        return Some(DetectedPath {
            title,
            kind: MediaKind::Series,
            year: None,
            season,
            episode: Some(m.episode),
            title_source,
        });
    }

    // فیلم — عنوان و سال از نام فایل؛ در نبود عنوان معتبر از پوشه.
    let (title, year) = movie_title_and_year(&stem);
    let (title, title_source) = if !title.is_empty() {
        (title, "filename")
    } else {
        match parent_folder_title() {
            Some((folder_title, _)) => (folder_title, "folder"),
            None => (clean_media_title(&stem), "filename"),
        }
    };
    if title.is_empty() {
        return None;
    }
    Some(DetectedPath {
        title,
        kind: MediaKind::Movie,
        year,
        season: None,
        episode: None,
        title_source,
    })
}

fn clean_media_title(raw: &str) -> String {
    clean_show_name(raw)
        .trim_matches(|ch: char| matches!(ch, '.' | '_' | '-' | ' '))
        .to_string()
}

fn movie_title_and_year(stem: &str) -> (String, Option<u32>) {
    let normalized = stem
        .replace("H.264", "H264")
        .replace("X.264", "X264")
        .replace("H.265", "H265")
        .replace("X.265", "X265");
    let mut tokens: Vec<&str> = normalized
        .split(['.', '_', '-', ' ', '[', ']', '(', ')', ','])
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .collect();
    // حذف تگ‌های ابتدایی گروه رلیز با پیشوند @ (بدون دست‌زدن به عنوان‌هایی
    // مثل «2001 A Space Odyssey» که با عدد شروع می‌شوند).
    while tokens.first().is_some_and(|token| token.starts_with('@')) {
        tokens.remove(0);
    }
    let mut stop_index = tokens.len();
    for (index, token) in tokens.iter().enumerate() {
        let lower = token.to_ascii_lowercase();
        if is_movie_stop_token(&lower) {
            stop_index = index;
            break;
        }
        if lower.len() <= 2 && lower.chars().all(|ch| ch.is_ascii_digit()) {
            // شمارهٔ کانال/نسخهٔ کوتاه مثل 5.1 → 5،1
            if index > 0 {
                stop_index = index;
                break;
            }
        }
    }
    let prefix = &tokens[..stop_index];
    let mut year: Option<u32> = None;
    let mut year_index: Option<usize> = None;
    for (index, token) in prefix.iter().enumerate() {
        if token.len() == 4 && token.chars().all(|ch| ch.is_ascii_digit()) {
            if let Ok(value) = token.parse::<u32>() {
                if (1900..=2100).contains(&value) && index > 0 {
                    year = Some(value);
                    year_index = Some(index);
                }
            }
        }
    }
    let title_tokens = match year_index {
        Some(index) => &prefix[..index],
        None => prefix,
    };
    let title = title_tokens
        .iter()
        .filter(|token| !token.starts_with('@'))
        .copied()
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string();
    (title, year)
}

fn is_movie_stop_token(lower: &str) -> bool {
    matches!(
        lower,
        "480p"
            | "576p"
            | "720p"
            | "1080p"
            | "1080i"
            | "2160p"
            | "4k"
            | "uhd"
            | "web"
            | "webdl"
            | "webrip"
            | "bluray"
            | "brrip"
            | "bdrip"
            | "dvdrip"
            | "hdtv"
            | "hdrip"
            | "remux"
            | "x264"
            | "x265"
            | "h264"
            | "h265"
            | "hevc"
            | "avc"
            | "av1"
            | "aac"
            | "ac3"
            | "eac3"
            | "dts"
            | "ddp"
            | "truehd"
            | "atmos"
            | "hardsub"
            | "hardsubbed"
            | "softsub"
            | "softsubbed"
            | "sub"
            | "subs"
            | "subtitle"
            | "subtitles"
            | "farsi"
            | "persian"
            | "fa"
            | "dual"
            | "dubbed"
            | "proper"
            | "repack"
            | "extended"
            | "unrated"
            | "remastered"
            | "imax"
            | "zarfim"
            | "film2media"
    )
}

fn find_local_poster(paths: &[String]) -> Option<String> {
    const NAMES: &[&str] = &[
        "poster.jpg",
        "poster.jpeg",
        "poster.png",
        "poster.webp",
        "folder.jpg",
        "folder.jpeg",
        "folder.png",
        "cover.jpg",
        "cover.jpeg",
        "cover.png",
    ];
    let mut dirs: Vec<PathBuf> = Vec::new();
    for raw in paths {
        let path = Path::new(raw.trim());
        let mut dir = if path.is_dir() {
            Some(path.to_path_buf())
        } else {
            path.parent().map(Path::to_path_buf)
        };
        for _ in 0..2 {
            let Some(current) = dir.clone() else { break };
            if dirs.iter().any(|existing| existing == &current) {
                break;
            }
            dirs.push(current.clone());
            let is_season = current
                .file_name()
                .is_some_and(|name| parse_season_dir(&name.to_string_lossy()).is_some());
            if !is_season {
                break;
            }
            dir = current.parent().map(Path::to_path_buf);
        }
    }
    for dir in dirs {
        let Ok(read) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut files: Vec<PathBuf> = read
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .map(|name| name.to_string_lossy().to_ascii_lowercase())
                    .is_some_and(|name| NAMES.contains(&name.as_str()))
            })
            .collect();
        files.sort_by_key(|path| {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            NAMES
                .iter()
                .position(|known| *known == name)
                .unwrap_or(usize::MAX)
        });
        for file in files {
            if let Some(data_url) = read_local_image_data_url(&file) {
                return Some(data_url);
            }
        }
    }
    None
}

fn read_local_image_data_url(path: &Path) -> Option<String> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file()
        || crate::archive::listing::is_link_or_reparse(&meta)
        || meta.len() == 0
        || meta.len() as usize > MAX_POSTER_BYTES
    {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    image_data_url(&bytes)
}

fn image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some("image/png")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

fn image_data_url(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() || bytes.len() > MAX_POSTER_BYTES {
        return None;
    }
    let mime = image_mime(bytes)?;
    Some(format!("data:{mime};base64,{}", base64_encode(bytes)))
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0];
        let b1 = *chunk.get(1).unwrap_or(&0);
        let b2 = *chunk.get(2).unwrap_or(&0);
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(((b1 & 0x0F) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(b2 & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn metadata_offline_requested() -> bool {
    std::env::var("SUBSYNC_METADATA_OFFLINE")
        .ok()
        .is_some_and(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            )
        })
}

/// نسخهٔ production — در صورت درخواست محیطی آفلاین/تست، بدون تماس شبکه
/// نتیجهٔ fallback برمی‌گرداند؛ پوستر محلی در هر حالت مقدم است.
pub fn resolve_poster_production(paths: &[String]) -> MediaPoster {
    let identity = detect_identity(paths);
    if let Some(poster) = identity.poster_data_url.clone() {
        return MediaPoster {
            available: true,
            poster_data_url: Some(poster),
            source: "local".into(),
            matched_title: Some(identity.title),
            year: identity.year,
            message: None,
        };
    }
    if metadata_offline_requested() {
        return unavailable_poster(&identity);
    }
    if !identity.title.trim().is_empty() {
        let cache_key = poster_cache_key(&identity);
        if let Some(cached) = POSTER_CACHE
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&cache_key)
            .cloned()
        {
            return cached;
        }
    }
    let result = resolve_poster_with_identity(&identity, &production_fetch);
    if result.available && !identity.title.trim().is_empty() {
        let cache_key = poster_cache_key(&identity);
        let mut cache = POSTER_CACHE.lock().unwrap_or_else(PoisonError::into_inner);
        if cache.len() >= MAX_CACHE_ENTRIES {
            cache.clear();
        }
        cache.insert(cache_key, result.clone());
    }
    result
}

/// نسخهٔ با شبکهٔ تزریق‌شده برای تست‌ها (هرگز شبکهٔ واقعی نمی‌زند).
pub fn resolve_poster_with_fetch(paths: &[String], fetch: MetadataFetch<'_>) -> MediaPoster {
    let identity = detect_identity(paths);
    if let Some(poster) = identity.poster_data_url.clone() {
        return MediaPoster {
            available: true,
            poster_data_url: Some(poster),
            source: "local".into(),
            matched_title: Some(identity.title),
            year: identity.year,
            message: None,
        };
    }
    resolve_poster_with_identity(&identity, fetch)
}

fn unavailable_poster(identity: &MediaIdentity) -> MediaPoster {
    MediaPoster {
        available: false,
        poster_data_url: None,
        source: "none".into(),
        matched_title: None,
        year: identity.year,
        message: Some("پوستر از منبع آنلاین در دسترس نبود؛ عنوان از نام فایل نمایش داده شد.".into()),
    }
}

static POSTER_CACHE: LazyLock<Mutex<std::collections::HashMap<String, MediaPoster>>> =
    LazyLock::new(|| Mutex::new(std::collections::HashMap::new()));

fn poster_cache_key(identity: &MediaIdentity) -> String {
    format!(
        "{}|{:?}|{}",
        identity.title.to_lowercase(),
        identity.kind,
        identity.year.map(|y| y.to_string()).unwrap_or_default()
    )
}

fn resolve_poster_with_identity(identity: &MediaIdentity, fetch: MetadataFetch<'_>) -> MediaPoster {
    if identity.title.trim().is_empty() {
        return MediaPoster {
            available: false,
            poster_data_url: None,
            source: "none".into(),
            matched_title: None,
            year: None,
            message: Some("عنوانی برای جست‌وجوی پوستر تشخیص داده نشد.".into()),
        };
    }
    let providers: Vec<fn(&DetectedMedia, MetadataFetch<'_>) -> Option<ProviderPoster>> =
        match identity.kind {
            MediaKind::Series => vec![try_anilist, try_wikipedia],
            MediaKind::Movie => vec![try_wikipedia, try_anilist],
            MediaKind::Unknown => vec![try_anilist, try_wikipedia],
        };
    let detected = DetectedMedia {
        title: identity.title.clone(),
        kind: identity.kind,
        year: identity.year,
    };
    for provider in providers {
        let Some(found) = provider(&detected, fetch) else {
            continue;
        };
        if !poster_url_allowed(&found.poster_url) {
            continue;
        }
        let Some(data_url) = fetch_image_data_url(fetch, &found.poster_url) else {
            continue;
        };
        return MediaPoster {
            available: true,
            poster_data_url: Some(data_url),
            source: found.provider.to_string(),
            matched_title: Some(found.matched_title),
            year: found.year,
            message: None,
        };
    }
    unavailable_poster(identity)
}

#[derive(Debug, Clone)]
struct DetectedMedia {
    title: String,
    kind: MediaKind,
    year: Option<u32>,
}

struct ProviderPoster {
    provider: &'static str,
    matched_title: String,
    year: Option<u32>,
    poster_url: String,
}

fn production_fetch(request: &HttpRequest) -> Result<HttpResponse, ProviderError> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(METADATA_HTTP_TIMEOUT_SECS))
        .build();
    let call = match request.method {
        "GET" => agent.get(&request.url),
        "POST" => agent.post(&request.url),
        _ => {
            return Err(ProviderError::new(
                ProviderErrorKind::InvalidResponse,
                "متد HTTP پشتیبانی نمی‌شود",
            ))
        }
    };
    let mut call = call.set("Accept-Encoding", "identity");
    for (name, value) in &request.headers {
        call = call.set(name, value);
    }
    let response = if let Some(body) = &request.body {
        call.set("Content-Type", "application/json")
            .send_bytes(body)
    } else {
        call.call()
    };
    match response {
        Ok(ok) => {
            let status = ok.status();
            let mut bytes = Vec::new();
            ok.into_reader()
                .take((MAX_POSTER_BYTES.max(MAX_JSON_BYTES) + 1) as u64)
                .read_to_end(&mut bytes)
                .map_err(|error| {
                    ProviderError::new(
                        ProviderErrorKind::Network,
                        format!("خواندن پاسخ متادیتا ناموفق بود: {error}"),
                    )
                })?;
            Ok(HttpResponse {
                status,
                body: bytes,
            })
        }
        Err(ureq::Error::Status(code, response)) => {
            let mut bytes = Vec::new();
            let _ = response
                .into_reader()
                .take(64 * 1024)
                .read_to_end(&mut bytes);
            Ok(HttpResponse {
                status: code,
                body: bytes,
            })
        }
        Err(ureq::Error::Transport(transport)) => Err(ProviderError::new(
            ProviderErrorKind::Network,
            format!("دسترسی شبکه برقرار نشد: {transport}"),
        )),
    }
}

fn fetch_json(fetch: MetadataFetch<'_>, request: &HttpRequest) -> Option<Value> {
    let response = fetch(request).ok()?;
    if response.status >= 400 || response.body.len() > MAX_JSON_BYTES {
        return None;
    }
    serde_json::from_slice::<Value>(&response.body).ok()
}

fn fetch_image_data_url(fetch: MetadataFetch<'_>, url: &str) -> Option<String> {
    if !poster_url_allowed(url) {
        return None;
    }
    let request = HttpRequest {
        method: "GET",
        url: url.to_string(),
        headers: vec![
            ("User-Agent", USER_AGENT.to_string()),
            ("Accept", "image/*".to_string()),
        ],
        body: None,
    };
    let response = fetch(&request).ok()?;
    if response.status != 200 || response.body.is_empty() || response.body.len() > MAX_POSTER_BYTES
    {
        return None;
    }
    image_data_url(&response.body)
}

fn poster_url_allowed(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    host == "s4.anilist.co"
        || host.ends_with(".anilist.co")
        || host == "upload.wikimedia.org"
        || host.ends_with(".wikimedia.org")
        || host == "static.tvmaze.com"
        || host == "media.tvmaze.com"
}

fn try_anilist(detected: &DetectedMedia, fetch: MetadataFetch<'_>) -> Option<ProviderPoster> {
    let query = "query ($search: String) { Media(search: $search, type: ANIME) { title { romaji english native } coverImage { large medium } startDate { year } format } }";
    let body = serde_json::json!({
        "query": query,
        "variables": { "search": detected.title },
    })
    .to_string();
    let request = HttpRequest {
        method: "POST",
        url: "https://graphql.anilist.co".into(),
        headers: vec![
            ("Content-Type", "application/json".to_string()),
            ("Accept", "application/json".to_string()),
            ("User-Agent", USER_AGENT.to_string()),
        ],
        body: Some(body.into_bytes()),
    };
    let json = fetch_json(fetch, &request)?;
    let media = json.get("data")?.get("Media")?;
    if media.is_null() {
        return None;
    }
    let format = media.get("format").and_then(Value::as_str);
    match detected.kind {
        MediaKind::Series if format == Some("MOVIE") => return None,
        MediaKind::Movie if format.is_some() && format != Some("MOVIE") => return None,
        _ => {}
    }
    let title = media.get("title")?;
    let candidates = ["romaji", "english", "native"]
        .iter()
        .filter_map(|key| title.get(*key).and_then(Value::as_str))
        .collect::<Vec<_>>();
    let matched_title = candidates
        .iter()
        .find(|candidate| title_matches(&detected.title, candidate))
        .map(|candidate| (*candidate).to_string())?;
    let year = media
        .get("startDate")
        .and_then(|date| date.get("year"))
        .and_then(Value::as_u64)
        .map(|year| year as u32);
    if !year_compatible(detected.year, year) {
        return None;
    }
    let cover = media.get("coverImage")?;
    let poster_url = cover
        .get("large")
        .and_then(Value::as_str)
        .or_else(|| cover.get("medium").and_then(Value::as_str))?
        .to_string();
    Some(ProviderPoster {
        provider: "anilist",
        matched_title,
        year,
        poster_url,
    })
}

fn try_wikipedia(detected: &DetectedMedia, fetch: MetadataFetch<'_>) -> Option<ProviderPoster> {
    let mut query = detected.title.clone();
    if let Some(year) = detected.year {
        query.push_str(&format!(" {year}"));
    }
    match detected.kind {
        MediaKind::Movie => query.push_str(" film"),
        MediaKind::Series => query.push_str(" TV series"),
        MediaKind::Unknown => query.push_str(" film"),
    }
    let url = format!(
        "https://en.wikipedia.org/w/api.php?action=query&generator=search&gsrsearch={}&gsrlimit=5&prop=pageimages%7Cdescription&piprop=thumbnail&pithumbsize=500&pilicense=any&format=json",
        urlencode_component(&query)
    );
    let request = HttpRequest {
        method: "GET",
        url,
        headers: vec![
            ("Accept", "application/json".to_string()),
            ("User-Agent", USER_AGENT.to_string()),
        ],
        body: None,
    };
    let json = fetch_json(fetch, &request)?;
    let pages = json.get("query")?.get("pages")?.as_object()?;
    let mut entries: Vec<&Value> = pages.values().collect();
    entries.sort_by_key(|page| {
        page.get("index")
            .and_then(Value::as_u64)
            .unwrap_or(u64::MAX)
    });
    for page in entries {
        let Some(page_title) = page.get("title").and_then(Value::as_str) else {
            continue;
        };
        let base_title = strip_disambiguation(page_title);
        if !title_matches(&detected.title, &base_title) {
            continue;
        }
        let description = page
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("");
        let lower_desc = description.to_lowercase();
        match detected.kind {
            MediaKind::Movie => {
                if !description.is_empty()
                    && !lower_desc.contains("film")
                    && !lower_desc.contains("movie")
                {
                    continue;
                }
            }
            MediaKind::Series => {
                if !description.is_empty()
                    && lower_desc.contains("film")
                    && !lower_desc.contains("series")
                {
                    continue;
                }
            }
            MediaKind::Unknown => {}
        }
        let page_year = page_year(page_title, description);
        if !year_compatible(detected.year, page_year) {
            continue;
        }
        let Some(poster_url) = page
            .get("thumbnail")
            .and_then(|thumb| thumb.get("source"))
            .and_then(Value::as_str)
            .map(str::to_string)
        else {
            continue;
        };
        return Some(ProviderPoster {
            provider: "wikipedia",
            matched_title: base_title,
            year: page_year,
            poster_url,
        });
    }
    None
}

fn strip_disambiguation(title: &str) -> String {
    match (title.rfind('('), title.ends_with(')')) {
        (Some(index), true) => title[..index].trim().to_string(),
        _ => title.trim().to_string(),
    }
}

fn page_year(title: &str, description: &str) -> Option<u32> {
    let extract = |text: &str| -> Option<u32> {
        text.split(|ch: char| !ch.is_ascii_digit())
            .filter(|token| token.len() == 4)
            .filter_map(|token| token.parse::<u32>().ok())
            .find(|year| (1900..=2100).contains(year))
    };
    if title.contains('(') {
        if let Some(year) = extract(title) {
            return Some(year);
        }
    }
    extract(description)
}

fn year_compatible(detected: Option<u32>, provider: Option<u32>) -> bool {
    match (detected, provider) {
        (Some(left), Some(right)) => left.abs_diff(right) <= 1,
        _ => true,
    }
}

fn title_matches(detected: &str, candidate: &str) -> bool {
    let left = normalize_title_for_compare(detected);
    let right = normalize_title_for_compare(candidate);
    if left.is_empty() || right.is_empty() {
        return false;
    }
    if left == right {
        return true;
    }
    let max_len = left.chars().count().max(right.chars().count());
    if max_len == 0 {
        return false;
    }
    let distance = levenshtein(&left, &right);
    let similarity = 1.0 - (distance as f64 / max_len as f64);
    similarity >= 0.78
}

fn normalize_title_for_compare(text: &str) -> String {
    text.chars()
        .filter(|ch| ch.is_alphanumeric())
        .flat_map(|ch| ch.to_lowercase())
        .collect()
}

fn levenshtein(left: &str, right: &str) -> usize {
    let left: Vec<char> = left.chars().collect();
    let right: Vec<char> = right.chars().collect();
    if left.is_empty() {
        return right.len();
    }
    let mut previous: Vec<usize> = (0..=right.len()).collect();
    let mut current = vec![0usize; right.len() + 1];
    for (i, lch) in left.iter().enumerate() {
        current[0] = i + 1;
        for (j, rch) in right.iter().enumerate() {
            let cost = if lch == rch { 0 } else { 1 };
            current[j + 1] = (previous[j + 1] + 1)
                .min(current[j] + 1)
                .min(previous[j] + cost);
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[right.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::HttpResponse;
    use std::sync::Arc;

    fn http(status: u16, body: impl Into<Vec<u8>>) -> HttpResponse {
        HttpResponse {
            status,
            body: body.into(),
        }
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "subsync-metadata-test-{tag}-{}-{}",
            std::process::id(),
            crate::subsource::staging::new_uid()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn detects_series_movie_and_leading_e_titles_early() {
        let paths = vec![
            r"D:\Shows\Summer Time Render\[AWHT] Summer Time Render - 02 [720p].mkv".to_string(),
            r"D:\Shows\Summer Time Render\[AWHT] Summer Time Render - 03 [720p].mkv".to_string(),
        ];
        let identity = detect_identity(&paths);
        assert_eq!(identity.title, "Summer Time Render");
        assert_eq!(identity.kind, MediaKind::Series);
        assert_eq!(identity.season, Some(1));
        assert_eq!(identity.episode_count, 2);
        assert_eq!(identity.episode_min, Some(2));
        assert_eq!(identity.episode_max, Some(3));
        assert_eq!(identity.title_source, "filename");

        let kanata = detect_identity(&[
            r"D:\Shows\Kanata no Astra\E01@nimeCityDram.Kanata no Astra.mkv".to_string(),
            r"D:\Shows\Kanata no Astra\E02@nimeCityDram.Kanata no Astra.mkv".to_string(),
            r"D:\Shows\Kanata no Astra\E12@nimeCityDram.Kanata no Astra.mkv".to_string(),
        ]);
        assert_eq!(kanata.title, "Kanata no Astra");
        assert_eq!(kanata.kind, MediaKind::Series);
        assert_eq!(kanata.season, Some(1));
        assert_eq!(kanata.episode_min, Some(1));
        assert_eq!(kanata.episode_max, Some(12));

        let movie =
            detect_identity(&[r"D:\Movies\Fight.Club.1999.1080p.HardSub.ZarFilm.mp4".to_string()]);
        assert_eq!(movie.title, "Fight Club");
        assert_eq!(movie.kind, MediaKind::Movie);
        assert_eq!(movie.year, Some(1999));

        let prestige =
            detect_identity(
                &[r"D:\Movies\The.Prestige.2006.1080p.ZarFilm.HardSub.mp4".to_string()],
            );
        assert_eq!(prestige.title, "The Prestige");
        assert_eq!(prestige.year, Some(2006));

        let odd = detect_identity(&[
            r"D:\Shows\Odd Taxi\01. Odd Taxi [@Anime_Hub_Network].mkv".to_string()
        ]);
        assert_eq!(odd.title, "Odd Taxi");
        assert_eq!(odd.kind, MediaKind::Series);
    }

    #[test]
    fn detects_local_poster_without_network() {
        let dir = temp_dir("local-poster");
        let video = dir.join("Show.S01E01.mkv");
        std::fs::write(&video, b"video").unwrap();
        // حداقل هدر PNG معتبر برای magic bytes
        std::fs::write(
            dir.join("poster.png"),
            [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3],
        )
        .unwrap();
        let identity = detect_identity(&[video.to_string_lossy().into_owned()]);
        assert_eq!(identity.title, "Show");
        let poster = identity.poster_data_url.expect("local poster");
        assert!(poster.starts_with("data:image/png;base64,"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolves_anilist_poster_and_rejects_mismatched_title() {
        let poster_bytes = vec![0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3];
        let calls = Arc::new(Mutex::new(Vec::<String>::new()));
        let calls_for_fetch = Arc::clone(&calls);
        let poster_clone = poster_bytes.clone();
        let fetch = move |request: &HttpRequest| -> Result<HttpResponse, ProviderError> {
            calls_for_fetch
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(request.url.clone());
            if request.url == "https://graphql.anilist.co" {
                return Ok(http(
                    200,
                    r#"{"data":{"Media":{"title":{"romaji":"Kanata no Astra","english":"ASTRA LOST IN SPACE","native":"x"},"coverImage":{"large":"https://s4.anilist.co/file/cover.jpg","medium":"https://s4.anilist.co/file/small.jpg"},"startDate":{"year":2019},"format":"TV"}}}"#,
                ));
            }
            if request.url == "https://s4.anilist.co/file/cover.jpg" {
                return Ok(http(200, poster_clone.clone()));
            }
            Ok(http(404, b"not found".to_vec()))
        };
        let paths = vec![r"D:\Shows\Kanata\E01@nimeCityDram.Kanata no Astra.mkv".to_string()];
        let result = resolve_poster_with_fetch(&paths, &fetch);
        assert!(result.available, "{result:?}");
        assert_eq!(result.source, "anilist");
        assert_eq!(result.matched_title.as_deref(), Some("Kanata no Astra"));
        assert_eq!(result.year, Some(2019));
        assert!(result
            .poster_data_url
            .as_deref()
            .is_some_and(|url| url.starts_with("data:image/jpeg;base64,")));
        let urls = calls.lock().unwrap().clone();
        assert!(urls.iter().any(|url| url == "https://graphql.anilist.co"));

        // عنوان نامرتبط نباید پوستر اشتباه بدهد.
        let bad_fetch = |_request: &HttpRequest| -> Result<HttpResponse, ProviderError> {
            Ok(http(
                200,
                r#"{"data":{"Media":{"title":{"romaji":"Totally Different"},"coverImage":{"large":"https://s4.anilist.co/file/x.jpg"},"startDate":{"year":2020},"format":"TV"}}}"#,
            ))
        };
        let mismatch = resolve_poster_with_fetch(
            &[r"D:\Shows\Kanata\E01@nimeCityDram.Kanata no Astra.mkv".to_string()],
            &bad_fetch,
        );
        assert!(!mismatch.available);
    }

    #[test]
    fn resolves_wikipedia_movie_poster_and_falls_back_on_offline() {
        let poster_bytes = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 9, 9];
        let fetch = move |request: &HttpRequest| -> Result<HttpResponse, ProviderError> {
            if request.url.contains("en.wikipedia.org/w/api.php") {
                return Ok(http(
                    200,
                    r#"{"query":{"pages":{"1":{"index":1,"title":"Fight Club","description":"1999 American film by David Fincher","thumbnail":{"source":"https://upload.wikimedia.org/wikipedia/en/f/fc/Fight_Club_poster.jpg"}}}}}"#,
                ));
            }
            if request.url.starts_with("https://upload.wikimedia.org/") {
                return Ok(http(200, poster_bytes.clone()));
            }
            Ok(http(404, b"not found".to_vec()))
        };
        let paths = vec![r"D:\Movies\Fight.Club.1999.1080p.HardSub.ZarFilm.mp4".to_string()];
        let result = resolve_poster_with_fetch(&paths, &fetch);
        assert!(result.available, "{result:?}");
        assert_eq!(result.source, "wikipedia");
        assert_eq!(result.year, Some(1999));
        assert!(result
            .poster_data_url
            .as_deref()
            .is_some_and(|url| url.starts_with("data:image/png;base64,")));

        // خطای شبکه/آفلاین → fallback محافظه‌کارانه بدون پوستر، بدون panic.
        let failing = |_request: &HttpRequest| -> Result<HttpResponse, ProviderError> {
            Err(ProviderError::new(ProviderErrorKind::Network, "offline"))
        };
        let offline_paths =
            vec![r"D:\Movies\The.Prestige.2006.1080p.ZarFilm.HardSub.mp4".to_string()];
        let fallback = resolve_poster_with_fetch(&offline_paths, &failing);
        assert!(!fallback.available);
        assert!(fallback.poster_data_url.is_none());
        assert_eq!(fallback.source, "none");
        assert!(fallback.message.is_some());
    }

    #[test]
    fn rejects_unsafe_poster_urls_and_invalid_image_bytes() {
        assert!(poster_url_allowed("https://s4.anilist.co/file.jpg"));
        assert!(poster_url_allowed("https://upload.wikimedia.org/a.jpg"));
        assert!(!poster_url_allowed("http://s4.anilist.co/file.jpg"));
        assert!(!poster_url_allowed("https://evil.example/file.jpg"));
        assert!(image_data_url(b"not an image").is_none());
        assert!(image_data_url(&[0xFF, 0xD8, 0xFF]).is_some());
    }
}
