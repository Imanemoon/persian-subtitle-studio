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
    let show_slug: String = show
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect();
    if show_slug.is_empty() {
        return None;
    }
    // وقتی امضای کامل (شامل گروه انتشار) موجود است، همان مرز رلیز را حفظ
    // می‌کند. برای سریال‌هایی مثل `[AWHT] Show - 02 [720p].mkv` که برچسب
    // گروه/منبع ندارند، هویت مطمئن «سریال + فصل + اثر انگشت فنی» کافی است؛
    // کیفیت/منبع/کدکِ موجود هم در امضای جزئی حفظ می‌شوند تا رلیزهای متفاوت
    // تصادفی با هم قاطی نشوند.
    let release_component = match release_signature(file_name) {
        Some(signature) => signature,
        None => format!("partial:{}", partial_release_signature(file_name)),
    };
    let container = file_name
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .filter(|ext| !ext.is_empty())
        .unwrap_or_else(|| "none".to_string());
    Some(GroupKey(format!(
        "{show_slug}|s{season:02}|{release_component}|{}x{}|{}|{}",
        fingerprint.width,
        fingerprint.height,
        fingerprint.codec.to_lowercase(),
        container
    )))
}

struct ReleaseParts {
    quality: Option<String>,
    source: Option<String>,
    codec: Option<String>,
    release_group: Option<String>,
}

fn release_parts(file_name: &str) -> ReleaseParts {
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
    // گروه انتشار معمولاً با خط تیره چسبیده به توکن آخر می‌آید؛ اما برخی
    // رلیزها (مثل Film2Media) نام گروه را با نقطه جدا می‌کنند. فقط وقتی
    // نشانهٔ فنی/کیفیت در نام دیده شود توکن آخرِ غیرفنی را گروه می‌پذیریم.
    let has_technical_marker = quality.is_some() || source.is_some() || codec.is_some();
    if release_group.is_none() && has_technical_marker {
        if let Some(last) = tokens.last() {
            let candidate = last.trim();
            let dot_attached = lower.ends_with(&format!(".{candidate}"))
                || lower.ends_with(&format!("_{candidate}"));
            if dot_attached
                && !is_quality(candidate)
                && !is_source(candidate)
                && !is_codec(candidate)
                && !is_placeholder_release_label(candidate)
                && is_release_group(candidate)
            {
                release_group = Some(candidate.to_string());
            }
        }
    }
    if let Some(last) = tokens.last() {
        if let Some((prefix, tail)) = last.rsplit_once('-') {
            let prefix = prefix.trim();
            let candidate = tail.trim().to_lowercase();
            if !is_quality(prefix) && !is_source(prefix) && is_release_group(&candidate) {
                release_group = Some(candidate);
            }
        }
    }
    ReleaseParts {
        quality,
        source,
        codec,
        release_group,
    }
}

fn joined_release_parts(parts: &ReleaseParts, include_group: bool) -> String {
    let mut output = Vec::new();
    if let Some(q) = &parts.quality {
        output.push(format!("q={q}"));
    }
    if let Some(s) = &parts.source {
        output.push(format!("src={s}"));
    }
    if let Some(c) = &parts.codec {
        output.push(format!("codec={c}"));
    }
    if include_group {
        if let Some(g) = &parts.release_group {
            output.push(format!("grp={g}"));
        }
    }
    output.join(";")
}

fn partial_release_signature(file_name: &str) -> String {
    let parts = release_parts(file_name);
    let signature = joined_release_parts(&parts, false);
    if signature.is_empty() {
        "plain".into()
    } else {
        signature
    }
}

