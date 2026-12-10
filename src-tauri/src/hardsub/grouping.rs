//! گروه‌بندی محافظه‌کارانهٔ ویدیوها برای استفادهٔ ایمن از تصمیم سطح گروه در
//! تشخیص هاردساب.
//!
//! تصمیم گروهی فقط وقتی مجاز است که هویت گروه با شواهد چندگانه تأیید شود:
//! - نام سریال و فصل از Scanner،
//! - امضای فنیِ نام فایل (حداقل سه دستهٔ مستقل: کیفیت/منبع/کدک/گروه انتشار)،
//! - و اثر انگشت واقعی ویدیو از FFprobe (عرض، ارتفاع، کدک).
//!
//! شباهت صرفِ نام فایل یا انتخاب هم‌زمان هرگز کافی نیست. اگر هر بخشی مبهم
//! باشد `None` برمی‌گردد و تشخیص برای آن ویدیو به‌صورت مستقل انجام می‌شود.

use std::collections::BTreeSet;

use crate::media::ffprobe::VideoFingerprint;

/// کلید گروه — رشتهٔ پایدار و قابل نمایش در لاگ (نه مسیر فایل).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GroupKey(String);

impl GroupKey {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// ساخت کلید گروه از هویت سریال/فصل، نام فایل و اثر انگشت ویدیو.
pub fn group_key(
    show_name: Option<&str>,
    season: Option<u32>,
    file_name: &str,
    fingerprint: &VideoFingerprint,
) -> Option<GroupKey> {
    let show = show_name?.trim();
    let season = season?;
    if show.is_empty() {
        return None;
    }
    let signature = release_signature(file_name)?;
    let show_slug: String = show
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect();
    if show_slug.is_empty() {
        return None;
    }
    Some(GroupKey(format!(
        "{show_slug}|s{season:02}|{signature}|{}x{}|{}",
        fingerprint.width,
        fingerprint.height,
        fingerprint.codec.to_lowercase()
    )))
}

/// امضای فنی نام فایل — فقط دسته‌های قطعی و مستقل.
///
/// برای جلوگیری از گروه‌بندی خوش‌بینانه، حداقل **سه** دسته لازم است؛
/// دسته‌های احتمالی: quality, source, codec, release-group.
pub fn release_signature(file_name: &str) -> Option<String> {
    let stem = file_name
        .rsplit_once('.')
        .map(|(stem, _)| stem)
        .unwrap_or(file_name);
    let lower = stem.to_lowercase();
    let tokens: Vec<&str> = lower
        .split(['.', '_', ' ', '[', ']'])
        .filter(|t| !t.is_empty())
        .collect();

    let mut quality = None;
    let mut source = None;
    let mut codec = None;
    let mut release_group = None;

    for token in &tokens {
        if quality.is_none() && is_quality(token) {
            quality = Some(normalize_quality(token));
            continue;
        }
        if source.is_none() && is_source(token) {
            source = Some(normalize_source(token));
            continue;
        }
        if codec.is_none() && is_codec(token) {
            codec = Some(normalize_codec(token));
            continue;
        }
    }

    // گروه انتشار معمولاً آخرین بخش پس از خط تیره است؛ فقط وقتی که
    // خودِ آخرین توکن یک برچسب فنی نباشد و بخش پس از خط تیره شبیه گروه باشد.
    // (خط تیرهٔ داخلی WEB-DL/Blu-Ray نباید «DL» را گروه جا بزند.)
    if let Some(last) = tokens.last() {
        if let Some((prefix, tail)) = last.rsplit_once('-') {
            let prefix = prefix.trim();
            let candidate = tail.trim().to_lowercase();
            if !is_quality(prefix) && !is_source(prefix) && is_release_group(&candidate) {
                release_group = Some(candidate);
            }
        }
    }

    let mut categories = BTreeSet::new();
    if quality.is_some() {
        categories.insert("quality");
    }
    if source.is_some() {
        categories.insert("source");
    }
    if codec.is_some() {
        categories.insert("codec");
    }
    if release_group.is_some() {
        categories.insert("group");
    }
    // بدون برچسب گروه انتشار، تصمیم گروهی مجاز نیست؛ حتی اگر کیفیت/منبع/کدک
    // یکسان باشند، ممکن است دو رلیز مستقل با هاردساب متفاوت باشند.
    release_group.as_ref()?;
    // حداقل سه دستهٔ مستقل؛ دو دسته (مثلاً 1080p.WEB-DL) بیش از حد شبیه
    // نام‌های تصادفی است و اجازهٔ انتشار گروهی نمی‌دهد.
    if categories.len() < 3 {
        return None;
    }

    let mut parts = Vec::new();
    if let Some(q) = quality {
        parts.push(format!("q={q}"));
    }
    if let Some(s) = source {
        parts.push(format!("src={s}"));
    }
    if let Some(c) = codec {
        parts.push(format!("codec={c}"));
    }
    if let Some(g) = release_group {
        parts.push(format!("grp={g}"));
    }
    Some(parts.join(";"))
}

fn is_quality(token: &str) -> bool {
    matches!(
        token,
        "2160p" | "1080p" | "720p" | "480p" | "4k" | "uhd" | "8k"
    )
}

fn normalize_quality(token: &str) -> String {
    match token {
        "4k" | "uhd" => "2160p".into(),
        other => other.into(),
    }
}

fn is_source(token: &str) -> bool {
    matches!(
        token,
        "web"
            | "webdl"
            | "web-dl"
            | "webrip"
            | "web-rip"
            | "bluray"
            | "blu-ray"
            | "brrip"
            | "bdrip"
            | "hdtv"
            | "dvdrip"
            | "remux"
    )
}

fn normalize_source(token: &str) -> String {
    match token {
        "web" | "webdl" | "web-dl" => "webdl".into(),
        "webrip" | "web-rip" => "webrip".into(),
        "bluray" | "blu-ray" => "bluray".into(),
        other => other.into(),
    }
}

fn is_codec(token: &str) -> bool {
    matches!(
        token,
        "x264" | "x265" | "h264" | "h265" | "h.264" | "h.265" | "hevc" | "av1" | "vp9"
    )
}

fn normalize_codec(token: &str) -> String {
    match token {
        "h.264" => "h264".into(),
        "h.265" => "h265".into(),
        other => other.into(),
    }
}

fn is_release_group(candidate: &str) -> bool {
    let len = candidate.chars().count();
    if !(2..=32).contains(&len) {
        return false;
    }
    if candidate.starts_with("http") || candidate.contains('/') {
        return false;
    }
    // برچسب‌های فنی/زبان/قسمت را گروه انتشار حساب نمی‌کنیم.
    if is_quality(candidate)
        || is_source(candidate)
        || is_codec(candidate)
        || matches!(candidate, "fa" | "farsi" | "persian" | "eng" | "english")
    {
        return false;
    }
    candidate
        .chars()
        .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
}

/// شمارش شواهد هر گروه برای تصمیم سطح گروه.
///
/// قاعده: پس از **دو** تأیید مستقل OCR در یک گروه و تا وقتی هیچ نتیجهٔ
/// غیرمثبت/خطایی در همان گروه ثبت نشده باشد، آیتم‌های بعدی می‌توانند از
/// تصمیم گروهی استفاده کنند. هر شاهد متناقض گروه را برای همیشه از تصمیم
/// گروهی خارج می‌کند (fallback به تشخیص مستقل).
#[derive(Debug, Default)]
pub struct GroupDecisionTracker {
    stats: std::collections::HashMap<String, (u32, bool)>,
}

impl GroupDecisionTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record_confirmed(&mut self, key: &GroupKey) {
        let entry = self
            .stats
            .entry(key.as_str().to_string())
            .or_insert((0, false));
        entry.0 += 1;
    }

