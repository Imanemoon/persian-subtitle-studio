//! کشف بین‌فایلی زیرنویس داخلی — درونِ مرحلهٔ Extracting اجرا می‌شود، نه به‌عنوان
//! سیستم پردازش موازی. دو استراتژی صریح و جدا که هرگز با هم مخلوط نمی‌شوند:
//!
//! - **سریال**: کاندیداها = فایل‌های هم‌سریال/هم‌فصل در همان پوشه؛ نزدیک‌ترین
//!   قسمت اول و سقف بررسی `SERIES_DISCOVERY_LIMIT` کاندیدا. بدون نتیجه، همین‌جا
//!   تمام می‌شود و کار با منابع آنلاین ادامه می‌یابد — هیچ‌وقت همهٔ قسمت‌ها پروب
//!   نمی‌شوند. کاندیدایِ هم‌قسمت نبودن پیش از هر پروبی با گیت هویت رد می‌شود.
//! - **فیلم**: کاندیداها = فایل‌های هم‌عنوانِ نرمال‌شده با همان شمارهٔ جزء؛
//!   بدون سقف عددی (جامع) — فیلتر عنوان ناهم‌عنوان‌ها را پیش از هر پروبی حذف
//!   می‌کند، پس جامع‌بودن هزینهٔ پروب بی‌دلیل ندارد.
//!
//! قانون درستی: زیرنویسِ یک فایل دیگر فقط وقتی مرجع سینک می‌شود که
//! «هم‌محتوایی» با شواهد ساختاری تأیید شود — هویت قسمت (تک‌به‌تک، بازه، زنجیره)
//! یا عنوان فیلم + جزء، و **گیت طول ویدیو** (fail-closed: طول نامعلوم = رد).
//! نام فایل به‌تنهایی هرگز کافی نیست و اطمینان ناکافی = رد کاندیدا.
//!
//! کش درون-run: نتیجهٔ پروب/استخراج هر ویدیو در همین run یک‌بار ذخیره می‌شود
//! (کلید شامل حجم فایل — تغییر ویدیو کش را بی‌اعتبار می‌کند). هیچ کش
//! ماندگاری وجود ندارد؛ workspace موقت با Drop پاک می‌شود.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::models::{SubtitleKind, SubtitleStream, VideoEntry};
use crate::scanner::naming::{
    parse_episode_identity, parse_movie_identity, EpisodeIdentity, MovieIdentity,
};
use crate::state::AppState;
use crate::subsource::plan::path_key;
use crate::subtitle::extraction::extract_track_to_temp;
use crate::subtitle::scoring::{
    self, ScoredCandidate, TrackScore, MIN_PERSIAN_CHARS, MIN_PERSIAN_DENSITY,
};

/// سقف بررسی کاندیدا برای استراتژی سریال — سقف داخلی pass کشف، نه سقف کل
/// pipeline؛ منابع آنلاین پس از این pass همیشه در دسترس‌اند.
pub(crate) const SERIES_DISCOVERY_LIMIT: usize = 3;

/// گیت طول ویدیوی سریال — قسمت‌های یکسان در رلیزهای متفاوت عملاً هم‌طول‌اند؛
/// این گیت فقط ناسازگاری فاحش را می‌گیرد (هویت قسمت گیت اصلی است).
pub(crate) const SERIES_DURATION_TOLERANCE: f64 = 0.05;

/// گیت طول ویدیوی فیلم — سخت‌گیرانه‌تر، چون هویت فیلم از نام می‌آید؛
/// برش‌های متفاوت (Extended و…) با اختلاف دقیقه‌ای رد می‌شوند.
pub(crate) const MOVIE_DURATION_TOLERANCE: f64 = 0.015;

const WORKSPACE_PREFIX: &str = "subsync-crossfile-";

/// خطای سطح pass کشف — لغو از شکست واقعی تفکیک می‌شود.
#[derive(Debug)]
pub(crate) enum DiscoveryError {
    Cancelled,
    Failed(String),
}

/// زیرنویس کشف‌شده برای یک ویدیوی هدف — با تمام اتصال به منبع و شواهد.
#[derive(Debug)]
pub(crate) struct DiscoveredReference {
    pub target_path: String,
    pub source_video_path: String,
    pub source_video_name: String,
    pub stream_index: u32,
    /// مسیر جانمایی‌شده کنار ویدیوی هدف — `None` یعنی جانمایی ناموفق بود
    pub placed_path: Option<PathBuf>,
    /// دلیل جانمایی ناموفق — برای warning صادقانه
    pub placement_error: Option<String>,
    /// برچسب Track به همان قالب گزینه‌های تصمیم
    pub label: String,
    pub score: f64,
    /// شواهد هم‌محتوایی (هویت + طول)
    pub match_reasons: Vec<String>,
    /// دلایل امتیازدهی محتوا (از scoring)
    pub score_reasons: Vec<String>,
}

/// استراتژی کشف یک ویدیوی هدف — سریال یا فیلم؛ تشخیص یک‌بار و صریح.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum DiscoveryStrategy {
    Series {
        identity: EpisodeIdentity,
        show: String,
    },
    Movie {
        identity: MovieIdentity,
    },
}