/// امضای فنی نام فایل — فقط دسته‌های قطعی و مستقل.
///
/// برای جلوگیری از گروه‌بندی خوش‌بینانه، حداقل **سه** دسته لازم است؛
/// دسته‌های احتمالی: quality, source, codec, release-group.
pub fn release_signature(file_name: &str) -> Option<String> {
    let parts = release_parts(file_name);
    // بدون برچسب گروه انتشار، امضای کامل ساخته نمی‌شود؛ group_key از امضای
    // جزئی (کیفیت/منبع/کدک + اثر انگشت) استفاده می‌کند.
    parts.release_group.as_ref()?;
    let mut categories = BTreeSet::new();
    if parts.quality.is_some() {
        categories.insert("quality");
    }
    if parts.source.is_some() {
        categories.insert("source");
    }
    if parts.codec.is_some() {
        categories.insert("codec");
    }
    categories.insert("group");
    // حداقل سه دستهٔ مستقل؛ دو دسته (مثلاً 1080p.WEB-DL) بیش از حد شبیه
    // نام‌های تصادفی است و اجازهٔ انتشار گروهی نمی‌دهد.
    if categories.len() < 3 {
        return None;
    }
    Some(joined_release_parts(&parts, true))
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

fn is_placeholder_release_label(candidate: &str) -> bool {
    matches!(
        candidate,
        "group" | "release" | "repack" | "proper" | "internal" | "sample" | "unknown"
    )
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
    // زبانی/زیرنویس/برچسب‌های عمومی هرگز نام گروه انتشار نیستند.
    if is_quality(candidate)
        || is_source(candidate)
        || is_codec(candidate)
        || matches!(
            candidate,
            "fa" | "farsi"
                | "persian"
                | "eng"
                | "english"
                | "sub"
                | "subs"
                | "subtitle"
                | "subtitles"
                | "softsub"
                | "hardsub"
                | "hardsubs"
                | "dual"
                | "multi"
                | "dl"
                | "video"
        )
    {
        return false;
    }
    // کاندیدی مثل «x264-h264» ترکیب برچسب‌های فنی است، نه نام گروه.
    if candidate
        .split(['-', '_'])
        .any(|part| !part.is_empty() && (is_quality(part) || is_source(part) || is_codec(part)))
    {
        return false;
    }
    candidate
        .chars()
        .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
}

/// سه نمونهٔ مستقل مثبت برای تأیید «گروه دارای هاردساب».
pub const POSITIVE_GROUP_SAMPLES: u32 = 3;

#[derive(Debug, Default, Clone, Copy)]
struct GroupStats {
    confirmed: u32,
    /// هر شاهد غیرمثبت/نامطمئن/خطا گروه را برای تصمیم مثبت گروهی رد می‌کند.
    disqualified: bool,
}

/// شمارش شواهد هر گروه برای تصمیم سطح گروه.
///
/// تنها تصمیم مجاز: پس از **سه** تأیید مستقل OCR از سه ویدیوی متفاوت یک گروه
/// و تا وقتی هیچ نتیجهٔ غیرمثبت/نامطمئن/خطایی در همان گروه ثبت نشده باشد،
/// آیتم‌های بعدی همان گروه بدون OCR با provenance گروهی هاردساب می‌شوند.
/// هیچ میان‌بر منفی‌ای وجود ندارد؛ نمونهٔ منفی یا مشکوک فقط انتشار مثبت را
/// متوقف می‌کند و بقیهٔ قسمت‌ها مسیر تشخیص مستقل را ادامه می‌دهند.
#[derive(Debug, Default)]
pub struct GroupDecisionTracker {
    stats: std::collections::HashMap<String, GroupStats>,
}

impl GroupDecisionTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record_confirmed(&mut self, key: &GroupKey) {
        let entry = self.stats.entry(key.as_str().to_string()).or_default();
        entry.confirmed += 1;
    }

    /// ثبت هر شاهد غیرمثبت/نامطمئن/خطا — انتشار مثبت گروهی را برای همیشه
    /// غیرفعال می‌کند؛ تأییدهای بعدی این تناقض را پاک نمی‌کنند.
    pub fn record_non_confirmed(&mut self, key: &GroupKey) {
        let entry = self.stats.entry(key.as_str().to_string()).or_default();
        entry.disqualified = true;
    }

    /// نتیجهٔ نامطمئن/ناقص/خطا — همان اثر ابطال انتشار مثبت گروهی.
    pub fn record_uncertain(&mut self, key: &GroupKey) {
        self.record_non_confirmed(key);
    }

    /// آیا این گروه سه تأیید مستقل بدون هیچ شاهد مخالف/مشکوک دارد؟
    pub fn can_use_group(&self, key: &GroupKey) -> bool {
        self.stats
            .get(key.as_str())
            .map(|stats| stats.confirmed >= POSITIVE_GROUP_SAMPLES && !stats.disqualified)
            .unwrap_or(false)
    }

    #[cfg(test)]
    pub fn confirmed_count(&self, key: &GroupKey) -> u32 {
        self.stats
            .get(key.as_str())
            .map(|stats| stats.confirmed)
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
        // بدون نام سریال یا فصل → هویت گروه قابل‌اعتماد نیست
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
        assert!(release_signature("Show.S01E01.1080p.WEB-DL.x264-h264.mkv").is_none());
        // حتی بدون گروه انتشار، کیفیت/منبع/سریال متفاوت نباید در یک گروه بیفتند.
        let a = group_key(Some("Show"), Some(1), "Show.S01E01.1080p.WEB-DL.mkv", &ff).unwrap();
        let same = group_key(Some("Show"), Some(1), "Show.S01E02.1080p.WEB-DL.mkv", &ff).unwrap();
        assert_eq!(a, same);
        let different_source =
            group_key(Some("Show"), Some(1), "Show.S01E01.1080p.BluRay.mkv", &ff).unwrap();
        let different_quality = group_key(
            Some("Show"),
            Some(1),
            "Show.S01E01.720p.WEB-DL.mkv",
            &fp(1280, 720, "h264"),
        )
        .unwrap();
        let different_show =
            group_key(Some("Other"), Some(1), "Other.S01E01.1080p.WEB-DL.mkv", &ff).unwrap();
        assert_ne!(a, different_source);
        assert_ne!(a, different_quality);
        assert_ne!(a, different_show);
    }

    #[test]
    fn groups_confidently_identified_show_without_release_tags() {
        let ff = fp(1280, 720, "h264");
        let a = group_key(
            Some("Summer Time Render"),
            Some(1),
            "[AWHT] Summer Time Render - 02 [720p].mkv",
            &ff,
        )
        .expect("show + season + fingerprint should group");
        let b = group_key(
            Some("Summer Time Render"),
            Some(1),
            "[AWHT] Summer Time Render - 03 [720p].mkv",
            &ff,
        )
        .expect("same show/season/fingerprint should group");
        assert_eq!(a, b);
        let other_show = group_key(
            Some("Kanata no Astra"),
            Some(1),
            "E02@nimeCityDram.Kanata no Astra.mkv",
            &ff,
        )
        .unwrap();
        assert_ne!(a, other_show);
        let other_fp = group_key(
            Some("Summer Time Render"),
            Some(1),
            "[AWHT] Summer Time Render - 04 [720p].mkv",
            &fp(1920, 1080, "h264"),
        )
        .unwrap();
        assert_ne!(a, other_fp);
        let other_container = group_key(
            Some("Summer Time Render"),
            Some(1),
            "[AWHT] Summer Time Render - 04 [720p].mp4",
            &ff,
        )
        .unwrap();
        assert_ne!(a, other_container);
    }

    #[test]
    fn parses_common_token_variants() {
        assert!(release_signature("Show.S01E01.2160p.WEBRip.HEVC-GROUP.mkv").is_some());
        assert!(release_signature("Show S01E01 1080p BluRay x265 Group.mkv").is_none()); // بدون خط تیرهٔ گروه
        assert!(release_signature("Show.S01E01.1080p.BluRay.x265-GROUP.mkv").is_some());
        // نام گروه با نقطه جدا (Overlord/Film2Media) نیز باید بخشی از امضای رلیز باشد.
        let dotted = release_signature("Overlord.II.S02E01.1080p.WEB-DL.Farsi.Sub.Film2Media.mkv")
            .expect("dotted release group");
        assert!(dotted.contains("grp=film2media"), "{dotted}");
        assert!(release_signature("Show.S01E01.1080p.WEB-DL.Farsi.Sub.mkv").is_none());
        assert!(release_signature("Show.S01E01.Film2Media.mkv").is_none());
    }

    #[test]
    fn overlord_roman_season_episodes_share_exact_group_key_across_naming() {
        let ff = fp(1920, 1080, "h264");
        let a = group_key(
            Some("Overlord II"),
            Some(2),
            "Overlord.II.S02E01.1080p.WEB-DL.Farsi.Sub.Film2Media.mkv",
            &ff,
        )
        .unwrap();
        let b = group_key(
            Some("Overlord II"),
            Some(2),
            "Overlord.II.S02E13.1080p.WEB-DL.Farsi.Sub.Film2Media.mkv",
            &ff,
        )
        .unwrap();
        assert_eq!(a, b);
        let other_release = group_key(
            Some("Overlord II"),
            Some(2),
            "Overlord.II.S02E01.1080p.WEB-DL.Farsi.Sub.OtherGroup.mkv",
            &ff,
        )
        .unwrap();
        assert_ne!(a, other_release);
        let other_season = group_key(
            Some("Overlord III"),
            Some(3),
            "Overlord.III.S03E01.1080p.WEB-DL.Farsi.Sub.Film2Media.mkv",
            &ff,
        )
        .unwrap();
        assert_ne!(a, other_season);
    }

    #[test]
    fn group_decision_requires_three_independent_positives_and_rejects_conflicts() {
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
        assert!(
            !tracker.can_use_group(&key),
            "دو نمونه برای تصمیم مثبت گروهی کافی نیست"
        );
        tracker.record_confirmed(&key);
        assert!(tracker.can_use_group(&key), "سه نمونهٔ مستقل کافی است");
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

        // دو تأیید مثبت + یک شاهد نامطمئن: هیچ انتشار گروهی مجاز نیست.
        let mut mixed = GroupDecisionTracker::new();
        mixed.record_confirmed(&key);
        mixed.record_confirmed(&key);
        mixed.record_uncertain(&key);
        mixed.record_confirmed(&key);
        assert!(!mixed.can_use_group(&key));
    }

    #[test]
    fn negative_or_uncertain_sample_blocks_group_use_without_recovering() {
        let ff = fp(1920, 1080, "h264");
        let key = group_key(Some("Show"), Some(1), "Show.S01E01.mkv", &ff).unwrap();
        let other_group = group_key(
            Some("Show"),
            Some(1),
            "Show.S01E01.1080p.WEB-DL.x264-OtherGroup.mkv",
            &ff,
        )
        .unwrap();

        // دو مثبت + یک منفی: هرگز منتشر نمی‌شود؛ تأییدهای بعدی هم آن را برنمی‌گردانند.
        let mut neg = GroupDecisionTracker::new();
        neg.record_confirmed(&key);
        neg.record_confirmed(&key);
        neg.record_non_confirmed(&key);
        assert!(!neg.can_use_group(&key));
        neg.record_confirmed(&key);
        assert!(!neg.can_use_group(&key));

        // دو مثبت + یک نامطمئن/خطا: همان محافظه‌کاری.
        let mut uncertain = GroupDecisionTracker::new();
        uncertain.record_confirmed(&key);
        uncertain.record_confirmed(&key);
        uncertain.record_uncertain(&key);
        assert!(!uncertain.can_use_group(&key));
        uncertain.record_confirmed(&key);
        assert!(!uncertain.can_use_group(&key));

        // انتشار مثبت فقط در همان گروه است.
        let mut clean = GroupDecisionTracker::new();
        for _ in 0..3 {
            clean.record_confirmed(&key);
        }
        assert!(clean.can_use_group(&key));
        assert!(!clean.can_use_group(&other_group));
    }
}
