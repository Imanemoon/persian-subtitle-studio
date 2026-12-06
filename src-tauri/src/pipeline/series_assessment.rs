//! ارزیابی سری‌سطح زیرنویس داخلی — نمونه‌گیری محدود و محافظه‌کارانه.
//!
//! هدف: وقتی چند قسمت اول یک سریال هیچ زیرنویس داخلی فارسی قابل‌استفاده‌ای
//! ندارند، تحلیل/استخراج تکراری برای بقیهٔ قسمت‌ها انجام نشود و کار مستقیم به
//! جست‌وجوی آنلاین برسد. این ماژول هیچ تصمیمی دربارهٔ «نبود قطعی در کل سریال»
//! نمی‌گیرد مگر شواهد نمونه یکدست باشد؛ هر ابهام یا خطای probe = ادامهٔ رفتار
//! قبلی (تحلیل همهٔ قسمت‌ها).
//!
//! قواعد:
//! - فقط سریال (هویت قسمت + نام سریال)؛ فیلم‌ها هرگز وارد این مسیر نمی‌شوند.
//! - نمونه محدود است (`SERIES_SAMPLE_SIZE`) و از قسمت‌های ابتدایی انتخاب می‌شود.
//! - یافتهٔ فارسی در هر قسمت نمونه حفظ می‌شود؛ هرگز دور ریخته نمی‌شود.
//! - تحلیل‌ها/پروب‌ها در طول run یک‌بار انجام می‌شوند (کش در engine).

use std::collections::BTreeMap;

use crate::models::{AnalysisStatus, SubtitleKind, VideoEntry};
use crate::scanner::naming::parse_episode_identity;

/// حداقل تعداد قسمت برای فعال‌شدن نمونه‌گیری — کمتر از این، صرفه‌جویی معنا ندارد.
pub(crate) const SERIES_SAMPLE_MIN_EPISODES: usize = 4;

/// سقف نمونه‌گیری از هر سری — کوچک و قابل‌پیش‌بینی.
pub(crate) const SERIES_SAMPLE_SIZE: usize = 3;

/// کلید یک گروه سریال — همان پوشه + نام سریال + فصل.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct SeriesCohortKey {
    pub parent_key: String,
    pub show: String,
    pub season: u32,
}

/// نتیجهٔ بررسی یک قسمت نمونه.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SampleVerdict {
    /// زیرنویس داخلی فارسی قابل‌استفاده دارد (tag یا تأیید محتوا).
    Usable,
    /// قطعاً زیرنویس داخلی فارسی قابل‌استفاده ندارد.
    NoUsable,
    /// متادیتا می‌گوید Track متنی هست ولی tag فارسی ندارد — probe محتوا لازم است.
    NeedsContentProbe,
    /// تحلیل/probe ناموفق یا ناقص — هیچ نتیجه‌گیری‌ای مجاز نیست.
    Inconclusive,
}

/// تصمیم نهایی برای یک گروه سریال.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SeriesSampleDecision {
    /// همهٔ نمونه‌ها قطعاً بدون زیرنویس داخلی فارسی قابل‌استفاده‌اند.
    NoUsableEmbedded { sampled: usize },
    /// حداقل یک نمونه زیرنویس داخلی فارسی قابل‌استفاده دارد.
    HasUsableEmbedded { sampled: usize },
    /// شواهد کافی نیست — رفتار قبلی (تحلیل همه) ادامه می‌یابد.
    Inconclusive { sampled: usize },
}

/// برنامهٔ یک گروه سریال: نمونه‌ها و بقیهٔ قسمت‌ها.
#[derive(Debug, Clone)]
pub(crate) struct SeriesCohortPlan {
    pub key: SeriesCohortKey,
    pub sample: Vec<VideoEntry>,
    pub rest: Vec<VideoEntry>,
}