/// استراتژی یک ویدیو را از متادیتای اسکن تشخیص می‌دهد.
/// هویت قسمت + نام سریال = سریال؛ در غیر این صورت هویت فیلم؛ هیچ‌کدام = کشف نمی‌شود.
pub(crate) fn build_strategy(entry: &VideoEntry) -> Option<DiscoveryStrategy> {
    let stem = Path::new(&entry.file_name)
        .file_stem()?
        .to_string_lossy()
        .into_owned();
    if let Some(identity) = parse_episode_identity(&stem) {
        if let Some(show) = entry
            .show_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return Some(DiscoveryStrategy::Series {
                identity,
                show: show.to_string(),
            });
        }
    }
    let identity = parse_movie_identity(&stem)?;
    Some(DiscoveryStrategy::Movie { identity })
}

fn file_stem_of(entry: &VideoEntry) -> Option<String> {
    Path::new(&entry.file_name)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
}

fn season_of(identity: &EpisodeIdentity) -> u32 {
    match identity {
        EpisodeIdentity::Single { season, .. }
        | EpisodeIdentity::Range { season, .. }
        | EpisodeIdentity::Sequence { season, .. } => *season,
    }
}

fn first_episode(identity: &EpisodeIdentity) -> u32 {
    match identity {
        EpisodeIdentity::Single { episode, .. } => *episode,
        EpisodeIdentity::Range { episode_start, .. } => *episode_start,
        EpisodeIdentity::Sequence { episodes, .. } => episodes.first().copied().unwrap_or(0),
    }
}

/// tier کیفیت از نام فایل — همان منطق رتبه‌بندی منابع؛ فقط برای ترتیب قطعی.
fn quality_tier_of(file_name: &str) -> &'static str {
    let lower = file_name.to_lowercase();
    if lower.contains("1080") {
        "1080p"
    } else if lower.contains("720") {
        "720p"
    } else {
        "other"
    }
}

/// گیت طول ویدیو — هر دو طول باید معلوم باشند؛ fail-closed روی نامعلوم.
pub(crate) fn duration_compatible(
    target: Option<f64>,
    candidate: Option<f64>,
    tolerance: f64,
) -> bool {
    let (Some(a), Some(b)) = (target, candidate) else {
        return false;
    };
    let max = a.max(b);
    max > 0.0 && (a - b).abs() / max <= tolerance
}

/// رتبه‌بندی کاندیداهای سریال برای یک هدف — pure و قطعی.
///
/// گیت‌های انتخاب: همان پوشه، همان نام سریال، همان فصل، هویت قسمت قابل‌پارس.
/// ترتیب: هم‌قسمت بودن با هدف، بعد نزدیکی شمارهٔ قسمت، بعد tier کیفیت، بعد نام.
pub(crate) fn rank_series_candidates<'a>(
    target: &VideoEntry,
    identity: &EpisodeIdentity,
    show: &str,
    library: &'a [VideoEntry],
) -> Vec<&'a VideoEntry> {
    let target_parent = path_key(&target.parent_dir);
    let target_tier = quality_tier_of(&target.file_name);
    let target_first = first_episode(identity);
    let mut ranked: Vec<(&VideoEntry, EpisodeIdentity)> = Vec::new();
    for e in library {
        if e.path == target.path {
            continue;
        }
        if path_key(&e.parent_dir) != target_parent {
            continue;
        }
        let Some(c_show) = e
            .show_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if !c_show.eq_ignore_ascii_case(show) {
            continue;
        }
        let Some(c_stem) = file_stem_of(e) else {
            continue;
        };
        let Some(c_identity) = parse_episode_identity(&c_stem) else {
            continue;
        };
        if season_of(&c_identity) != season_of(identity) {
            continue;
        }
        ranked.push((e, c_identity));
    }
    ranked.sort_by(|(a, ai), (b, bi)| {
        let a_key = (
            ai != identity,
            first_episode(ai).abs_diff(target_first),
            quality_tier_of(&a.file_name) != target_tier,
            a.file_name.to_lowercase(),
        );
        let b_key = (
            bi != identity,
            first_episode(bi).abs_diff(target_first),
            quality_tier_of(&b.file_name) != target_tier,
            b.file_name.to_lowercase(),
        );
        a_key.cmp(&b_key)
    });
    ranked.into_iter().map(|(e, _)| e).collect()
}

