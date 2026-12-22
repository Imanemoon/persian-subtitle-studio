//! جست‌وجوی سریالی/گروهی زیرنویس آنلاین — جست‌وجوی هر قسمت با هویت خودش.
//!
//! قراردادها:
//! - هر قسمت با `SearchContext` واقعی خودش (عنوان/فصل/قسمت) از Providerهای
//!   موجود (OpenSubtitles/SubDL) جست‌وجو می‌شود؛ هیچ‌گاه یک پرس‌وجوی مبهم
//!   به‌جای همهٔ قسمت‌ها جا زده نمی‌شود.
//! - درخواست‌ها با سقف هم‌زمانی محدود اجرا می‌شوند؛ نتیجهٔ هر Provider
//!   کش می‌شود تا درخواست تکراری ساخته نشود و پس از RateLimited/احراز ناموفق،
//!   آن Provider برای بقیهٔ این اجرا کنار گذاشته می‌شود.
//! - خطای یک قسمت/یک Provider بقیهٔ قسمت‌ها را متوقف نمی‌کند؛ لغو (cancel)
//!   کارهای بعدی را متوقف می‌کند.
//! - اتصال زیرنویس فقط با تأیید صریح کاربر و از یک کاندیدای همان قسمت انجام
//!   می‌شود؛ تطبیق فصل/قسمت/عنوان دوباره در بک‌اند بررسی می‌شود، محتوای
//!   دانلودی فقط اگر زیرنویس فارسی معتبر باشد جانمایی می‌شود و هیچ فایل
//!   موجودی بازنویسی نمی‌شود.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use serde::{Deserialize, Serialize};

use crate::logging;
use crate::models::VideoEntry;
use crate::providers::{
    self, HttpFetchKind, HttpRequest, HttpResponse, NormalizedSubtitleResult, ProviderError,
    ProviderErrorKind, ProviderReport, SearchContext,
};
use crate::scanner::naming::{clean_show_name, parse_episode_identity, parse_movie_identity};