/// گروه‌بندی و انتخاب نمونه — فقط گروه‌های واجد شرایط (سریال با حداقل
/// `SERIES_SAMPLE_MIN_EPISODES` قسمت) برگردانده می‌شوند.
pub(crate) fn plan_cohorts(entries: &[VideoEntry]) -> Vec<SeriesCohortPlan> {
    let mut groups: BTreeMap<SeriesCohortKey, Vec<VideoEntry>> = BTreeMap::new();
    for entry in entries {
        let Some(key) = cohort_key(entry) else {
            continue;
        };
        groups.entry(key).or_default().push(entry.clone());
    }

    groups
        .into_iter()
        .filter_map(|(key, mut members)| {
            if members.len() < SERIES_SAMPLE_MIN_EPISODES {
                return None;
            }
            members.sort_by(|a, b| {
                episode_of(a)
                    .cmp(&episode_of(b))
                    .then_with(|| a.file_name.to_lowercase().cmp(&b.file_name.to_lowercase()))
            });
            // نمونهٔ محدود اما متنوع: قسمت اول، میانه و آخر — تا یک Track
            // معتبر در قسمت‌های بعدی هم شانس دیده‌شدن داشته باشد.
            let sample_indices = sample_indices(members.len());
            let mut sample = Vec::with_capacity(sample_indices.len());
            let mut rest = Vec::with_capacity(members.len() - sample_indices.len());
            for (index, member) in members.into_iter().enumerate() {
                if sample_indices.contains(&index) {
                    sample.push(member);
                } else {
                    rest.push(member);
                }
            }
            Some(SeriesCohortPlan { key, sample, rest })
        })
        .collect()
}

/// ایندکس‌های نمونه: اول، میانه، آخر — بدون تکرار و محدود به سقف.
fn sample_indices(len: usize) -> Vec<usize> {
    if len == 0 {
        return Vec::new();
    }
    let mut indices = vec![0];
    if len > 2 {
        indices.push(len / 2);
    }
    if len > 1 {
        indices.push(len - 1);
    }
    indices.sort_unstable();
    indices.dedup();
    indices.truncate(SERIES_SAMPLE_SIZE);
    indices
}

/// کلید گروه سریال — `None` یعنی این ویدیو سریال قابل‌اعتماد نیست.
pub(crate) fn cohort_key(entry: &VideoEntry) -> Option<SeriesCohortKey> {
    let stem = std::path::Path::new(&entry.file_name)
        .file_stem()?
        .to_string_lossy();
    let identity = parse_episode_identity(&stem)?;
    let show = entry
        .show_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let season = entry.season.unwrap_or_else(|| identity_season(&identity));
    Some(SeriesCohortKey {
        parent_key: crate::subsource::plan::path_key(&entry.parent_dir),
        show: show.to_lowercase(),
        season,
    })
}

fn identity_season(identity: &crate::scanner::naming::EpisodeIdentity) -> u32 {
    match identity {
        crate::scanner::naming::EpisodeIdentity::Single { season, .. }
        | crate::scanner::naming::EpisodeIdentity::Range { season, .. }
        | crate::scanner::naming::EpisodeIdentity::Sequence { season, .. } => *season,
    }
}

fn episode_of(entry: &VideoEntry) -> u32 {
    if let Some(episode) = entry.episode {
        return episode;
    }
    let Some(stem) = std::path::Path::new(&entry.file_name)
        .file_stem()
        .map(|s| s.to_string_lossy())
    else {
        return 0;
    };
    match parse_episode_identity(&stem) {
        Some(crate::scanner::naming::EpisodeIdentity::Single { episode, .. }) => episode,
        Some(crate::scanner::naming::EpisodeIdentity::Range { episode_start, .. }) => episode_start,
        Some(crate::scanner::naming::EpisodeIdentity::Sequence { episodes, .. }) => {
            episodes.first().copied().unwrap_or(0)
        }
        None => 0,
    }
}

/// طبقه‌بندی نتیجهٔ تحلیل متادیتا — بدون هیچ probe محتوا.
pub(crate) fn metadata_verdict(entry: &VideoEntry) -> SampleVerdict {
    let Some(analysis) = entry.analysis.as_ref() else {
        return SampleVerdict::Inconclusive;
    };
    match analysis.status {
        AnalysisStatus::PersianTextTrackFound
        | AnalysisStatus::NeedsTrackSelection
        | AnalysisStatus::Extracted => SampleVerdict::Usable,
        AnalysisStatus::NoEmbeddedSubtitle | AnalysisStatus::ImageSubtitleFound => {
            SampleVerdict::NoUsable
        }
        AnalysisStatus::NoPersianTrack => {
            let has_text = analysis
                .streams
                .iter()
                .any(|stream| stream.kind == SubtitleKind::Text);
            if has_text {
                SampleVerdict::NeedsContentProbe
            } else {
                SampleVerdict::NoUsable
            }
        }
        AnalysisStatus::NotAnalyzed
        | AnalysisStatus::Analyzing
        | AnalysisStatus::Extracting
        | AnalysisStatus::InvalidSubtitle
        | AnalysisStatus::Failed => SampleVerdict::Inconclusive,
    }
}