/// رتبه‌بندی کاندیداهای فیلم برای یک هدف — pure و قطعی؛ بدون سقف عددی.
///
/// گیت‌های انتخاب: همان پوشه، بدون الگوی سریال (جداسازی صریح استراتژی‌ها)،
/// عنوان نرمال‌شدهٔ یکسان و شمارهٔ جزء یکسان.
pub(crate) fn rank_movie_candidates<'a>(
    target: &VideoEntry,
    identity: &MovieIdentity,
    library: &'a [VideoEntry],
) -> Vec<&'a VideoEntry> {
    let target_parent = path_key(&target.parent_dir);
    let target_tier = quality_tier_of(&target.file_name);
    let mut ranked: Vec<&VideoEntry> = Vec::new();
    for e in library {
        if e.path == target.path {
            continue;
        }
        if path_key(&e.parent_dir) != target_parent {
            continue;
        }
        let Some(c_stem) = file_stem_of(e) else {
            continue;
        };
        if parse_episode_identity(&c_stem).is_some() {
            continue;
        }
        let Some(c_identity) = parse_movie_identity(&c_stem) else {
            continue;
        };
        if c_identity != *identity {
            continue;
        }
        ranked.push(e);
    }
    ranked.sort_by(|a, b| {
        (quality_tier_of(&a.file_name) != target_tier)
            .cmp(&(quality_tier_of(&b.file_name) != target_tier))
            .then_with(|| a.file_name.to_lowercase().cmp(&b.file_name.to_lowercase()))
    });
    ranked
}

/// بهترین Track متنیِ دارای شواهد فارسی یک ویدیو — پس از استخراج موقت و
/// امتیازدهی محتوا. `None` یعنی در این ویدیو مرجع قابل‌اعتمادی نیست.
#[derive(Debug, Clone)]
struct CachedTrack {
    stream_index: u32,
    /// فایل استخراج‌شده داخل workspace موقت run
    path: PathBuf,
    score: TrackScore,
    label: String,
}

/// نتیجهٔ بررسی کامل یک ویدیوی کاندیدا (خارج از کش).
#[derive(Debug, Clone)]
struct InspectedVideo {
    duration: Option<f64>,
    best_track: Option<CachedTrack>,
}

/// شناسهٔ قطعی یک Track کشف‌شده — ترتیب برای tie-break امتیاز.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct TrackRef {
    video_path: String,
    stream_index: u32,
}

struct DiscoveryRun<'a> {
    cancel: &'a AtomicBool,
    /// کش طول ویدیو — کلید path_key#len؛ حتی None هم کش می‌شود.
    durations: HashMap<String, Option<f64>>,
    /// کش بررسی کامل کاندیداها — کلید path_key#len.
    inspected: HashMap<String, InspectedVideo>,
    /// workspace موقت استخراج‌ها — با Drop پاک می‌شود.
    workspace: Option<PathBuf>,
}

impl Drop for DiscoveryRun<'_> {
    fn drop(&mut self) {
        if let Some(root) = self.workspace.take() {
            if let Err(e) = std::fs::remove_dir_all(&root) {
                crate::logging::warn(
                    "pipeline",
                    &format!("پاک‌سازی workspace کشف بین‌فایلی ناموفق بود: {e}"),
                );
            }
        }
    }
}

/// کلید کش یک مسیر — حجم و زمان تغییر فایل کلید را عوض می‌کنند (ابطال کش).
/// فایلِ تغییرکرده در همان run دوباره بررسی می‌شود؛ هیچ کش ماندگاری نیست.
fn cache_key(path: &str) -> Option<String> {
    let meta = std::fs::symlink_metadata(path).ok();
    let len = meta
        .as_ref()
        .map(|m| m.len().to_string())
        .unwrap_or_else(|| "?".into());
    let modified = meta
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos().to_string())
        .unwrap_or_else(|| "?".into());
    Some(format!("{}#{}#{}", path_key(path), len, modified))
}

impl<'a> DiscoveryRun<'a> {
    fn new(cancel: &'a AtomicBool) -> Self {
        DiscoveryRun {
            cancel,
            durations: HashMap::new(),
            inspected: HashMap::new(),
            workspace: None,
        }
    }

    fn workspace_root(&mut self) -> Result<&Path, DiscoveryError> {
        if self.workspace.is_none() {
            let root = std::env::temp_dir().join(format!(
                "{WORKSPACE_PREFIX}{}",
                crate::subtitle::extraction::unique_probe_token()
            ));
            std::fs::create_dir_all(&root)
                .map_err(|e| DiscoveryError::Failed(format!("ساخت workspace کشف بین‌فایلی: {e}")))?;
            self.workspace = Some(root);
        }
        Ok(self.workspace.as_deref().expect("همین بالا ساخته شد"))
    }

    /// طول ویدیو با کش — `Err(Cancelled)` فقط برای لغو واقعی.
    fn duration_of(
        &mut self,
        state: &AppState,
        entry: &VideoEntry,
    ) -> Result<Option<f64>, DiscoveryError> {
        if self.cancel.load(Ordering::SeqCst) {
            return Err(DiscoveryError::Cancelled);
        }
        let Some(key) = cache_key(&entry.path) else {
            return Ok(None);
        };
        if let Some(cached) = self.durations.get(&key) {
            return Ok(*cached);
        }
        let duration = match crate::commands::media::resolve_tool(state, "ffprobe") {
            Err(_) => None,
            Ok(ffprobe) => {
                match crate::media::ffprobe::probe_duration(
                    &ffprobe,
                    Path::new(&entry.path),
                    self.cancel,
                ) {
                    Ok(duration) => duration,
                    Err(crate::media::ffprobe::ProbeError::Cancelled) => {
                        return Err(DiscoveryError::Cancelled);
                    }
                    Err(_) => None,
                }
            }
        };
        self.durations.insert(key, duration);
        Ok(duration)
    }