    pub fn record_non_confirmed(&mut self, key: &GroupKey) {
        let entry = self
            .stats
            .entry(key.as_str().to_string())
            .or_insert((0, false));
        entry.1 = true;
    }

    /// آیا این گروه به آستانهٔ تصمیم گروهی رسیده و متناقض نشده است؟
    pub fn can_use_group(&self, key: &GroupKey) -> bool {
        self.stats
            .get(key.as_str())
            .map(|(confirmed, disqualified)| *confirmed >= 2 && !*disqualified)
            .unwrap_or(false)
    }

    #[cfg(test)]
    pub fn confirmed_count(&self, key: &GroupKey) -> u32 {
        self.stats
            .get(key.as_str())
            .map(|(confirmed, _)| *confirmed)
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fp(width: u32, height: u32, codec: &str) -> VideoFingerprint {
        VideoFingerprint {
            width,
            height,
            codec: codec.into(),
        }
    }

    #[test]
    fn builds_key_for_same_release_across_episodes() {
        let a = group_key(
            Some("The Last of Us"),
            Some(1),
            "The.Last.of.Us.S01E01.1080p.WEB-DL.x264-GalaxyRG.mkv",
            &fp(1920, 1080, "h264"),
        )
        .expect("key");
        let b = group_key(
            Some("The Last of Us"),
            Some(1),
            "The.Last.of.Us.S01E02.1080p.WEB-DL.x264-GalaxyRG.mkv",
            &fp(1920, 1080, "h264"),
        )
        .expect("key");
        assert_eq!(a, b);
        assert!(a.as_str().contains("galaxyrg"));
    }

    #[test]
    fn separates_seasons_sources_resolutions_and_groups() {
        let base = group_key(
            Some("Show"),
            Some(1),
            "Show.S01E01.1080p.WEB-DL.x264-GalaxyRG.mkv",
            &fp(1920, 1080, "h264"),
        )
        .unwrap();
        for other in [
            group_key(
                Some("Show"),
                Some(2),
                "Show.S02E01.1080p.WEB-DL.x264-GalaxyRG.mkv",
                &fp(1920, 1080, "h264"),
            ),
            group_key(
                Some("Show"),
                Some(1),
                "Show.S01E01.720p.WEB-DL.x264-GalaxyRG.mkv",
                &fp(1280, 720, "h264"),
            ),
            group_key(
                Some("Show"),
                Some(1),
                "Show.S01E01.1080p.BluRay.x264-GalaxyRG.mkv",
                &fp(1920, 1080, "h264"),
            ),
            group_key(
                Some("Show"),
                Some(1),
                "Show.S01E01.1080p.WEB-DL.x264-OtherGroup.mkv",
                &fp(1920, 1080, "h264"),
            ),
            group_key(
                Some("Show"),
                Some(1),
                "Show.S01E01.1080p.WEB-DL.x264-GalaxyRG.mkv",
                &fp(1920, 1080, "hevc"),
            ),
        ] {
            assert_ne!(Some(base.clone()), other);
        }
    }

    #[test]
    fn refuses_weak_or_ambiguous_identity() {
        let ff = fp(1920, 1080, "h264");
        // فقط کیفیت — نه منبع/کدک/گروه
        assert!(group_key(Some("Show"), Some(1), "Show.S01E01.1080p.mkv", &ff).is_none());
        // دو دسته — هنوز کمتر از سه
        assert!(group_key(Some("Show"), Some(1), "Show.S01E01.720p.WEB-DL.mkv", &ff).is_none());
        // بدون نام سریال یا فصل
        assert!(group_key(
            None,
            Some(1),
            "Show.S01E01.1080p.WEB-DL.x264-GalaxyRG.mkv",
            &ff
        )
        .is_none());
        assert!(group_key(
            Some("Show"),
            None,
            "Show.S01E01.1080p.WEB-DL.x264-GalaxyRG.mkv",
            &ff
        )
        .is_none());
        // برچسب پس از خط تیره فنی است، نه گروه
        assert!(group_key(
            Some("Show"),
            Some(1),
            "Show.S01E01.1080p.WEB-DL.x264-h264.mkv",
            &ff
        )
        .is_none());
    }

    #[test]
    fn parses_common_token_variants() {
        assert!(release_signature("Show.S01E01.2160p.WEBRip.HEVC-GROUP.mkv").is_some());
        assert!(release_signature("Show S01E01 1080p BluRay x265 Group.mkv").is_none()); // بدون خط تیرهٔ گروه
        assert!(release_signature("Show.S01E01.1080p.BluRay.x265-GROUP.mkv").is_some());
    }

    #[test]
    fn group_decision_requires_two_independent_positives_and_rejects_conflicts() {
        let ff = fp(1920, 1080, "h264");
        let key = group_key(
            Some("Show"),
            Some(1),
            "Show.S01E01.1080p.WEB-DL.x264-GalaxyRG.mkv",
            &ff,
        )
        .unwrap();
        let other = group_key(
            Some("Show"),
            Some(1),
            "Show.S01E01.1080p.WEB-DL.x264-OtherGroup.mkv",
            &ff,
        )
        .unwrap();

        let mut tracker = GroupDecisionTracker::new();
        tracker.record_confirmed(&key);
        assert!(!tracker.can_use_group(&key), "یک نمونه کافی نیست");
        tracker.record_confirmed(&key);
        assert!(tracker.can_use_group(&key), "دو نمونهٔ مستقل کافی است");
        assert!(!tracker.can_use_group(&other), "گروه دیگر مستقل است");

        tracker.record_non_confirmed(&key);
        assert!(
            !tracker.can_use_group(&key),
            "هر شاهد غیرمثبت تصمیم گروهی را غیرفعال می‌کند"
        );
        tracker.record_confirmed(&key);
        assert!(
            !tracker.can_use_group(&key),
            "تأیید بعدی تضاد را پاک نمی‌کند"
        );
    }
}