/// امضای چیدمان Trackهای متنی — برای تشخیص قسمت‌هایی که ساختار زیرنویسشان
/// با نمونه فرق دارد. قسمت با چیدمان متفاوت هرگز بر اساس نمونه رد نمی‌شود.
pub(crate) fn layout_signature(entry: &VideoEntry) -> Vec<String> {
    let mut signature: Vec<String> = entry
        .analysis
        .as_ref()
        .map(|analysis| {
            analysis
                .streams
                .iter()
                .filter(|stream| stream.kind == SubtitleKind::Text)
                .map(|stream| {
                    format!(
                        "{}|{}|{}",
                        stream.codec_name,
                        stream.language.as_deref().unwrap_or(""),
                        stream.title.as_deref().unwrap_or("")
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    signature.sort();
    signature
}

/// تصمیم گروه بر اساس نتیجهٔ همهٔ نمونه‌ها.
///
/// - هر نمونهٔ Usable → HasUsableEmbedded (تحلیل همه ادامه می‌یابد).
/// - هر نمونهٔ Inconclusive/NeedsContentProbe → Inconclusive (محافظه‌کارانه).
/// - همهٔ نمونه‌ها NoUsable → NoUsableEmbedded.
pub(crate) fn decide(verdicts: &[SampleVerdict]) -> SeriesSampleDecision {
    let sampled = verdicts.len();
    if verdicts.is_empty() {
        return SeriesSampleDecision::Inconclusive { sampled: 0 };
    }
    if verdicts.contains(&SampleVerdict::Usable) {
        return SeriesSampleDecision::HasUsableEmbedded { sampled };
    }
    if verdicts.iter().any(|v| {
        matches!(
            v,
            SampleVerdict::Inconclusive | SampleVerdict::NeedsContentProbe
        )
    }) {
        return SeriesSampleDecision::Inconclusive { sampled };
    }
    SeriesSampleDecision::NoUsableEmbedded { sampled }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{SubtitleStream, VideoAnalysis};
    use crate::scanner::naming::EpisodeIdentity;

    fn entry(path: &str, name: &str, show: &str, season: u32, episode: u32) -> VideoEntry {
        VideoEntry {
            id: path.into(),
            path: path.into(),
            file_name: name.into(),
            size_bytes: 0,
            modified_ms: None,
            parent_dir: path.rsplit_once('\\').map(|(d, _)| d).unwrap_or("").into(),
            show_name: Some(show.into()),
            season: Some(season),
            episode: Some(episode),
            sibling_subtitles: Vec::new(),
            analysis: None,
        }
    }

    fn analysis(status: AnalysisStatus, text_streams: usize) -> VideoAnalysis {
        VideoAnalysis {
            status,
            analyzed_at_ms: 0,
            streams: (0..text_streams)
                .map(|i| SubtitleStream {
                    stream_index: i as u32 + 2,
                    codec_name: "subrip".into(),
                    kind: SubtitleKind::Text,
                    language: Some("eng".into()),
                    language_ietf: None,
                    title: None,
                    default_disposition: false,
                    forced_disposition: false,
                    persian_candidate: false,
                    persian_confirmed: false,
                })
                .collect(),
            message: None,
            last_extraction: None,
            reviews: Vec::new(),
        }
    }

    #[test]
    fn plans_only_series_cohorts_and_bounds_the_sample() {
        let mut lib = Vec::new();
        for ep in 1..=13 {
            lib.push(entry(
                &format!(r"D:\Anime\Odd Taxi\{ep:02}. Odd Taxi.mkv"),
                &format!("{ep:02}. Odd Taxi.mkv"),
                "Odd Taxi",
                1,
                ep,
            ));
        }
        // فیلم در همان پوشه — هرگز وارد گروه نمی‌شود.
        lib.push(entry(
            r"D:\Anime\Odd Taxi\Odd Taxi The Movie.mkv",
            "Odd Taxi The Movie.mkv",
            "Odd Taxi",
            1,
            0,
        ));

        let plans = plan_cohorts(&lib);
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].sample.len(), SERIES_SAMPLE_SIZE);
        assert_eq!(plans[0].rest.len(), 10);
        // نمونه: قسمت اول، میانه و آخر — تا Track معتبر قسمت‌های بعدی هم دیده شود.
        assert_eq!(plans[0].sample[0].episode, Some(1));
        assert_eq!(plans[0].sample[1].episode, Some(7));
        assert_eq!(plans[0].sample[2].episode, Some(13));
    }

    #[test]
    fn small_cohorts_and_movies_are_not_planned() {
        let lib = vec![
            entry(r"D:\m\Movie.2023.mkv", "Movie.2023.mkv", "Movies", 1, 0),
            entry(r"D:\s\Show.S01E01.mkv", "Show.S01E01.mkv", "Show", 1, 1),
            entry(r"D:\s\Show.S01E02.mkv", "Show.S01E02.mkv", "Show", 1, 2),
        ];
        assert!(plan_cohorts(&lib).is_empty());
    }

    #[test]
    fn metadata_verdict_is_conservative() {
        let mut e = entry(r"D:\s\Show.S01E01.mkv", "Show.S01E01.mkv", "Show", 1, 1);
        assert_eq!(metadata_verdict(&e), SampleVerdict::Inconclusive);

        e.analysis = Some(analysis(AnalysisStatus::NoEmbeddedSubtitle, 0));
        assert_eq!(metadata_verdict(&e), SampleVerdict::NoUsable);

        e.analysis = Some(analysis(AnalysisStatus::ImageSubtitleFound, 0));
        assert_eq!(metadata_verdict(&e), SampleVerdict::NoUsable);

        // Track متنی بدون tag فارسی → probe محتوا لازم است، نه «نبود».
        e.analysis = Some(analysis(AnalysisStatus::NoPersianTrack, 2));
        assert_eq!(metadata_verdict(&e), SampleVerdict::NeedsContentProbe);

        // NoPersianTrack بدون Track متنی = قطعاً بدون زیرنویس متنی.
        e.analysis = Some(analysis(AnalysisStatus::NoPersianTrack, 0));
        assert_eq!(metadata_verdict(&e), SampleVerdict::NoUsable);

        e.analysis = Some(analysis(AnalysisStatus::PersianTextTrackFound, 1));
        assert_eq!(metadata_verdict(&e), SampleVerdict::Usable);
    }

    /// نام‌های واقعی ۱۳ قسمت Odd Taxi — همان الگویی که در تست واقعی اجرا شد.
    #[test]
    fn odd_taxi_13_real_episodes_sample_first_middle_last() {
        let names = [
            "01. Odd Taxi [@Anime_Hub_Network].mkv",
            "02. Odd Taxi [@Anime_Hub_Network].mkv",
            "03. Odd Taxi [@Anime_Hub_Network].mkv",
            "04. Odd Taxi [@Anime_Hub_Network].mkv",
            "05. Odd Taxi [@Anime_Hub_Network].mkv",
            "06. Odd Taxi [@Anime_Hub_Network].mkv",
            "07. Odd Taxi [@Anime_Hub_Network].mkv",
            "08. Odd Taxi [@Anime_Hub_Network].mkv",
            "09. Odd Taxi [@Anime_Hub_Network].mkv",
            "10. Odd Taxi [@Anime_Hub_Network].mkv",
            "11. Odd Taxi [@Anime_Hub_Network].mkv",
            "12. Odd Taxi [@Anime_Hub_Network].mkv",
            "13. Odd Taxi [@Anime_Hub_Network].mkv",
        ];
        let mut lib = Vec::new();
        for (index, name) in names.iter().enumerate() {
            let mut e = entry(
                &format!(r"D:\Archive Shows\Anime\Odd Taxi\{name}"),
                name,
                "Odd Taxi",
                1,
                index as u32 + 1,
            );
            // واقعیت لاگ کاربر: ۲ Track متنی، بدون شواهد فارسی.
            e.analysis = Some(analysis(AnalysisStatus::NoPersianTrack, 2));
            lib.push(e);
        }
        let plans = plan_cohorts(&lib);
        assert_eq!(plans.len(), 1);
        let episodes: Vec<Option<u32>> = plans[0].sample.iter().map(|e| e.episode).collect();
        assert_eq!(episodes, vec![Some(1), Some(7), Some(13)]);
        assert_eq!(plans[0].rest.len(), 10);
        let verdicts: Vec<SampleVerdict> = plans[0].sample.iter().map(metadata_verdict).collect();
        assert!(verdicts
            .iter()
            .all(|v| *v == SampleVerdict::NeedsContentProbe));
        assert_eq!(
            decide(&[
                SampleVerdict::NoUsable,
                SampleVerdict::NoUsable,
                SampleVerdict::NoUsable
            ]),
            SeriesSampleDecision::NoUsableEmbedded { sampled: 3 }
        );
    }

    #[test]
    fn layout_signature_detects_different_subtitle_layouts() {
        let mut a = entry(r"D:\s\Show.S01E01.mkv", "Show.S01E01.mkv", "Show", 1, 1);
        a.analysis = Some(analysis(AnalysisStatus::NoPersianTrack, 2));
        let mut b = entry(r"D:\s\Show.S01E02.mkv", "Show.S01E02.mkv", "Show", 1, 2);
        b.analysis = Some(analysis(AnalysisStatus::NoPersianTrack, 2));
        let mut c = entry(r"D:\s\Show.S01E03.mkv", "Show.S01E03.mkv", "Show", 1, 3);
        c.analysis = Some(analysis(AnalysisStatus::NoPersianTrack, 1));
        assert_eq!(layout_signature(&a), layout_signature(&b));
        assert_ne!(layout_signature(&a), layout_signature(&c));
    }

    #[test]
    fn decision_requires_unanimous_no_usable_evidence() {
        assert_eq!(
            decide(&[
                SampleVerdict::NoUsable,
                SampleVerdict::NoUsable,
                SampleVerdict::NoUsable
            ]),
            SeriesSampleDecision::NoUsableEmbedded { sampled: 3 }
        );
        assert_eq!(
            decide(&[
                SampleVerdict::NoUsable,
                SampleVerdict::Usable,
                SampleVerdict::NoUsable
            ]),
            SeriesSampleDecision::HasUsableEmbedded { sampled: 3 }
        );
        assert_eq!(
            decide(&[
                SampleVerdict::NoUsable,
                SampleVerdict::Inconclusive,
                SampleVerdict::NoUsable
            ]),
            SeriesSampleDecision::Inconclusive { sampled: 3 }
        );
        assert_eq!(
            decide(&[
                SampleVerdict::NoUsable,
                SampleVerdict::NeedsContentProbe,
                SampleVerdict::NoUsable
            ]),
            SeriesSampleDecision::Inconclusive { sampled: 3 }
        );
    }

    #[test]
    fn odd_taxi_names_form_one_cohort() {
        let e = entry(
            r"D:\Archive Shows\Anime\Odd Taxi\01. Odd Taxi [@Anime_Hub_Network].mkv",
            "01. Odd Taxi [@Anime_Hub_Network].mkv",
            "Odd Taxi",
            1,
            1,
        );
        let key = cohort_key(&e).expect("هویت قسمت باید شناسایی شود");
        assert_eq!(key.show, "odd taxi");
        assert_eq!(key.season, 1);
        // همان نام با شمارهٔ دیگر — همان کلید.
        let e2 = entry(
            r"D:\Archive Shows\Anime\Odd Taxi\02. Odd Taxi [@Anime_Hub_Network].mkv",
            "02. Odd Taxi [@Anime_Hub_Network].mkv",
            "Odd Taxi",
            1,
            2,
        );
        assert_eq!(cohort_key(&e2), Some(key));
        // identity واقعاً Single است (نه فیلم).
        let stem = std::path::Path::new(&e.file_name)
            .file_stem()
            .unwrap()
            .to_string_lossy();
        assert!(matches!(
            parse_episode_identity(&stem),
            Some(EpisodeIdentity::Single { .. })
        ));
    }
}