pub const MAX_SEARCH_CONCURRENCY: usize = 2;
pub const MAX_CANDIDATES_PER_EPISODE: usize = 10;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum BatchKind {
    Series,
    MovieCollection,
    Unrelated,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BatchSearchTarget {
    pub video_path: String,
    pub video_file_name: String,
    pub title: String,
    pub is_episode: bool,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub query: String,
}

impl BatchSearchTarget {
    pub fn search_context(&self) -> SearchContext {
        SearchContext {
            title: self.title.clone(),
            release_text: self.video_file_name.clone(),
            season: self.season,
            episode: self.episode,
            is_episode: self.is_episode,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BatchSearchPlan {
    pub kind: BatchKind,
    pub title: String,
    pub total: usize,
    pub seasons: Vec<u32>,
    pub targets: Vec<BatchSearchTarget>,
    pub available_providers: Vec<String>,
    pub can_batch_search: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BatchSearchCandidate {
    pub provider: String,
    pub result_id: String,
    pub title: Option<String>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub release: Option<String>,
    pub format: Option<String>,
    pub language: Option<String>,
    pub votes: Option<u64>,
    pub rating: Option<f64>,
    pub notes: Option<String>,
    pub score: f64,
    pub confident: bool,
}

impl BatchSearchCandidate {
    fn from_scored(scored: &providers::ScoredResult) -> Self {
        let result = &scored.result;
        Self {
            provider: result.provider.clone(),
            result_id: result.result_id.clone(),
            title: result.title.clone(),
            season: result.season,
            episode: result.episode,
            release: result.release.clone(),
            format: result.format.clone(),
            language: result.language.clone(),
            votes: result.votes,
            rating: result.rating,
            notes: result.notes.clone(),
            score: scored.score,
            confident: scored.confident,
        }
    }

    fn to_normalized(&self) -> NormalizedSubtitleResult {
        NormalizedSubtitleResult {
            provider: self.provider.clone(),
            result_id: self.result_id.clone(),
            language: self.language.clone(),
            title: self.title.clone(),
            season: self.season,
            episode: self.episode,
            release: self.release.clone(),
            quality: None,
            format: self.format.clone(),
            votes: self.votes,
            rating: self.rating,
            notes: self.notes.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum BatchSearchItemStatus {
    Pending,
    Matched,
    Ambiguous,
    NeedsReview,
    NoResults,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BatchSearchItemResult {
    pub video_path: String,
    pub video_file_name: String,
    pub title: String,
    pub query: String,
    pub is_episode: bool,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub status: BatchSearchItemStatus,
    pub candidates: Vec<BatchSearchCandidate>,
    pub provider_reports: Vec<ProviderReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BatchSearchResult {
    pub search_id: String,
    pub kind: BatchKind,
    pub title: String,
    pub total: usize,
    pub completed: usize,
    pub running: bool,
    pub cancelled: bool,
    pub available_providers: Vec<String>,
    pub items: Vec<BatchSearchItemResult>,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BatchSearchItemEvent {
    pub search_id: String,
    pub item: BatchSearchItemResult,
    pub completed: usize,
    pub total: usize,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum BatchSearchApplyStatus {
    Attached,
    Conflict,
    Rejected,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BatchSearchApplyResult {
    pub video_path: String,
    pub video_file_name: String,
    pub provider: String,
    pub result_id: String,
    pub status: BatchSearchApplyStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ProviderKeys {
    pub opensubtitles: Option<String>,
    pub subdl: Option<String>,
}

impl ProviderKeys {
    pub fn available_providers(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self
            .opensubtitles
            .as_deref()
            .is_some_and(|key| !key.trim().is_empty())
        {
            out.push("opensubtitles".to_string());
        }
        if self
            .subdl
            .as_deref()
            .is_some_and(|key| !key.trim().is_empty())
        {
            out.push("subdl".to_string());
        }
        out
    }

    pub fn has_any(&self) -> bool {
        !self.available_providers().is_empty()
    }
}

fn normalize_path_key(path: &str) -> String {
    path.trim().replace('/', "\\").to_lowercase()
}

fn normalize_title_key(title: &str) -> String {
    title
        .split_whitespace()
        .map(|token| token.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ")
}

fn identity_parts(identity: &crate::scanner::naming::EpisodeIdentity) -> (u32, u32) {
    match identity {
        crate::scanner::naming::EpisodeIdentity::Single { season, episode } => (*season, *episode),
        crate::scanner::naming::EpisodeIdentity::Range {
            season,
            episode_start,
            ..
        } => (*season, *episode_start),
        crate::scanner::naming::EpisodeIdentity::Sequence { season, episodes } => {
            (*season, episodes.first().copied().unwrap_or(0))
        }
    }
}

/// ساخت هدف جست‌وجو از یک entry واقعی کتابخانه.
pub fn search_target_from_entry(entry: &VideoEntry) -> BatchSearchTarget {
    let stem = Path::new(&entry.file_name)
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| entry.file_name.clone());
    let parsed = parse_episode_identity(&stem);
    let (parsed_season, parsed_episode) = parsed
        .as_ref()
        .map(identity_parts)
        .map(|(season, episode)| (Some(season), Some(episode)))
        .unwrap_or((None, None));
    let season = entry.season.or(parsed_season);
    let episode = entry.episode.or(parsed_episode);
    let is_episode = (season.is_some() && episode.is_some()) || parsed.is_some();
    let ctx = SearchContext::from_video(
        &entry.file_name,
        entry.show_name.as_deref(),
        season,
        episode,
    );
    let title = if is_episode {
        entry
            .show_name
            .as_deref()
            .map(str::trim)
            .filter(|title| !title.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| ctx.title.clone())
    } else {
        // برای فیلم عنوان از خود فایل (همان قرارداد Provider) می‌آید، نه نام پوشه.
        parse_movie_identity(&stem)
            .map(|identity| identity.title)
            .filter(|title| !title.trim().is_empty())
            .unwrap_or_else(|| {
                let cleaned = clean_show_name(&stem);
                if cleaned.is_empty() {
                    ctx.title.clone()
                } else {
                    cleaned
                }
            })
    };
    BatchSearchTarget {
        video_path: entry.path.clone(),
        video_file_name: entry.file_name.clone(),
        title,
        is_episode,
        season,
        episode,
        query: crate::internet_search::build_query(entry),
    }
}

/// تشخیص خالص نوع دسته: سریال یکدست، مجموعهٔ فیلم هم‌پوشه، یا ویدیوهای نامرتبط.
pub fn classify_targets(
    targets: &[BatchSearchTarget],
    available_providers: Vec<String>,
) -> BatchSearchPlan {
    let all_episodes = targets.len() >= 2
        && targets
            .iter()
            .all(|target| target.is_episode && target.season.is_some() && target.episode.is_some());
    let series_key = targets
        .first()
        .map(|target| normalize_title_key(&target.title))
        .unwrap_or_default();
    let same_series_title = !series_key.is_empty()
        && targets
            .iter()
            .all(|target| normalize_title_key(&target.title) == series_key);

    let parent_of = |target: &BatchSearchTarget| {
        Path::new(&target.video_path)
            .parent()
            .map(|parent| normalize_path_key(&parent.to_string_lossy()))
            .unwrap_or_default()
    };
    let all_movies = targets.len() >= 2 && targets.iter().all(|target| !target.is_episode);
    let same_parent = all_movies
        && targets
            .first()
            .map(parent_of)
            .map(|first| {
                !first.is_empty() && targets.iter().all(|target| parent_of(target) == first)
            })
            .unwrap_or(false);

    let (kind, title, seasons) = if all_episodes && same_series_title {
        let seasons: Vec<u32> = targets
            .iter()
            .filter_map(|target| target.season)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        (
            BatchKind::Series,
            targets
                .first()
                .map(|target| target.title.clone())
                .unwrap_or_default(),
            seasons,
        )
    } else if same_parent {
        let folder = targets
            .first()
            .and_then(|target| Path::new(&target.video_path).parent())
            .and_then(|parent| parent.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| String::from("مجموعهٔ فیلم‌ها"));
        (BatchKind::MovieCollection, folder, Vec::new())
    } else {
        let title = if targets.len() == 1 {
            targets
                .first()
                .map(|target| target.title.clone())
                .unwrap_or_default()
        } else {
            String::from("ویدیوهای انتخاب‌شده")
        };
        (BatchKind::Unrelated, title, Vec::new())
    };
    let can_batch_search = matches!(kind, BatchKind::Series | BatchKind::MovieCollection);
    BatchSearchPlan {
        kind,
        title,
        total: targets.len(),
        seasons,
        targets: targets.to_vec(),
        available_providers,
        can_batch_search,
    }
}

/// پیشنهاد جست‌وجوی یکجای گروهی — یک عبارت خوانا برای کل سریال/مجموعه.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupSearchPlan {
    pub kind: BatchKind,
    pub title: String,
    pub total: usize,
    pub seasons: Vec<u32>,
    /// عبارت آماده برای جست‌وجوی گوگل؛ اگر شناسایی مطمئن نبود None.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    pub confident: bool,
}

fn clean_group_title(raw: &str) -> String {
    let cleaned = clean_show_name(raw);
    let base = if cleaned.trim().is_empty() {
        raw.split_whitespace().collect::<Vec<_>>().join(" ")
    } else {
        cleaned
    };
    base.trim()
        .trim_matches(|c: char| c == '.' || c == '-' || c == '_' || c == '|')
        .trim()
        .to_string()
}

fn title_is_confident(title: &str) -> bool {
    let trimmed = title.trim();
    if trimmed.chars().count() < 2 {
        return false;
    }
    let lower = trimmed.to_lowercase();
    const GENERIC: &[&str] = &[
        "ویدیو",
        "ویدیوها",
        "ویدیوهای انتخاب‌شده",
        "فیلم",
        "فیلم‌ها",
        "سریال",
        "دانلود",
        "پوشه",
        "مجموعه",
        "مجموعه فیلم‌ها",
        "video",
        "videos",
        "movie",
        "movies",
        "download",
        "new folder",
        "folder",
        "unknown",
        "untitled",
    ];
    if GENERIC.contains(&lower.as_str()) {
        return false;
    }
    trimmed.chars().any(|c| c.is_alphabetic())
}

fn roman_season_number(token: &str) -> Option<u32> {
    match token.to_ascii_lowercase().as_str() {
        "i" => Some(1),
        "ii" => Some(2),
        "iii" => Some(3),
        "iv" => Some(4),
        "v" => Some(5),
        "vi" => Some(6),
        "vii" => Some(7),
        "viii" => Some(8),
        "ix" => Some(9),
        "x" => Some(10),
        _ => None,
    }
}

fn title_already_mentions_season(title: &str, season: u32) -> bool {
    let trimmed = title.trim();
    let lower = trimmed.to_lowercase();
    if lower.ends_with(&format!("season {season}"))
        || lower.ends_with(&format!("season {season:02}"))
        || lower.ends_with(&format!("s{season:02}"))
        || lower.ends_with(&format!("s{season}"))
    {
        return true;
    }
    trimmed
        .split_whitespace()
        .last()
        .and_then(roman_season_number)
        .is_some_and(|value| value == season)
}

/// ساخت عبارت جست‌وجوی گروهی از پلان شناسایی‌شده.
/// فقط برای سریال/مجموعهٔ مطمئن عبارت می‌سازد؛ در غیر این صورت None تا
/// کاربر خودش عبارت را وارد کند و عنوان جعلی ساخته نشود.
pub fn group_query_for_plan(plan: &BatchSearchPlan) -> Option<String> {
    if !plan.can_batch_search || plan.targets.len() < 2 {
        return None;
    }
    let title = clean_group_title(&plan.title);
    if !title_is_confident(&title) {
        return None;
    }
    match plan.kind {
        BatchKind::Series => {
            let mut parts = vec![title];
            if plan.seasons.len() == 1 {
                let season = plan.seasons[0];
                if !title_already_mentions_season(&parts[0], season) {
                    parts.push(format!("Season {season}"));
                }
                let mut episodes: Vec<u32> = plan
                    .targets
                    .iter()
                    .filter_map(|target| target.episode)
                    .collect();
                episodes.sort_unstable();
                episodes.dedup();
                if episodes.len() >= 2 {
                    let start = episodes[0];
                    let end = *episodes.last().unwrap_or(&start);
                    let contiguous = end.saturating_sub(start) as usize + 1 == episodes.len();
                    if contiguous {
                        parts.push(format!("Episodes {start:02}-{end:02}"));
                    }
                }
            } else if plan.seasons.len() > 1 {
                let start = *plan.seasons.first().unwrap_or(&1);
                let end = *plan.seasons.last().unwrap_or(&start);
                parts.push(format!("Seasons {start}-{end}"));
            }
            parts.push("Persian subtitles".into());
            Some(parts.join(" "))
        }
        BatchKind::MovieCollection => Some(format!("{title} Persian subtitles")),
        BatchKind::Unrelated => None,
    }
}

/// پلان جست‌وجوی گروهی — بدون نیاز به هیچ Provider/کلید API.
pub fn build_group_search_plan(entries: &[VideoEntry]) -> GroupSearchPlan {
    let plan = build_plan(entries, Vec::new());
    let query = group_query_for_plan(&plan);
    GroupSearchPlan {
        kind: plan.kind,
        title: plan.title,
        total: plan.total,
        seasons: plan.seasons,
        confident: query.is_some(),
        query,
    }
}

/// ساخت پلان از entryهای کتابخانه — مسیرها deduplicate می‌شوند.
pub fn build_plan(entries: &[VideoEntry], available_providers: Vec<String>) -> BatchSearchPlan {
    let mut seen = HashSet::new();
    let mut targets = Vec::new();
    for entry in entries {
        let key = normalize_path_key(&entry.path);
        if key.is_empty() || !seen.insert(key) {
            continue;
        }
        targets.push(search_target_from_entry(entry));
    }
    classify_targets(&targets, available_providers)
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct QueryKey {
    provider: String,
    title: String,
    is_episode: bool,
    season: Option<u32>,
    episode: Option<u32>,
}

fn query_key(provider: &str, ctx: &SearchContext) -> QueryKey {
    QueryKey {
        provider: provider.to_string(),
        title: normalize_title_key(&ctx.title),
        is_episode: ctx.is_episode,
        season: ctx.season,
        episode: ctx.episode,
    }
}

type ProviderSearchOutcome = Result<Vec<NormalizedSubtitleResult>, ProviderError>;

struct QueryCache {
    slots: Mutex<HashMap<QueryKey, Arc<OnceLock<ProviderSearchOutcome>>>>,
    disabled: Mutex<HashMap<String, ProviderError>>,
}

impl QueryCache {
    fn new() -> Self {
        Self {
            slots: Mutex::new(HashMap::new()),
            disabled: Mutex::new(HashMap::new()),
        }
    }

    fn slot_for(&self, key: QueryKey) -> Arc<OnceLock<ProviderSearchOutcome>> {
        let mut slots = self.slots.lock().unwrap_or_else(PoisonError::into_inner);
        slots
            .entry(key)
            .or_insert_with(|| Arc::new(OnceLock::new()))
            .clone()
    }

    fn disabled_reason(&self, provider: &str) -> Option<ProviderError> {
        self.disabled
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(provider)
            .cloned()
    }

    fn disable_provider(&self, provider: &str, error: &ProviderError) {
        if matches!(
            error.kind,
            ProviderErrorKind::RateLimited
                | ProviderErrorKind::AuthenticationRequired
                | ProviderErrorKind::NotConfigured
        ) {
            self.disabled
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .entry(provider.to_string())
                .or_insert_with(|| error.clone());
        }
    }

    fn search(
        &self,
        provider: &str,
        ctx: &SearchContext,
        keys: &ProviderKeys,
        fetch: HttpFetchKind<'_>,
    ) -> ProviderSearchOutcome {
        if let Some(disabled) = self.disabled_reason(provider) {
            return Err(ProviderError::new(
                disabled.kind,
                format!(
                    "این منبع برای ادامهٔ این جست‌وجو متوقف شد: {}",
                    disabled.message
                ),
            ));
        }
        let slot = self.slot_for(query_key(provider, ctx));
        slot.get_or_init(|| {
            if let Some(disabled) = self.disabled_reason(provider) {
                return Err(disabled);
            }
            let outcome = match provider {
                "opensubtitles" => providers::opensubtitles::search(
                    fetch,
                    keys.opensubtitles.as_deref().unwrap_or(""),
                    ctx,
                ),
                "subdl" => providers::subdl::search(fetch, keys.subdl.as_deref(), ctx),
                "podnapisi" => providers::podnapisi::search(fetch, ctx),
                other => Err(ProviderError::new(
                    ProviderErrorKind::InvalidResponse,
                    format!("منبع ناشناخته برای جست‌وجو: {other}"),
                )),
            };
            if let Err(error) = &outcome {
                self.disable_provider(provider, error);
            }
            outcome
        })
        .clone()
    }
}

fn pending_item(target: &BatchSearchTarget) -> BatchSearchItemResult {
    BatchSearchItemResult {
        video_path: target.video_path.clone(),
        video_file_name: target.video_file_name.clone(),
        title: target.title.clone(),
        query: target.query.clone(),
        is_episode: target.is_episode,
        season: target.season,
        episode: target.episode,
        status: BatchSearchItemStatus::Pending,
        candidates: Vec::new(),
        provider_reports: Vec::new(),
        message: None,
    }
}

fn is_persian_result(result: &NormalizedSubtitleResult) -> bool {
    result
        .language
        .as_deref()
        .map(|language| {
            let language = language.trim().to_lowercase();
            matches!(language.as_str(), "fa" | "fas" | "per" | "persian")
        })
        .unwrap_or(true)
}

fn cancelled_item(target: &BatchSearchTarget) -> BatchSearchItemResult {
    let mut item = pending_item(target);
    item.status = BatchSearchItemStatus::Cancelled;
    item.message = Some("جست‌وجو لغو شد.".into());
    item
}

fn search_single_target(
    target: &BatchSearchTarget,
    providers: &[String],
    keys: &ProviderKeys,
    fetch: HttpFetchKind<'_>,
    cache: &QueryCache,
    cancel: &AtomicBool,
) -> BatchSearchItemResult {
    if cancel.load(Ordering::SeqCst) {
        return cancelled_item(target);
    }
    let ctx = target.search_context();
    let mut item = pending_item(target);
    let mut all_results: Vec<NormalizedSubtitleResult> = Vec::new();
    let mut reports: Vec<ProviderReport> = Vec::new();
    let mut any_provider_succeeded = false;
    let mut last_error: Option<String> = None;

    for provider in providers {
        if cancel.load(Ordering::SeqCst) {
            return cancelled_item(target);
        }
        let started = std::time::Instant::now();
        match cache.search(provider, &ctx, keys, fetch) {
            Ok(results) => {
                let count = results.len();
                any_provider_succeeded = true;
                let persian: Vec<NormalizedSubtitleResult> =
                    results.into_iter().filter(is_persian_result).collect();
                if count > 0 {
                    let confident = persian
                        .iter()
                        .filter_map(|result| providers::score_result(result, &ctx))
                        .any(|scored| scored.confident);
                    if !confident {
                        // Provider سالم بود؛ فقط نتیجهٔ confident نبود.
                        let _ = started.elapsed();
                    }
                }
                all_results.extend(persian);
                reports.push(ProviderReport {
                    provider: provider.clone(),
                    results_count: count,
                    error: None,
                    error_kind: None,
                });
            }
            Err(error) => {
                let _ = started.elapsed();
                last_error = Some(error.message.clone());
                reports.push(ProviderReport {
                    provider: provider.clone(),
                    results_count: 0,
                    error: Some(error.message),
                    error_kind: Some(error.kind),
                });
            }
        }
    }

    if cancel.load(Ordering::SeqCst) {
        return cancelled_item(target);
    }
    item.provider_reports = reports;
    let ranked = providers::dedup_scored_results(providers::rank_results(&all_results, &ctx));
    let candidates: Vec<BatchSearchCandidate> = ranked
        .into_iter()
        .take(MAX_CANDIDATES_PER_EPISODE)
        .map(|scored| BatchSearchCandidate::from_scored(&scored))
        .collect();

    if candidates.is_empty() {
        if any_provider_succeeded {
            item.status = BatchSearchItemStatus::NoResults;
            item.message = Some(String::from(
                "در منابع فعال نتیجه‌ای برای این قسمت پیدا نشد.",
            ));
        } else {
            item.status = BatchSearchItemStatus::Failed;
            item.message = Some(format!(
                "جست‌وجو در منابع ناموفق بود: {}",
                last_error.unwrap_or_else(|| String::from("دلیل نامشخص"))
            ));
        }
        return item;
    }

    let confident_count = candidates
        .iter()
        .filter(|candidate| candidate.confident)
        .count();
    if candidates.len() > 1 {
        item.status = BatchSearchItemStatus::Ambiguous;
        item.message = Some(format!(
            "{} نتیجهٔ هم‌قسمت پیدا شد؛ یکی را انتخاب و تأیید کنید.",
            candidates.len()
        ));
    } else if confident_count == 1 {
        item.status = BatchSearchItemStatus::Matched;
        item.message = Some(String::from("یک نتیجهٔ مطمئن هم‌قسمت پیدا شد."));
    } else {
        item.status = BatchSearchItemStatus::NeedsReview;
        item.message = Some(String::from(
            "نتیجه پیدا شد اما اطمینان تطبیق کافی نبود؛ پیش از اعمال بررسی کنید.",
        ));
    }
    item.candidates = candidates;
    item
}

/// اجرای جست‌وجوی گروهی با fetch تزریقی/تولیدی — قابل تست بدون شبکه و Tauri.
#[allow(clippy::too_many_arguments)]
pub fn run_batch_search_with_fetch(
    search_id: &str,
    kind: BatchKind,
    title: &str,
    targets: &[BatchSearchTarget],
    providers_order: &[String],
    keys: &ProviderKeys,
    fetch: HttpFetchKind<'_>,
    cancel: &AtomicBool,
    on_item: &(dyn Fn(BatchSearchItemResult, usize) + Send + Sync),
) -> BatchSearchResult {
    let started = std::time::Instant::now();
    let total = targets.len();
    let results: Mutex<Vec<Option<BatchSearchItemResult>>> =
        Mutex::new((0..total).map(|_| None).collect());
    let completed = AtomicUsize::new(0);
    let next_index = AtomicUsize::new(0);
    let cache = QueryCache::new();
    let worker_count = MAX_SEARCH_CONCURRENCY.min(total.max(1));

    if total > 0 && !providers_order.is_empty() {
        std::thread::scope(|scope| {
            for _ in 0..worker_count {
                scope.spawn(|| loop {
                    if cancel.load(Ordering::SeqCst) {
                        break;
                    }
                    let index = next_index.fetch_add(1, Ordering::SeqCst);
                    if index >= total {
                        break;
                    }
                    let target = &targets[index];
                    let item = if cancel.load(Ordering::SeqCst) {
                        cancelled_item(target)
                    } else {
                        search_single_target(target, providers_order, keys, fetch, &cache, cancel)
                    };
                    let count = completed.fetch_add(1, Ordering::SeqCst) + 1;
                    {
                        let mut slots = results.lock().unwrap_or_else(PoisonError::into_inner);
                        slots[index] = Some(item.clone());
                    }
                    on_item(item, count);
                });
            }
        });
    }

    let mut finished: Vec<BatchSearchItemResult> = {
        let slots = results.into_inner().unwrap_or_else(PoisonError::into_inner);
        slots
            .into_iter()
            .enumerate()
            .map(|(index, slot)| {
                slot.unwrap_or_else(|| {
                    if cancel.load(Ordering::SeqCst) {
                        cancelled_item(&targets[index])
                    } else {
                        let mut pending = pending_item(&targets[index]);
                        pending.status = BatchSearchItemStatus::Failed;
                        pending.message = Some(String::from(
                            "جست‌وجو برای این قسمت کامل نشد؛ دلیل نامشخص است.",
                        ));
                        pending
                    }
                })
            })
            .collect()
    };
    let cancelled = cancel.load(Ordering::SeqCst);
    // هیچ آیتم pending نباید در خروجی نهایی بماند؛ ابتدا لغوشده‌ها را کامل کن
    // و سپس شمارش واقعی آیتم‌های پردازش‌شده/لغوشده را برگردان.
    for item in finished.iter_mut() {
        if item.status == BatchSearchItemStatus::Pending {
            item.status = BatchSearchItemStatus::Cancelled;
            item.message = Some(String::from("جست‌وجو لغو شد."));
        }
    }
    let completed_count = finished
        .iter()
        .filter(|item| item.status != BatchSearchItemStatus::Pending)
        .count();
    BatchSearchResult {
        search_id: search_id.to_string(),
        kind,
        title: title.to_string(),
        total,
        completed: completed_count,
        running: false,
        cancelled,
        available_providers: providers_order.to_vec(),
        items: finished,
        duration_ms: started.elapsed().as_millis() as u64,
    }
}

// ---------------------------------------------------------------------------
// اعمال امن کاندیدای انتخاب‌شده
// ---------------------------------------------------------------------------

fn provider_display_name(provider: &str) -> &str {
    match provider {
        "opensubtitles" => "OpenSubtitles",
        "subdl" => "SubDL",
        "podnapisi" => "Podnapisi",
        other => other,
    }
}

fn reject_apply(
    target: &BatchSearchTarget,
    candidate: &BatchSearchCandidate,
    status: BatchSearchApplyStatus,
    reason: impl Into<String>,
) -> BatchSearchApplyResult {
    BatchSearchApplyResult {
        video_path: target.video_path.clone(),
        video_file_name: target.video_file_name.clone(),
        provider: candidate.provider.clone(),
        result_id: candidate.result_id.clone(),
        status,
        output_path: None,
        source_label: None,
        reason: Some(reason.into()),
    }
}

fn existing_sidecar_conflict(video: &Path) -> Option<PathBuf> {
    let parent = video.parent()?;
    let stem = video.file_stem()?.to_string_lossy();
    for ext in ["srt", "ass", "ssa", "vtt"] {
        let candidate = parent.join(format!("{stem}.fa.{ext}"));
        if candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

fn download_candidate_bytes(
    candidate: &BatchSearchCandidate,
    keys: &ProviderKeys,
    fetch: HttpFetchKind<'_>,
) -> Result<Vec<u8>, String> {
    match candidate.provider.as_str() {
        "opensubtitles" => {
            let key = keys
                .opensubtitles
                .as_deref()
                .filter(|key| !key.trim().is_empty())
                .ok_or_else(|| String::from("کلید API OpenSubtitles تنظیم نشده است."))?;
            let file_id = candidate
                .result_id
                .parse::<u64>()
                .map_err(|_| String::from("شناسهٔ نتیجهٔ OpenSubtitles نامعتبر است."))?;
            let link = providers::opensubtitles::fetch_download_link(fetch, key, file_id)
                .map_err(|error| error.message)?;
            providers::opensubtitles::download_bytes(fetch, key, &link)
                .map_err(|error| error.message)
        }
        "subdl" => {
            if keys
                .subdl
                .as_deref()
                .is_none_or(|key| key.trim().is_empty())
            {
                return Err(String::from("کلید API SubDL تنظیم نشده است."));
            }
            providers::subdl::download_bytes(fetch, &candidate.result_id)
                .map_err(|error| error.message)
        }
        "podnapisi" => providers::podnapisi::download_bytes(fetch, &candidate.result_id)
            .map_err(|error| error.message),
        other => Err(format!("منبع «{other}» برای دانلود پشتیبانی نمی‌شود.")),
    }
}

fn pick_zip_member(bytes: &[u8]) -> Result<(Vec<u8>, String), String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|error| format!("ZIP دریافتی نامعتبر بود: {error}"))?;
    let max_members = crate::archive::types::MAX_ARCHIVE_MEMBERS.min(512);
    let mut best: Option<(Vec<u8>, String)> = None;
    let mut seen = 0usize;
    for index in 0..archive.len() {
        if seen >= max_members {
            break;
        }
        let mut file = archive
            .by_index(index)
            .map_err(|error| format!("خواندن عضو ZIP ناموفق بود: {error}"))?;
        if file.is_dir() {
            continue;
        }
        seen += 1;
        let name = file.name().to_string();
        if name.starts_with('/') || name.starts_with('\\') || name.contains("..") {
            continue;
        }
        let ext = name
            .rsplit('.')
            .next()
            .map(|ext| ext.to_ascii_lowercase())
            .unwrap_or_default();
        if !matches!(ext.as_str(), "srt" | "ass" | "ssa" | "vtt") {
            continue;
        }
        if file.size() > crate::archive::types::MAX_SUBTITLE_BYTES {
            continue;
        }
        let mut content = Vec::new();
        if file.read_to_end(&mut content).is_err() {
            continue;
        }
        let content = crate::subtitle::encoding::convert_windows1256_if_needed(&content)
            .map(|text| text.into_bytes())
            .unwrap_or(content);
        let validation = crate::subtitle::validation::validate_bytes_for_extension(&content, &ext);
        if !validation.valid || !validation.has_persian {
            continue;
        }
        if best
            .as_ref()
            .map(|(_, existing)| content.len() > existing.len())
            .unwrap_or(true)
        {
            best = Some((content, ext));
        }
    }
    best.ok_or_else(|| String::from("در ZIP دانلودشده زیرنویس فارسی معتبری پیدا نشد."))
}

fn sniff_subtitle_extension(bytes: &[u8], hinted: Option<&str>) -> String {
    if let Some(hint) = hinted {
        let hint = hint.trim().trim_start_matches('.').to_ascii_lowercase();
        if matches!(hint.as_str(), "srt" | "ass" | "ssa" | "vtt") {
            return hint;
        }
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(512)]);
    if head.contains("[Script Info]") || head.contains("[Events]") || head.contains("[V4+ Styles]")
    {
        return "ass".into();
    }
    if head.trim_start().starts_with("WEBVTT") {
        return "vtt".into();
    }
    "srt".into()
}

fn normalize_downloaded_subtitle(
    bytes: Vec<u8>,
    candidate_format: Option<&str>,
) -> Result<(Vec<u8>, String), String> {
    if bytes.is_empty() {
        return Err(String::from("فایل زیرنویس دانلودشده خالی بود."));
    }
    let (content, ext) = if bytes.starts_with(&[0x50, 0x4B]) {
        pick_zip_member(&bytes)?
    } else {
        let ext = sniff_subtitle_extension(&bytes, candidate_format);
        let normalized = crate::subtitle::encoding::convert_windows1256_if_needed(&bytes)
            .map(|text| text.into_bytes())
            .unwrap_or(bytes);
        (normalized, ext)
    };
    let validation = crate::subtitle::validation::validate_bytes_for_extension(&content, &ext);
    if !validation.valid || !validation.has_persian {
        return Err(format!(
            "محتوای دانلودشده زیرنویس فارسی معتبر نبود ({}) و دور ریخته شد.",
            validation
                .error
                .unwrap_or_else(|| String::from("بدون متن فارسی"))
        ));
    }
    Ok((content, ext))
}

enum PlaceOutcome {
    Placed,
    Conflict,
}

fn place_subtitle_no_overwrite(dest: &Path, bytes: &[u8]) -> Result<PlaceOutcome, String> {
    if dest.exists() {
        return Ok(PlaceOutcome::Conflict);
    }
    let parent = dest
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or_else(|| String::from("پوشهٔ مقصد زیرنویس مشخص نیست."))?;
    let stem = dest
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| String::from("subtitle"));
    let temp = parent.join(format!(
        ".{stem}.subsync-apply-{}",
        crate::subtitle::extraction::unique_probe_token()
    ));
    let write_temp = || -> Result<(), String> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
            .map_err(|error| format!("ساخت فایل موقت زیرنویس ناموفق بود: {error}"))?;
        file.write_all(bytes)
            .map_err(|error| format!("نوشتن فایل موقت زیرنویس ناموفق بود: {error}"))?;
        file.flush()
            .map_err(|error| format!("تخلیهٔ فایل موقت زیرنویس ناموفق بود: {error}"))?;
        Ok(())
    };
    write_temp()?;
    match fs::hard_link(&temp, dest) {
        Ok(()) => {
            let _ = fs::remove_file(&temp);
            Ok(PlaceOutcome::Placed)
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            let _ = fs::remove_file(&temp);
            Ok(PlaceOutcome::Conflict)
        }
        Err(_) => {
            let _ = fs::remove_file(&temp);
            match OpenOptions::new().write(true).create_new(true).open(dest) {
                Ok(mut file) => {
                    if let Err(error) = file.write_all(bytes).and_then(|_| file.flush()) {
                        let _ = fs::remove_file(dest);
                        return Err(format!("نوشتن نهایی زیرنویس ناموفق بود: {error}"));
                    }
                    Ok(PlaceOutcome::Placed)
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    Ok(PlaceOutcome::Conflict)
                }
                Err(error) => Err(format!("ساخت فایل زیرنویس ناموفق بود: {error}")),
            }
        }
    }
}

/// اعمال یک کاندیدای انتخاب‌شده روی همان ویدیو — بدون شبکهٔ واقعی در تست‌ها.
pub fn apply_candidate_with_fetch(
    entry: &VideoEntry,
    candidate: &BatchSearchCandidate,
    keys: &ProviderKeys,
    fetch: HttpFetchKind<'_>,
    cancel: &AtomicBool,
) -> BatchSearchApplyResult {
    let target = search_target_from_entry(entry);
    if cancel.load(Ordering::SeqCst) {
        return reject_apply(
            &target,
            candidate,
            BatchSearchApplyStatus::Failed,
            "عملیات لغو شد.",
        );
    }
    let video = PathBuf::from(&entry.path);
    let meta = match fs::symlink_metadata(&video) {
        Ok(meta) => meta,
        Err(error) => {
            return reject_apply(
                &target,
                candidate,
                BatchSearchApplyStatus::Failed,
                format!("فایل ویدیو در دسترس نیست: {error}"),
            )
        }
    };
    if !meta.is_file() || crate::archive::listing::is_link_or_reparse(&meta) {
        return reject_apply(
            &target,
            candidate,
            BatchSearchApplyStatus::Failed,
            "ویدیو باید فایل معمولی و بدون symlink/reparse باشد.",
        );
    }
    let ctx = target.search_context();
    let normalized = candidate.to_normalized();
    if providers::score_result(&normalized, &ctx).is_none() {
        return reject_apply(
            &target,
            candidate,
            BatchSearchApplyStatus::Rejected,
            "نتیجهٔ انتخاب‌شده با فصل/قسمت یا عنوان این ویدیو هم‌خوانی ندارد و متصل نشد.",
        );
    }
    if let Some(existing) = existing_sidecar_conflict(&video) {
        let mut result = reject_apply(
            &target,
            candidate,
            BatchSearchApplyStatus::Conflict,
            format!(
                "فایل زیرنویس «{}» از قبل کنار ویدیو وجود دارد؛ بازنویسی نشد.",
                existing
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| existing.to_string_lossy().into_owned())
            ),
        );
        result.output_path = Some(existing.to_string_lossy().into_owned());
        return result;
    }
    if cancel.load(Ordering::SeqCst) {
        return reject_apply(
            &target,
            candidate,
            BatchSearchApplyStatus::Failed,
            "عملیات لغو شد.",
        );
    }
    let bytes = match download_candidate_bytes(candidate, keys, fetch) {
        Ok(bytes) => bytes,
        Err(reason) => {
            return reject_apply(
                &target,
                candidate,
                BatchSearchApplyStatus::Failed,
                format!(
                    "دانلود از {} ناموفق بود: {reason}",
                    provider_display_name(&candidate.provider)
                ),
            )
        }
    };
    if cancel.load(Ordering::SeqCst) {
        return reject_apply(
            &target,
            candidate,
            BatchSearchApplyStatus::Failed,
            "عملیات لغو شد.",
        );
    }
    let (content, ext) = match normalize_downloaded_subtitle(bytes, candidate.format.as_deref()) {
        Ok(value) => value,
        Err(reason) => {
            return reject_apply(&target, candidate, BatchSearchApplyStatus::Rejected, reason)
        }
    };
    let Some(parent) = video.parent() else {
        return reject_apply(
            &target,
            candidate,
            BatchSearchApplyStatus::Failed,
            "پوشهٔ والد ویدیو مشخص نیست.",
        );
    };
    let Some(stem) = video
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
    else {
        return reject_apply(
            &target,
            candidate,
            BatchSearchApplyStatus::Failed,
            "نام فایل ویدیو معتبر نیست.",
        );
    };
    let dest = parent.join(format!("{stem}.fa.{ext}"));
    match place_subtitle_no_overwrite(&dest, &content) {
        Ok(PlaceOutcome::Placed) => {
            let label = format!(
                "{}: {}",
                provider_display_name(&candidate.provider),
                candidate
                    .release
                    .as_deref()
                    .filter(|release| !release.trim().is_empty())
                    .unwrap_or(&candidate.result_id)
            );
            logging::info(
                "batch-search",
                &format!(
                    "زیرنویس انتخاب‌شده از {} برای {} جانمایی شد: {}",
                    provider_display_name(&candidate.provider),
                    entry.file_name,
                    dest.display()
                ),
            );
            BatchSearchApplyResult {
                video_path: target.video_path,
                video_file_name: target.video_file_name,
                provider: candidate.provider.clone(),
                result_id: candidate.result_id.clone(),
                status: BatchSearchApplyStatus::Attached,
                output_path: Some(dest.to_string_lossy().into_owned()),
                source_label: Some(label),
                reason: Some(String::from(
                    "زیرنویس فارسی معتبر دانلود و کنار ویدیو جانمایی شد؛ فایل‌های قبلی دست‌نخورده ماندند.",
                )),
            }
        }
        Ok(PlaceOutcome::Conflict) => {
            let mut result = reject_apply(
                &target,
                candidate,
                BatchSearchApplyStatus::Conflict,
                "فایل زیرنویس مقصد هم‌زمان ساخته شد؛ بازنویسی نشد.",
            );
            result.output_path = Some(dest.to_string_lossy().into_owned());
            result
        }
        Err(reason) => reject_apply(&target, candidate, BatchSearchApplyStatus::Failed, reason),
    }
}

// ---------------------------------------------------------------------------
// Fixture E2E provider transport (فقط وقتی env صریحاً تنظیم شده باشد)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct FixtureRule {
    #[serde(default)]
    method: Option<String>,
    url_contains: String,
    #[serde(default)]
    body_contains: Option<String>,
    status: u16,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    body_file: Option<String>,
    #[serde(default)]
    delay_ms: Option<u64>,
}

/// پاسخ‌دهی fixture برای E2Eهای آفلاینِ Provider — در نبود env هرگز استفاده نمی‌شود.
pub fn fixture_response(
    fixture_dir: &Path,
    request: &HttpRequest,
) -> Result<HttpResponse, ProviderError> {
    let manifest_path = fixture_dir.join("responses.json");
    let bytes = fs::read(&manifest_path).map_err(|error| {
        ProviderError::new(
            ProviderErrorKind::Network,
            format!("خواندن fixture پاسخ Provider ناموفق بود: {error}"),
        )
    })?;
    let rules: Vec<FixtureRule> = serde_json::from_slice(&bytes).map_err(|error| {
        ProviderError::new(
            ProviderErrorKind::InvalidResponse,
            format!("JSON fixture نامعتبر بود: {error}"),
        )
    })?;
    let body_text = request
        .body
        .as_deref()
        .map(|body| String::from_utf8_lossy(body).into_owned())
        .unwrap_or_default();
    for rule in rules {
        if let Some(method) = &rule.method {
            if !method.eq_ignore_ascii_case(request.method) {
                continue;
            }
        }
        if !request.url.contains(&rule.url_contains) && !rule.url_contains.is_empty() {
            continue;
        }
        if let Some(needle) = &rule.body_contains {
            if !body_text.contains(needle) {
                continue;
            }
        }
        let body = if let Some(file) = &rule.body_file {
            let relative = Path::new(file);
            if relative.is_absolute() || file.contains("..") {
                return Err(ProviderError::new(
                    ProviderErrorKind::InvalidResponse,
                    String::from("مسیر body_file در fixture نامعتبر بود."),
                ));
            }
            fs::read(fixture_dir.join(relative)).map_err(|error| {
                ProviderError::new(
                    ProviderErrorKind::Network,
                    format!("خواندن body_file fixture ناموفق بود: {error}"),
                )
            })?
        } else {
            rule.body.unwrap_or_default().into_bytes()
        };
        if let Some(delay) = rule.delay_ms {
            std::thread::sleep(std::time::Duration::from_millis(delay.min(30_000)));
        }
        return Ok(HttpResponse {
            status: rule.status,
            body,
        });
    }
    Err(ProviderError::new(
        ProviderErrorKind::Network,
        format!(
            "پاسخ fixture برای {} {} پیدا نشد.",
            request.method,
            request.url.chars().take(120).collect::<String>()
        ),
    ))
}

// ---------------------------------------------------------------------------
// تست‌ها
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::time::Duration;

    fn entry(name: &str, show: &str, season: Option<u32>, episode: Option<u32>) -> VideoEntry {
        VideoEntry {
            id: format!(r"C:\Media\{name}"),
            path: format!(r"C:\Media\{name}"),
            file_name: name.to_string(),
            size_bytes: 100,
            modified_ms: None,
            parent_dir: r"C:\Media".into(),
            show_name: Some(show.to_string()),
            season,
            episode,
            sibling_subtitles: Vec::new(),
            analysis: None,
        }
    }

    fn series_entries(count: u32) -> Vec<VideoEntry> {
        let mut entries = Vec::new();
        for ep in 1..=count {
            let name = format!("Show.S01E{ep:02}.1080p.mkv");
            let mut item = entry(&name, "Show", Some(1), Some(ep));
            item.path = format!(r"C:\Media\Show\{name}");
            item.id = item.path.clone();
            item.parent_dir = r"C:\Media\Show".into();
            entries.push(item);
        }
        entries
    }

    fn target_for(entry: &VideoEntry) -> BatchSearchTarget {
        search_target_from_entry(entry)
    }

    #[test]
    fn classifies_13_episode_series_with_individual_queries() {
        let entries = series_entries(13);
        let plan = build_plan(&entries, vec!["opensubtitles".into()]);
        assert_eq!(plan.kind, BatchKind::Series);
        assert_eq!(plan.title, "Show");
        assert_eq!(plan.total, 13);
        assert!(plan.can_batch_search);
        assert_eq!(plan.targets.len(), 13);
        let episodes: Vec<Option<u32>> = plan.targets.iter().map(|t| t.episode).collect();
        assert_eq!(episodes, (1..=13).map(Some).collect::<Vec<_>>());
        for (index, target) in plan.targets.iter().enumerate() {
            let n = index as u32 + 1;
            assert_eq!(target.season, Some(1));
            assert_eq!(target.episode, Some(n));
            assert!(
                target.query.contains(&format!("قسمت {n:02}")),
                "{}",
                target.query
            );
            assert_eq!(target.search_context().season, Some(1));
            assert_eq!(target.search_context().episode, Some(n));
        }
    }

    #[test]
    fn classifies_mixed_seasons_as_one_series_and_unrelated_as_unrelated() {
        let mut entries = Vec::new();
        for season in [1u32, 2u32] {
            for ep in [1u32, 2u32] {
                let name = format!("Show.S{season:02}E{ep:02}.mkv");
                let mut item = entry(&name, "Show", Some(season), Some(ep));
                item.path = format!(r"C:\Media\Show\Season {season}\{name}");
                item.id = item.path.clone();
                entries.push(item);
            }
        }
        let plan = build_plan(&entries, vec!["opensubtitles".into()]);
        assert_eq!(plan.kind, BatchKind::Series);
        assert_eq!(plan.seasons, vec![1, 2]);
        assert_eq!(plan.total, 4);
        assert_eq!(
            plan.targets.iter().filter(|t| t.season == Some(2)).count(),
            2
        );

        let unrelated = vec![
            entry("ShowA.S01E01.mkv", "ShowA", Some(1), Some(1)),
            entry("ShowB.S01E01.mkv", "ShowB", Some(1), Some(1)),
            entry("Movie.2023.mkv", "Movies", None, None),
        ];
        let plan = build_plan(&unrelated, vec!["opensubtitles".into()]);
        assert_eq!(plan.kind, BatchKind::Unrelated);
        assert!(!plan.can_batch_search);
        assert_eq!(plan.total, 3);
    }

    #[test]
    fn movie_collection_is_detected_when_all_movies_share_folder() {
        let entries = vec![
            entry("Movie.A.2023.mkv", "Movies", None, None),
            entry("Movie.B.2024.mkv", "Movies", None, None),
        ];
        let plan = build_plan(&entries, vec!["opensubtitles".into()]);
        assert_eq!(plan.kind, BatchKind::MovieCollection);
        assert_eq!(plan.title, "Media");
        assert!(plan.can_batch_search);
    }

    fn os_search_json(episode: u32) -> String {
        serde_json::json!({
            "data": [{
                "id": format!("a{episode}"),
                "attributes": {
                    "release": format!("Show.S01E{episode:02}.1080p.WEB-DL"),
                    "votes": 40,
                    "ratings": 8.2,
                    "feature_details": {
                        "title": "Show",
                        "season": 1,
                        "episode": episode
                    },
                    "files": [{
                        "file_id": 1000 + episode,
                        "file_name": format!("Show.S01E{episode:02}.fa.srt"),
                        "size": 2048
                    }]
                }
            }]
        })
        .to_string()
    }

    #[test]
    fn partial_results_mark_matches_and_no_results_per_episode() {
        let entries = series_entries(3);
        let targets: Vec<_> = entries.iter().map(target_for).collect();
        let fetch = move |req: &HttpRequest| {
            let url = &req.url;
            if url.contains("episode=1") {
                Ok(HttpResponse {
                    status: 200,
                    body: os_search_json(1).into_bytes(),
                })
            } else if url.contains("episode=2") {
                Ok(HttpResponse {
                    status: 200,
                    body: br#"{"data":[]}"#.to_vec(),
                })
            } else {
                Err(ProviderError::new(
                    ProviderErrorKind::Server,
                    String::from("backend down"),
                ))
            }
        };
        let keys = ProviderKeys {
            opensubtitles: Some("test-key".into()),
            subdl: None,
        };
        let cancel = AtomicBool::new(false);
        let result = run_batch_search_with_fetch(
            "search-1",
            BatchKind::Series,
            "Show",
            &targets,
            &["opensubtitles".into()],
            &keys,
            HttpFetchKind::Injected(&fetch),
            &cancel,
            &|_, _| {},
        );
        assert_eq!(result.total, 3);
        assert_eq!(result.items.len(), 3);
        assert_eq!(result.items[0].status, BatchSearchItemStatus::Matched);
        assert_eq!(result.items[0].candidates.len(), 1);
        assert_eq!(result.items[0].candidates[0].season, Some(1));
        assert_eq!(result.items[0].candidates[0].episode, Some(1));
        assert_eq!(result.items[1].status, BatchSearchItemStatus::NoResults);
        assert_eq!(result.items[2].status, BatchSearchItemStatus::Failed);
        assert!(!result.running && !result.cancelled);
        // خطای یک قسمت بقیه را متوقف نکرد.
        assert_eq!(result.completed, 3);
    }

    #[test]
    fn ambiguous_episode_match_is_flagged_and_keeps_candidates_for_correct_episode_only() {
        let entries = series_entries(2);
        let targets: Vec<_> = entries.iter().map(target_for).collect();
        let fetch = move |req: &HttpRequest| {
            if req.url.contains("episode=1") {
                // دو نتیجهٔ confident برای قسمت ۱
                Ok(HttpResponse {
                    status: 200,
                    body: br#"{"data":[
                        {"attributes":{"release":"Show.S01E01.720p","votes":60,"feature_details":{"title":"Show","season":1,"episode":1},"files":[{"file_id":2001,"file_name":"a.srt"}]}},
                        {"attributes":{"release":"Show.S01E01.1080p","votes":80,"feature_details":{"title":"Show","season":1,"episode":1},"files":[{"file_id":2002,"file_name":"b.srt"}]}}
                    ]}"#.to_vec(),
                })
            } else {
                Ok(HttpResponse {
                    status: 200,
                    body: br#"{"data":[]}"#.to_vec(),
                })
            }
        };
        let keys = ProviderKeys {
            opensubtitles: Some("test-key".into()),
            subdl: None,
        };
        let cancel = AtomicBool::new(false);
        let result = run_batch_search_with_fetch(
            "search-amb",
            BatchKind::Series,
            "Show",
            &targets,
            &["opensubtitles".into()],
            &keys,
            HttpFetchKind::Injected(&fetch),
            &cancel,
            &|_, _| {},
        );
        assert_eq!(result.items[0].status, BatchSearchItemStatus::Ambiguous);
        assert_eq!(result.items[0].candidates.len(), 2);
        assert!(result.items[0]
            .candidates
            .iter()
            .all(|candidate| candidate.episode == Some(1)));
        assert_eq!(result.items[1].status, BatchSearchItemStatus::NoResults);
    }

    #[test]
    fn provider_failure_for_one_episode_does_not_abort_others() {
        let entries = series_entries(3);
        let targets: Vec<_> = entries.iter().map(target_for).collect();
        let fetch = move |req: &HttpRequest| {
            if req.url.contains("episode=2") {
                Err(ProviderError::new(
                    ProviderErrorKind::Network,
                    String::from("timeout for episode 2"),
                ))
            } else {
                let ep = if req.url.contains("episode=1") { 1 } else { 3 };
                Ok(HttpResponse {
                    status: 200,
                    body: os_search_json(ep).into_bytes(),
                })
            }
        };
        let keys = ProviderKeys {
            opensubtitles: Some("test-key".into()),
            subdl: None,
        };
        let cancel = AtomicBool::new(false);
        let result = run_batch_search_with_fetch(
            "search-partial-fail",
            BatchKind::Series,
            "Show",
            &targets,
            &["opensubtitles".into()],
            &keys,
            HttpFetchKind::Injected(&fetch),
            &cancel,
            &|_, _| {},
        );
        assert_eq!(result.items[0].status, BatchSearchItemStatus::Matched);
        assert_eq!(result.items[1].status, BatchSearchItemStatus::Failed);
        assert!(result.items[1].provider_reports.iter().any(|report| report
            .error
            .as_deref()
            .unwrap_or("")
            .contains("timeout")));
        assert_eq!(result.items[2].status, BatchSearchItemStatus::Matched);
    }

    #[test]
    fn mixed_seasons_send_each_episode_identity_and_match_correct_season() {
        let entries = [
            entry("Show.S01E01.mkv", "Show", Some(1), Some(1)),
            entry("Show.S02E01.mkv", "Show", Some(2), Some(1)),
        ];
        let targets: Vec<_> = entries.iter().map(target_for).collect();
        let fetch = move |req: &HttpRequest| {
            if req.url.contains("season=1&episode=1") {
                Ok(HttpResponse {
                    status: 200,
                    body: br#"{"data":[{"attributes":{"release":"Show.S01E01.1080p","votes":30,"feature_details":{"title":"Show","season":1,"episode":1},"files":[{"file_id":3001,"file_name":"s1.srt"}]}}]}"#.to_vec(),
                })
            } else if req.url.contains("season=2&episode=1") {
                Ok(HttpResponse {
                    status: 200,
                    body: br#"{"data":[{"attributes":{"release":"Show.S02E01.1080p","votes":30,"feature_details":{"title":"Show","season":2,"episode":1},"files":[{"file_id":3002,"file_name":"s2.srt"}]}}]}"#.to_vec(),
                })
            } else {
                Ok(HttpResponse {
                    status: 200,
                    body: br#"{"data":[]}"#.to_vec(),
                })
            }
        };
        let keys = ProviderKeys {
            opensubtitles: Some("test-key".into()),
            subdl: None,
        };
        let cancel = AtomicBool::new(false);
        let result = run_batch_search_with_fetch(
            "search-mixed-seasons",
            BatchKind::Series,
            "Show",
            &targets,
            &["opensubtitles".into()],
            &keys,
            HttpFetchKind::Injected(&fetch),
            &cancel,
            &|_, _| {},
        );
        assert_eq!(result.items[0].status, BatchSearchItemStatus::Matched);
        assert_eq!(result.items[1].status, BatchSearchItemStatus::Matched);
        assert_eq!(result.items[0].candidates[0].season, Some(1));
        assert_eq!(result.items[1].candidates[0].season, Some(2));
    }

    #[test]
    fn bounded_concurrency_is_never_exceeded_and_requests_are_deduplicated() {
        let entries = series_entries(8);
        let targets: Vec<_> = entries.iter().map(target_for).collect();
        let in_flight = AtomicUsize::new(0);
        let max_in_flight = AtomicUsize::new(0);
        let calls = AtomicUsize::new(0);
        let fetch = |req: &HttpRequest| {
            calls.fetch_add(1, Ordering::SeqCst);
            let now = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
            max_in_flight.fetch_max(now, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(15));
            let ep = req
                .url
                .split("episode=")
                .nth(1)
                .and_then(|rest| rest.split('&').next())
                .and_then(|num| num.parse::<u32>().ok())
                .unwrap_or(1);
            in_flight.fetch_sub(1, Ordering::SeqCst);
            Ok(HttpResponse {
                status: 200,
                body: os_search_json(ep).into_bytes(),
            })
        };
        let keys = ProviderKeys {
            opensubtitles: Some("test-key".into()),
            subdl: None,
        };
        let cancel = AtomicBool::new(false);
        let result = run_batch_search_with_fetch(
            "search-concurrency",
            BatchKind::Series,
            "Show",
            &targets,
            &["opensubtitles".into()],
            &keys,
            HttpFetchKind::Injected(&fetch),
            &cancel,
            &|_, _| {},
        );
        assert_eq!(result.items.len(), 8);
        assert!(result
            .items
            .iter()
            .all(|item| item.status == BatchSearchItemStatus::Matched));
        assert!(
            max_in_flight.load(Ordering::SeqCst) <= MAX_SEARCH_CONCURRENCY,
            "هم‌زمانی از سقف بیشتر شد: {}",
            max_in_flight.load(Ordering::SeqCst)
        );
        assert_eq!(
            calls.load(Ordering::SeqCst),
            8,
            "برای هر قسمت دقیقاً یک درخواست"
        );
    }

    #[test]
    fn duplicate_target_queries_share_one_provider_request() {
        let base = series_entries(1);
        let mut duplicate = base[0].clone();
        duplicate.path = r"C:\Media\Duplicate\Show.S01E01.1080p.mkv".into();
        duplicate.id = duplicate.path.clone();
        let targets = vec![target_for(&base[0]), target_for(&duplicate)];
        let calls = AtomicUsize::new(0);
        let fetch = |_req: &HttpRequest| {
            calls.fetch_add(1, Ordering::SeqCst);
            Ok(HttpResponse {
                status: 200,
                body: os_search_json(1).into_bytes(),
            })
        };
        let keys = ProviderKeys {
            opensubtitles: Some("test-key".into()),
            subdl: None,
        };
        let cancel = AtomicBool::new(false);
        let result = run_batch_search_with_fetch(
            "search-dedupe",
            BatchKind::Series,
            "Show",
            &targets,
            &["opensubtitles".into()],
            &keys,
            HttpFetchKind::Injected(&fetch),
            &cancel,
            &|_, _| {},
        );
        assert_eq!(result.items.len(), 2);
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "پرس‌وجوی تکراری نباید دوباره به Provider برود"
        );
        assert!(result.items.iter().all(|item| item.candidates.len() == 1));
    }

    #[test]
    fn cancellation_stops_remaining_episodes_while_preserving_completed_results() {
        let entries = series_entries(13);
        let targets: Vec<_> = entries.iter().map(target_for).collect();
        let started = AtomicUsize::new(0);
        let calls = AtomicUsize::new(0);
        let cancel = AtomicBool::new(false);
        // fetch برای همهٔ درخواست‌ها منتظر لغو می‌ماند؛ بعد از لغو هم نتیجهٔ
        // ناموفق/لغو برمی‌گرداند تا فقط workerهای شروع‌شده درخواست زده باشند.
        let fetch = |_req: &HttpRequest| {
            calls.fetch_add(1, Ordering::SeqCst);
            started.fetch_add(1, Ordering::SeqCst);
            while !cancel.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(ProviderError::new(
                ProviderErrorKind::Network,
                String::from("cancelled"),
            ))
        };
        let keys = ProviderKeys {
            opensubtitles: Some("test-key".into()),
            subdl: None,
        };
        let result = std::thread::scope(|scope| {
            let handle = scope.spawn(|| {
                run_batch_search_with_fetch(
                    "search-cancel",
                    BatchKind::Series,
                    "Show",
                    &targets,
                    &["opensubtitles".into()],
                    &keys,
                    HttpFetchKind::Injected(&fetch),
                    &cancel,
                    &|_, _| {},
                )
            });
            let deadline = std::time::Instant::now() + Duration::from_secs(3);
            while started.load(Ordering::SeqCst) == 0 && std::time::Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(started.load(Ordering::SeqCst) >= 1);
            cancel.store(true, Ordering::SeqCst);
            handle.join().unwrap()
        });
        assert!(result.cancelled);
        assert_eq!(result.total, 13);
        assert_eq!(result.completed, 13);
        assert!(result
            .items
            .iter()
            .all(|item| item.status == BatchSearchItemStatus::Cancelled));
        // فقط workerهای شروع‌شده درخواست زده‌اند؛ بقیه هرگز شروع نشدند.
        assert!(
            calls.load(Ordering::SeqCst) <= MAX_SEARCH_CONCURRENCY,
            "in-flight calls: {}",
            calls.load(Ordering::SeqCst)
        );
    }

    #[test]
    fn rate_limited_provider_is_stopped_for_remaining_episodes() {
        let entries = series_entries(4);
        let targets: Vec<_> = entries.iter().map(target_for).collect();
        let calls = AtomicUsize::new(0);
        let fetch = |_req: &HttpRequest| {
            calls.fetch_add(1, Ordering::SeqCst);
            Ok(HttpResponse {
                status: 429,
                body: b"slow down".to_vec(),
            })
        };
        let keys = ProviderKeys {
            opensubtitles: Some("test-key".into()),
            subdl: None,
        };
        let cancel = AtomicBool::new(false);
        let result = run_batch_search_with_fetch(
            "search-rate",
            BatchKind::Series,
            "Show",
            &targets,
            &["opensubtitles".into()],
            &keys,
            HttpFetchKind::Injected(&fetch),
            &cancel,
            &|_, _| {},
        );
        assert!(result
            .items
            .iter()
            .all(|item| item.status == BatchSearchItemStatus::Failed));
        assert!(
            calls.load(Ordering::SeqCst) < 4,
            "پس از 429 نباید بقیهٔ قسمت‌ها دوباره درخواست بزنند ({} درخواست)",
            calls.load(Ordering::SeqCst)
        );
        assert!(result.items.iter().all(|item| item
            .provider_reports
            .iter()
            .any(|report| report.error_kind == Some(ProviderErrorKind::RateLimited))));
    }

    #[test]
    fn apply_rejects_wrong_episode_and_preserves_existing_files() {
        let root = std::env::temp_dir().join(format!(
            "subsync-batch-apply-{}-{}",
            std::process::id(),
            crate::subtitle::extraction::unique_probe_token()
        ));
        fs::create_dir_all(&root).unwrap();
        let video = root.join("Show.S01E01.mkv");
        fs::write(&video, b"video-bytes").unwrap();
        let mut item = entry("Show.S01E01.mkv", "Show", Some(1), Some(1));
        item.path = video.to_string_lossy().into_owned();
        item.id = item.path.clone();
        item.parent_dir = root.to_string_lossy().into_owned();

        let wrong_candidate = BatchSearchCandidate {
            provider: "opensubtitles".into(),
            result_id: "4002".into(),
            title: Some("Show".into()),
            season: Some(1),
            episode: Some(2),
            release: Some("Show.S01E02.1080p".into()),
            format: Some("srt".into()),
            language: Some("fa".into()),
            votes: Some(50),
            rating: None,
            notes: None,
            score: 0.95,
            confident: true,
        };
        let keys = ProviderKeys {
            opensubtitles: Some("test-key".into()),
            subdl: None,
        };
        let cancel = AtomicBool::new(false);
        let fetch = |_req: &HttpRequest| -> Result<HttpResponse, ProviderError> {
            panic!("کاندیدای قسمت اشتباه نباید حتی دانلود شود")
        };
        let result = apply_candidate_with_fetch(
            &item,
            &wrong_candidate,
            &keys,
            HttpFetchKind::Injected(&fetch),
            &cancel,
        );
        assert_eq!(result.status, BatchSearchApplyStatus::Rejected);
        assert!(!root.join("Show.S01E01.fa.srt").exists());

        // کاندیدای درست + فایل موجود کاربر → conflict و حفظ بایت‌های کاربر.
        let existing = root.join("Show.S01E01.fa.srt");
        fs::write(&existing, b"user subtitle").unwrap();
        let right_candidate = BatchSearchCandidate {
            episode: Some(1),
            result_id: "4001".into(),
            release: Some("Show.S01E01.1080p".into()),
            ..wrong_candidate.clone()
        };
        let result = apply_candidate_with_fetch(
            &item,
            &right_candidate,
            &keys,
            HttpFetchKind::Injected(&fetch),
            &cancel,
        );
        assert_eq!(result.status, BatchSearchApplyStatus::Conflict);
        assert_eq!(fs::read(&existing).unwrap(), b"user subtitle");

        // حذف فایل کاربر و اعمال واقعی با پاسخ‌های fixture HTTP.
        let _ = fs::remove_file(&existing);
        let srt = "1\n00:00:01,000 --> 00:00:03,000\nسلام دنیا\n\n2\n00:00:04,000 --> 00:00:06,000\nپایان\n";
        let fetch_ok = |req: &HttpRequest| -> Result<HttpResponse, ProviderError> {
            if req.method == "POST" && req.url.ends_with("/downloads") {
                Ok(HttpResponse {
                    status: 200,
                    body: br#"{"link":"https://dl.example/sub.srt"}"#.to_vec(),
                })
            } else if req.method == "GET" && req.url == "https://dl.example/sub.srt" {
                Ok(HttpResponse {
                    status: 200,
                    body: srt.as_bytes().to_vec(),
                })
            } else {
                Err(ProviderError::new(
                    ProviderErrorKind::Network,
                    format!("unexpected request {} {}", req.method, req.url),
                ))
            }
        };
        let unknown = root.join("Show.S01E01.mkv");
        let video_before = fs::read(&unknown).unwrap();
        let applied = apply_candidate_with_fetch(
            &item,
            &right_candidate,
            &keys,
            HttpFetchKind::Injected(&fetch_ok),
            &cancel,
        );
        assert_eq!(
            applied.status,
            BatchSearchApplyStatus::Attached,
            "{:?}",
            applied.reason
        );
        let placed = root.join("Show.S01E01.fa.srt");
        assert_eq!(fs::read(&placed).unwrap(), srt.as_bytes());
        assert_eq!(fs::read(&unknown).unwrap(), video_before);
        // اعمال دوباره هیچ فایل تکراری/بازنویسی نمی‌سازد.
        let again = apply_candidate_with_fetch(
            &item,
            &right_candidate,
            &keys,
            HttpFetchKind::Injected(&fetch_ok),
            &cancel,
        );
        assert_eq!(again.status, BatchSearchApplyStatus::Conflict);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn apply_rejects_non_persian_downloaded_content() {
        let root = std::env::temp_dir().join(format!(
            "subsync-batch-nonpersian-{}-{}",
            std::process::id(),
            crate::subtitle::extraction::unique_probe_token()
        ));
        fs::create_dir_all(&root).unwrap();
        let video = root.join("Show.S01E01.mkv");
        fs::write(&video, b"video-bytes").unwrap();
        let mut item = entry("Show.S01E01.mkv", "Show", Some(1), Some(1));
        item.path = video.to_string_lossy().into_owned();
        item.id = item.path.clone();
        let candidate = BatchSearchCandidate {
            provider: "opensubtitles".into(),
            result_id: "5001".into(),
            title: Some("Show".into()),
            season: Some(1),
            episode: Some(1),
            release: Some("Show.S01E01.1080p".into()),
            format: Some("srt".into()),
            language: Some("fa".into()),
            votes: Some(20),
            rating: None,
            notes: None,
            score: 0.9,
            confident: true,
        };
        let keys = ProviderKeys {
            opensubtitles: Some("test-key".into()),
            subdl: None,
        };
        let cancel = AtomicBool::new(false);
        let fetch = |req: &HttpRequest| -> Result<HttpResponse, ProviderError> {
            if req.method == "POST" {
                Ok(HttpResponse {
                    status: 200,
                    body: br#"{"link":"https://dl.example/english.srt"}"#.to_vec(),
                })
            } else {
                Ok(HttpResponse {
                    status: 200,
                    body: b"1\n00:00:01,000 --> 00:00:02,000\nHello world\n".to_vec(),
                })
            }
        };
        let result = apply_candidate_with_fetch(
            &item,
            &candidate,
            &keys,
            HttpFetchKind::Injected(&fetch),
            &cancel,
        );
        assert_eq!(result.status, BatchSearchApplyStatus::Rejected);
        assert!(result.reason.unwrap().contains("فارسی"));
        assert!(!root.join("Show.S01E01.fa.srt").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn fixture_transport_matches_rules_and_errors_clearly() {
        let root = std::env::temp_dir().join(format!(
            "subsync-batch-fixture-{}-{}",
            std::process::id(),
            crate::subtitle::extraction::unique_probe_token()
        ));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("sub.srt"), b"persian fixture").unwrap();
        fs::write(
            root.join("responses.json"),
            br#"[
                {"method":"GET","url_contains":"episode=1","status":200,"body":"{\"data\":[]}"},
                {"method":"POST","url_contains":"/downloads","body_contains":"1001","status":200,"body":"{\"link\":\"x\"}"},
                {"method":"GET","url_contains":"dl.example","status":200,"body_file":"sub.srt"}
            ]"#,
        )
        .unwrap();
        let get = HttpRequest {
            method: "GET",
            url: "https://api.opensubtitles.com/api/v1/subtitles?episode=1".into(),
            headers: vec![],
            body: None,
        };
        let response = fixture_response(&root, &get).unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.body, b"{\"data\":[]}");
        let post = HttpRequest {
            method: "POST",
            url: "https://api.opensubtitles.com/api/v1/downloads".into(),
            headers: vec![],
            body: Some(br#"{"file_id": 1001}"#.to_vec()),
        };
        assert_eq!(fixture_response(&root, &post).unwrap().status, 200);
        let file = HttpRequest {
            method: "GET",
            url: "https://dl.example/sub.srt".into(),
            headers: vec![],
            body: None,
        };
        assert_eq!(
            fixture_response(&root, &file).unwrap().body,
            b"persian fixture"
        );
        let missing = HttpRequest {
            method: "GET",
            url: "https://unknown.example/x".into(),
            headers: vec![],
            body: None,
        };
        assert!(fixture_response(&root, &missing).is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn group_search_plan_builds_one_query_for_series_and_collection() {
        let entries = series_entries(13);
        let plan = build_group_search_plan(&entries);
        assert_eq!(plan.kind, BatchKind::Series);
        assert!(plan.confident);
        assert_eq!(
            plan.query.as_deref(),
            Some("Show Season 1 Episodes 01-13 Persian subtitles")
        );

        let over = vec![
            entry(
                "Overlord.II.S02E01.1080p.WEB-DL.Farsi.Sub.Film2Media.mkv",
                "Overlord II",
                Some(2),
                Some(1),
            ),
            entry(
                "Overlord.II.S02E02.1080p.WEB-DL.Farsi.Sub.Film2Media.mkv",
                "Overlord II",
                Some(2),
                Some(2),
            ),
        ];
        let plan = build_group_search_plan(&over);
        assert_eq!(
            plan.query.as_deref(),
            Some("Overlord II Episodes 01-02 Persian subtitles")
        );

        let movies = vec![
            entry("Movie One (2020).mkv", "Movie One", None, None),
            entry("Movie Two (2021).mkv", "Movie Two", None, None),
        ];
        let plan = build_group_search_plan(&movies);
        assert_eq!(plan.kind, BatchKind::MovieCollection);
        assert_eq!(plan.query.as_deref(), Some("Media Persian subtitles"));
    }

    #[test]
    fn group_search_plan_never_invents_query_for_unrelated_or_generic() {
        let mut a = entry("Alpha.mkv", "Alpha", None, None);
        a.path = r"C:\Media\A\Alpha.mkv".into();
        a.id = a.path.clone();
        let mut b = entry("Beta.mkv", "Beta", None, None);
        b.path = r"C:\Media\B\Beta.mkv".into();
        b.id = b.path.clone();
        let plan = build_group_search_plan(&[a, b]);
        assert_eq!(plan.kind, BatchKind::Unrelated);
        assert!(!plan.confident);
        assert!(plan.query.is_none());

        let mut generic_a = entry("Alpha.mkv", "Alpha", None, None);
        generic_a.path = r"C:\Media\Movies\Alpha.mkv".into();
        generic_a.id = generic_a.path.clone();
        let mut generic_b = entry("Beta.mkv", "Beta", None, None);
        generic_b.path = r"C:\Media\Movies\Beta.mkv".into();
        generic_b.id = generic_b.path.clone();
        let plan = build_group_search_plan(&[generic_a, generic_b]);
        assert_eq!(plan.kind, BatchKind::MovieCollection);
        assert!(!plan.confident);
        assert!(plan.query.is_none());
    }
}