    /// بررسی کامل یک کاندیدا: طول + استریم‌ها + استخراج موقت + امتیازدهی.
    /// کش کامل — هر ویدیو در یک run حداکثر یک‌بار بررسی می‌شود.
    fn inspect_video(
        &mut self,
        state: &AppState,
        ffmpeg: &Path,
        entry: &VideoEntry,
    ) -> Result<InspectedVideo, DiscoveryError> {
        if self.cancel.load(Ordering::SeqCst) {
            return Err(DiscoveryError::Cancelled);
        }
        let Some(key) = cache_key(&entry.path) else {
            return Ok(InspectedVideo {
                duration: None,
                best_track: None,
            });
        };
        if let Some(cached) = self.inspected.get(&key) {
            return Ok(cached.clone());
        }
        let duration = self.duration_of(state, entry)?;
        let video = Path::new(&entry.path);

        let streams: Option<Vec<SubtitleStream>> =
            match crate::commands::media::resolve_tool(state, "ffprobe") {
                Err(_) => None,
                Ok(ffprobe) => match crate::media::ffprobe::probe_subtitle_streams(
                    &ffprobe,
                    video,
                    self.cancel,
                ) {
                    Ok(streams) => Some(streams),
                    Err(crate::media::ffprobe::ProbeError::Cancelled) => {
                        return Err(DiscoveryError::Cancelled);
                    }
                    // پروب ناموفق = وضعیت نامعلوم — fail-closed، کاندیدا رد می‌شود
                    Err(_) => None,
                },
            };

        let mut best: Option<CachedTrack> = None;
        if let Some(streams) = streams {
            // ترتیب قطعی: Trackهای tag‌دار فارسی اول، بعد بقیهٔ متنی‌ها؛ داخل هر
            // گروه بر اساس شمارهٔ استریم
            let mut text_tracks: Vec<&SubtitleStream> = streams
                .iter()
                .filter(|s| s.kind == SubtitleKind::Text)
                .collect();
            text_tracks.sort_by(|a, b| {
                let tagged = |s: &SubtitleStream| s.persian_candidate || s.persian_confirmed;
                tagged(b)
                    .cmp(&tagged(a))
                    .then(a.stream_index.cmp(&b.stream_index))
            });
            for track in text_tracks {
                if self.cancel.load(Ordering::SeqCst) {
                    return Err(DiscoveryError::Cancelled);
                }
                let tagged = track.persian_candidate || track.persian_confirmed;
                let workspace = self.workspace_root()?.to_path_buf();
                let (path, _validation) = match extract_track_to_temp(
                    ffmpeg,
                    video,
                    track.stream_index,
                    &workspace,
                    self.cancel,
                ) {
                    Ok(ok) => ok,
                    Err(crate::subtitle::extraction::ExtractError::Cancelled) => {
                        return Err(DiscoveryError::Cancelled);
                    }
                    // Track خراب/غیرقابل استخراج = رد همین کاندیدا، نه شکست pass
                    Err(_) => continue,
                };
                let Ok(bytes) = std::fs::read(&path) else {
                    continue;
                };
                let Some(score) = scoring::score_bytes(&bytes, "srt", duration, tagged) else {
                    continue;
                };
                // گیت شواهد فارسی — هم‌معنای فیلتر evidence در scoring::pick
                if score.metrics.persian_chars < MIN_PERSIAN_CHARS
                    || score.metrics.persian_density < MIN_PERSIAN_DENSITY
                {
                    continue;
                }
                let better = best
                    .as_ref()
                    .map(|b| score.score > b.score.score)
                    .unwrap_or(true);
                if better {
                    best = Some(CachedTrack {
                        stream_index: track.stream_index,
                        path,
                        score,
                        label: stream_label(track),
                    });
                }
            }
        }

        let inspected = InspectedVideo {
            duration,
            best_track: best,
        };
        self.inspected.insert(key, inspected.clone());
        Ok(inspected)
    }
}

fn stream_label(stream: &SubtitleStream) -> String {
    format!(
        "#{} {} [{}] {}",
        stream.stream_index,
        stream.codec_name,
        stream.language.clone().unwrap_or_else(|| "?".into()),
        stream.title.clone().unwrap_or_else(|| "—".into())
    )
}

/// هستهٔ کشف بین‌فایلی — برای هر هدفِ واجد شرایط، کاندیداهای هم‌محتوا را
/// (طبق استراتژی) بررسی و بهترین Track فارسیِ بااطمینان را جانمایی می‌کند.
/// خروجی: مرجع‌های کاندید (جانمایی‌شده یا با خطای جانمایی) — بدون تکرار.
pub(crate) fn discover_references(
    state: &AppState,
    library: &[VideoEntry],
    target_paths: &[String],
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(usize, usize, &str),
) -> Result<Vec<DiscoveredReference>, DiscoveryError> {
    let ffmpeg = match crate::commands::media::resolve_tool(state, "ffmpeg") {
        Ok(exe) => exe,
        Err(err) => {
            return Err(DiscoveryError::Failed(format!(
                "ابزار FFmpeg در دسترس نیست: {err}"
            )));
        }
    };
    let mut run = DiscoveryRun::new(cancel);
    let outcome = run.execute(state, &ffmpeg, library, target_paths, on_progress);
    drop(run); // پاک‌سازی workspace روی همهٔ مسیرها
    outcome
}

impl DiscoveryRun<'_> {
    fn execute(
        &mut self,
        state: &AppState,
        ffmpeg: &Path,
        library: &[VideoEntry],
        target_paths: &[String],
        on_progress: &mut dyn FnMut(usize, usize, &str),
    ) -> Result<Vec<DiscoveredReference>, DiscoveryError> {
        let total = target_paths.len();
        let mut references = Vec::new();

        for (done, target_path) in target_paths.iter().enumerate() {
            if self.cancel.load(Ordering::SeqCst) {
                return Err(DiscoveryError::Cancelled);
            }
            let Some(target) = library.iter().find(|e| &e.path == target_path) else {
                continue;
            };
            on_progress(done, total, &target.file_name);
            let Some(strategy) = build_strategy(target) else {
                continue;
            };

            // کاندیداها — صرفاً بر اساس متادیتای اسکن؛ هیچ پروبی هنوز رخ نداده
            let candidates: Vec<&VideoEntry> = match &strategy {
                DiscoveryStrategy::Series { identity, show } => {
                    rank_series_candidates(target, identity, show, library)
                        .into_iter()
                        // سقف pass کشف سریال — فقط همین تعداد بررسی می‌شود
                        .take(SERIES_DISCOVERY_LIMIT)
                        .collect()
                }
                DiscoveryStrategy::Movie { identity } => {
                    rank_movie_candidates(target, identity, library)
                }
            };
            if candidates.is_empty() {
                continue;
            }
            // طول هدف — بدون آن هیچ کاندیدایی قابل‌اعتبارسنجی نیست
            let Some(target_duration) = self.duration_of(state, target)? else {
                continue;
            };
            let tolerance = match &strategy {
                DiscoveryStrategy::Series { .. } => SERIES_DURATION_TOLERANCE,
                DiscoveryStrategy::Movie { .. } => MOVIE_DURATION_TOLERANCE,
            };

            let mut scored: Vec<ScoredCandidate<TrackRef>> = Vec::new();
            for candidate in candidates {
                if self.cancel.load(Ordering::SeqCst) {
                    return Err(DiscoveryError::Cancelled);
                }
                // گیت هویت سریال پیش از هر پروب — کاندیدای هم‌قسمت نیست = رد بی‌هزینه
                if let DiscoveryStrategy::Series { identity, .. } = &strategy {
                    let Some(c_stem) = file_stem_of(candidate) else {
                        continue;
                    };
                    let Some(c_identity) = parse_episode_identity(&c_stem) else {
                        continue;
                    };
                    if c_identity != *identity {
                        continue;
                    }
                }
                let inspected = self.inspect_video(state, ffmpeg, candidate)?;
                if !duration_compatible(Some(target_duration), inspected.duration, tolerance) {
                    continue;
                }
                let Some(track) = &inspected.best_track else {
                    continue;
                };
                scored.push(ScoredCandidate {
                    id: TrackRef {
                        video_path: candidate.path.clone(),
                        stream_index: track.stream_index,
                    },
                    score: track.score.clone(),
                });
            }

            // انتخاب قطعی بین همهٔ Trackهای سازگار — گیت امتیاز/فاصلهٔ scoring::pick
            let scoring::PickOutcome::Best { index, reasons } = scoring::pick(&scored) else {
                continue;
            };
            let track_ref = &scored[index].id;
            let Some(source) = library.iter().find(|e| e.path == track_ref.video_path) else {
                continue;
            };
            let inspected = match cache_key(&source.path).and_then(|k| self.inspected.get(&k)) {
                Some(inspected) => inspected,
                None => continue,
            };
            let Some(track) = &inspected.best_track else {
                continue;
            };

            // جانمایی امن هم‌نام استخراج عادی — بدون هیچ بازنویسی
            let target_video = Path::new(&target.path);
            let mut placement_error: Option<String> = None;
            let placed = match (
                target_video.parent(),
                target_video
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned()),
            ) {
                (Some(dir), Some(stem)) => {
                    let dest = dir.join(format!("{stem}.fa.srt"));
                    match crate::archive::placement::place_subtitle(&track.path, &dest) {
                        Ok(_) => Some(dest),
                        Err(err) => {
                            let message = format!(
                                "زیرنویس کشف‌شده برای {} جانمایی نشد: {err}",
                                target.file_name
                            );
                            crate::logging::warn(
                                "pipeline",
                                &format!("{message} — آیتم به مسیر دانلود می‌رود"),
                            );
                            placement_error = Some(message);
                            None
                        }
                    }
                }
                _ => {
                    placement_error = Some(format!(
                        "مسیر جانمایی برای {} قابل ساخت نیست",
                        target.file_name
                    ));
                    None
                }
            };

            references.push(DiscoveredReference {
                target_path: target.path.clone(),
                source_video_path: source.path.clone(),
                source_video_name: source.file_name.clone(),
                stream_index: track.stream_index,
                placed_path: placed,
                placement_error,
                label: track.label.clone(),
                score: scored[index].score.score,
                match_reasons: match_reasons(
                    &strategy,
                    source,
                    Some(target_duration),
                    inspected.duration,
                    tolerance,
                ),
                score_reasons: reasons,
            });
        }
        Ok(references)
    }
}

/// شواهد هم‌محتوایی به فارسی — همان چیزی که در autoDecision نمایش داده می‌شود.
fn match_reasons(
    strategy: &DiscoveryStrategy,
    source: &VideoEntry,
    target_duration: Option<f64>,
    source_duration: Option<f64>,
    tolerance: f64,
) -> Vec<String> {
    // عدد تفاوت طول عمداً ذکر نمی‌شود (ارقام لاتین در متن RTL به‌هم می‌ریزند)
    // — سازگاری طول خودش یک شواهد بولی است و جزئیات در لاگ باقی می‌ماند.
    let duration_text = if duration_compatible(target_duration, source_duration, tolerance) {
        "طول ویدیوی منبع با هدف سازگار است".to_string()
    } else {
        String::new()
    };
    match strategy {
        DiscoveryStrategy::Series { .. } => vec![
            "ویدیوی منبع هم‌سریال و هم‌قسمت هدف است".into(),
            duration_text,
            format!("منبع: {}", source.file_name),
        ],
        DiscoveryStrategy::Movie { .. } => vec![
            "عنوان فیلم و شمارهٔ جزء منبع با هدف یکی است".into(),
            duration_text,
            format!("منبع: {}", source.file_name),
        ],
    }
    .into_iter()
    .filter(|r| !r.is_empty())
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::provenance::ProvenanceRegistry;
    use crate::state::OpsRegistry;
    use std::sync::Arc;

    fn entry(path: &str, file_name: &str, show: Option<&str>, parent: &str) -> VideoEntry {
        VideoEntry {
            id: path.into(),
            path: path.into(),
            file_name: file_name.into(),
            size_bytes: 0,
            modified_ms: None,
            parent_dir: parent.into(),
            show_name: show.map(Into::into),
            season: None,
            episode: None,
            sibling_subtitles: Vec::new(),
            analysis: None,
        }
    }

    // ------------------------------------------------------------------
    // گیت طول ویدیو
    // ------------------------------------------------------------------

    #[test]
    fn duration_gate_is_fail_closed_and_exact() {
        assert!(duration_compatible(Some(100.0), Some(100.5), 0.015));
        assert!(duration_compatible(Some(100.0), Some(101.4), 0.015));
        assert!(!duration_compatible(Some(100.0), Some(101.6), 0.015));
        assert!(duration_compatible(Some(2700.0), Some(2565.0), 0.05));
        assert!(!duration_compatible(Some(2700.0), Some(2564.0), 0.05));
        // طول نامعلوم = رد — هرگز حدس زده نمی‌شود
        assert!(!duration_compatible(None, Some(100.0), 0.05));
        assert!(!duration_compatible(Some(100.0), None, 0.05));
        assert!(!duration_compatible(None, None, 0.05));
    }

    // ------------------------------------------------------------------
    // استراتژی
    // ------------------------------------------------------------------

    #[test]
    fn strategy_is_series_only_with_full_context() {
        let series = entry(
            r"C:\v\Show.S01E05.mkv",
            "Show.S01E05.mkv",
            Some("Show"),
            r"C:\v",
        );
        assert!(matches!(
            build_strategy(&series),
            Some(DiscoveryStrategy::Series { .. })
        ));
        // هویت قسمت هست ولی نام سریال نیست → مسیر فیلم (عنوان نرمال‌شده)
        let orphan = entry(r"C:\v\S02E05.mkv", "S02E05.mkv", None, r"C:\v");
        assert!(matches!(
            build_strategy(&orphan),
            Some(DiscoveryStrategy::Movie { .. })
        ));
        let movie = entry(
            r"C:\v\Movie.2023.mkv",
            "Movie.2023.mkv",
            Some("lib"),
            r"C:\v",
        );
        assert!(matches!(
            build_strategy(&movie),
            Some(DiscoveryStrategy::Movie { .. })
        ));
        // نام قابل‌اعتماد نیست
        let garbage = entry(r"C:\v\x264.mkv", "x264.mkv", None, r"C:\v");
        assert_eq!(build_strategy(&garbage), None);
    }

    // ------------------------------------------------------------------
    // رتبه‌بندی کاندیداهای سریال — نزدیک‌ترین اول، سقف در مصرف‌کننده
    // ------------------------------------------------------------------

    fn series_lib(dir: &str) -> Vec<VideoEntry> {
        vec![
            entry(
                &format!(r"{dir}\Show.S01E05.1080p.mkv"),
                "Show.S01E05.1080p.mkv",
                Some("Show"),
                dir,
            ),
            entry(
                &format!(r"{dir}\Show.S01E03.mkv"),
                "Show.S01E03.mkv",
                Some("Show"),
                dir,
            ),
            entry(
                &format!(r"{dir}\Show.S01E04.mkv"),
                "Show.S01E04.mkv",
                Some("Show"),
                dir,
            ),
            entry(
                &format!(r"{dir}\Show.S01E06.mkv"),
                "Show.S01E06.mkv",
                Some("Show"),
                dir,
            ),
            entry(
                &format!(r"{dir}\Show.S01E07.mkv"),
                "Show.S01E07.mkv",
                Some("Show"),
                dir,
            ),
            entry(
                &format!(r"{dir}\Show.S02E05.mkv"),
                "Show.S02E05.mkv",
                Some("Show"),
                dir,
            ),
            entry(
                &format!(r"{dir}\Other.S01E05.mkv"),
                "Other.S01E05.mkv",
                Some("Other"),
                dir,
            ),
            entry(
                &format!(r"{dir}\Show.S01E05.720p.mkv"),
                "Show.S01E05.720p.mkv",
                Some("Show"),
                dir,
            ),
        ]
    }

    #[test]
    fn series_candidates_rank_same_episode_first_then_nearby() {
        let dir = r"C:\v";
        let lib = series_lib(dir);
        let target = &lib[0];
        let stem = file_stem_of(target).unwrap();
        let identity = parse_episode_identity(&stem).unwrap();
        let ranked = rank_series_candidates(target, &identity, "Show", &lib);
        let names: Vec<&str> = ranked.iter().map(|e| e.file_name.as_str()).collect();
        // هم‌قسمت (کپی دیگر رلیز) اول، بعد همسایه‌های نزدیک با ترتیب قطعی،
        // بعد قسمت‌های دورتر؛ فصل دیگر و سریال دیگر هرگز وارد نمی‌شوند
        assert_eq!(
            names,
            vec![
                "Show.S01E05.720p.mkv",
                "Show.S01E04.mkv",
                "Show.S01E06.mkv",
                "Show.S01E03.mkv",
                "Show.S01E07.mkv",
            ]
        );
        // سقف بررسی روی مصرف‌کننده اعمال می‌شود — فقط ۳ کاندیدای اول
        let bounded: Vec<_> = ranked.iter().take(SERIES_DISCOVERY_LIMIT).collect();
        assert_eq!(bounded.len(), 3);
        assert!(bounded
            .iter()
            .all(|e| e.file_name != "Show.S01E07.mkv" && e.file_name != "Show.S01E03.mkv"));
    }

    #[test]
    fn series_candidates_exclude_other_folders_and_shows() {
        let lib = vec![
            entry(
                r"C:\v\Show.S01E05.mkv",
                "Show.S01E05.mkv",
                Some("Show"),
                r"C:\v",
            ),
            // همان نام فایل ولی پوشهٔ دیگر
            entry(
                r"C:\other\Show.S01E05.720p.mkv",
                "Show.S01E05.720p.mkv",
                Some("Show"),
                r"C:\other",
            ),
            // سریال دیگر در همان پوشه
            entry(
                r"C:\v\Other.S01E05.mkv",
                "Other.S01E05.mkv",
                Some("Other"),
                r"C:\v",
            ),
            // بدون نام سریال
            entry(
                r"C:\v\Unknown.S01E05.mkv",
                "Unknown.S01E05.mkv",
                None,
                r"C:\v",
            ),
        ];
        let target = &lib[0];
        let identity = parse_episode_identity(&file_stem_of(target).unwrap()).unwrap();
        let ranked = rank_series_candidates(target, &identity, "Show", &lib);
        assert!(
            ranked.is_empty(),
            "{:?}",
            ranked.iter().map(|e| &e.file_name).collect::<Vec<_>>()
        );
    }

    // ------------------------------------------------------------------
    // رتبه‌بندی کاندیداهای فیلم — عنوان نرمال‌شده + جزء؛ بدون سقف
    // ------------------------------------------------------------------

    #[test]
    fn movie_candidates_match_title_and_part_exactly() {
        let dir = r"C:\m";
        let lib = vec![
            entry(
                &format!(r"{dir}\Movie.A.2023.1080p.mkv"),
                "Movie.A.2023.1080p.mkv",
                Some("lib"),
                dir,
            ),
            entry(
                &format!(r"{dir}\Movie.A.2023.720p.WEB-DL.mkv"),
                "Movie.A.2023.720p.WEB-DL.mkv",
                Some("lib"),
                dir,
            ),
            entry(
                &format!(r"{dir}\Movie.A.2023.Extended.2160p.mkv"),
                "Movie.A.2023.Extended.2160p.mkv",
                Some("lib"),
                dir,
            ),
            // فیلم متفاوت
            entry(
                &format!(r"{dir}\Movie.B.2023.1080p.mkv"),
                "Movie.B.2023.1080p.mkv",
                Some("lib"),
                dir,
            ),
            // سال متفاوت
            entry(
                &format!(r"{dir}\Movie.A.2019.1080p.mkv"),
                "Movie.A.2019.1080p.mkv",
                Some("lib"),
                dir,
            ),
            // فایل سریال — هرگز کاندیدای فیلم نیست
            entry(
                &format!(r"{dir}\Movie.A.S01E01.mkv"),
                "Movie.A.S01E01.mkv",
                Some("lib"),
                dir,
            ),
        ];
        let target = &lib[0];
        let identity = parse_movie_identity(&file_stem_of(target).unwrap()).unwrap();
        let ranked = rank_movie_candidates(target, &identity, &lib);
        let names: Vec<&str> = ranked.iter().map(|e| e.file_name.as_str()).collect();
        // جامع: همهٔ هم‌عنوان‌ها بدون هیچ سقف عددی؛ ترتیب قطعی tier → نام
        assert_eq!(names.len(), 2, "{names:?}");
        assert!(names.contains(&"Movie.A.2023.720p.WEB-DL.mkv"));
        assert!(names.contains(&"Movie.A.2023.Extended.2160p.mkv"));
    }

    #[test]
    fn movie_candidates_respect_part_markers() {
        let dir = r"C:\m";
        let lib = vec![
            entry(
                &format!(r"{dir}\Movie.Part.1.2023.mkv"),
                "Movie.Part.1.2023.mkv",
                Some("lib"),
                dir,
            ),
            entry(
                &format!(r"{dir}\Movie.Part.1.2023.720p.mkv"),
                "Movie.Part.1.2023.720p.mkv",
                Some("lib"),
                dir,
            ),
            entry(
                &format!(r"{dir}\Movie.Part.2.2023.1080p.mkv"),
                "Movie.Part.2.2023.1080p.mkv",
                Some("lib"),
                dir,
            ),
            entry(
                &format!(r"{dir}\Movie.2023.1080p.mkv"),
                "Movie.2023.1080p.mkv",
                Some("lib"),
                dir,
            ),
        ];
        let target = &lib[0];
        let identity = parse_movie_identity(&file_stem_of(target).unwrap()).unwrap();
        assert_eq!(identity.part, Some(1));
        let ranked = rank_movie_candidates(target, &identity, &lib);
        let names: Vec<&str> = ranked.iter().map(|e| e.file_name.as_str()).collect();
        // جزء ۲ و بی‌جزء هرگز برای جزء ۱ کاندیدا نیستند
        assert_eq!(names, vec!["Movie.Part.1.2023.720p.mkv"]);
    }

    // ------------------------------------------------------------------
    // لغو و ابطال کش
    // ------------------------------------------------------------------

    fn state_with_dummy_ffmpeg() -> AppState {
        let mut settings = crate::settings::Settings::default();
        // فقط وجود مسیر مهم است — پیش از هر پروبی لغو بررسی می‌شود.
        settings.tool_paths.ffmpeg = Some(
            std::env::current_exe()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
        );
        AppState {
            settings: std::sync::Mutex::new(settings),
            library: std::sync::Mutex::new(Vec::new()),
            last_scan: std::sync::Mutex::new(None),
            ops: Arc::new(std::sync::Mutex::new(OpsRegistry::default())),
            archive_provenance: std::sync::Mutex::new(ProvenanceRegistry::default()),
            pipeline: std::sync::Mutex::new(None),
            hardsub: std::sync::Mutex::new(None),
            hardsub_encoder_cache: std::sync::Mutex::new(None),
            setup_cancel: Arc::new(AtomicBool::new(false)),
            sync_attempts: std::sync::Mutex::new(HashMap::new()),
            watch_status: Arc::new(std::sync::Mutex::new(crate::watch::WatchStatus::default())),
            watch_handle: std::sync::Mutex::new(None),
        }
    }

    #[test]
    fn cancellation_stops_discovery_before_any_probe() {
        let state = state_with_dummy_ffmpeg();
        let cancel = AtomicBool::new(true);
        let mut progress = |_: usize, _: usize, _: &str| {
            panic!("پس از لغو هیچ پیشرفتی نباید گزارش شود");
        };
        let result = discover_references(
            &state,
            &[],
            &[r"C:\v\Show.S01E05.mkv".to_string()],
            &cancel,
            &mut progress,
        );
        assert!(matches!(result, Err(DiscoveryError::Cancelled)));
    }

    #[test]
    fn cache_key_changes_when_video_changes() {
        let path = std::env::temp_dir().join(format!(
            "subsync-cache-key-{}-{}.mkv",
            std::process::id(),
            crate::subtitle::extraction::unique_probe_token()
        ));
        std::fs::write(&path, b"a").unwrap();
        let p = path.to_string_lossy().into_owned();
        let first = cache_key(&p).unwrap();
        std::fs::write(&path, b"longer-content").unwrap();
        let second = cache_key(&p).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_ne!(first, second, "تغییر حجم/زمان فایل باید کش را باطل کند");
    }
}
