//! تشخیص نام سریال، فصل و قسمت از نام فایل‌ها و پوشه‌ها.
//!
//! قواعد حساس:
//! - `S04E01` نباید به اشتباه داخل `S04E010` (قسمت ۱۰) تطبیق داده شود؛
//!   پس از ارقام شماره قسمت باید حتماً یک کاراکتر غیر عددی (یا انتهای رشته) بیاید.
//! - الگوهای `2x05` نیز پشتیبانی می‌شوند.
//! - هویت چندقسمتی دقیق نگه داشته می‌شود: زنجیرهٔ صریح (`S04E01E02E03`) با هر
//!   طولی کامل ثبت می‌شود و هرگز به دو قسمت کوتاه نمی‌شود؛ بازهٔ پیوسته
//!   (`S04E01-12`) و فهرست صریح (`S04E01E12`) نیز هرگز با هم برابر نیستند.

use std::sync::LazyLock;

use regex::Regex;

/// پسوندهای ویدیویی پشتیبانی‌شده.
pub const VIDEO_EXTENSIONS: &[&str] = &[
    "mkv", "mp4", "m4v", "mov", "avi", "ts", "m2ts", "mts", "webm", "mpg", "mpeg", "vob", "wmv",
    "flv",
];

/// پسوندهای زیرنویس متنی/کناری که در فاز ۱ بررسی می‌شوند.
pub const SUBTITLE_EXTENSIONS: &[&str] = &["srt", "ass", "ssa", "vtt", "sub"];

// الگوی اصلی: S04E01 / s4e1 / S04.E01 / S04_E01
// کریت regex در Rust از lookahead پشتیبانی نمی‌کند؛ برای گارد «پس از شماره قسمت
// رقم نباید بیاید» (جلوگیری از تطبیق E01 داخل E010) کاراکتر بعدی مصرف می‌شود:
// (?:[^0-9]|$)
static SE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|[\s._\-\[])[s](\d{1,2})[\s._\-]*e(\d{1,3})(?:[^0-9]|$)").unwrap()
});

// الگوی جایگزین: 2x05
static X_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:^|[\s._\-\[])(\d{1,2})x(\d{1,3})(?:[^0-9]|$)").unwrap());

// شمارهٔ قسمتِ ابتدای نام — قرارداد رایج مجموعه‌های انیمه:
// `01. Odd Taxi` / `01 - Show` / `[Group] 01. Show`.
// فقط شمارهٔ صفر-پیشوند (01..) یا بعد از یک گروه داخل کروشه پذیرفته می‌شود؛
// «12 Angry Men» یا «2 Fast 2 Furious» هرگز قسمت تلقی نمی‌شوند.
static LEADING_EPISODE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^\s*(\[[^\]]*\]\s*)?(\d{1,3})\s*[._\-]\s*[^\d\s]").unwrap());

// نشانگر قسمت در ابتدای نام — قرارداد رایج برخی پک‌های انیمه:
// `E01@ReleaseGroup.Show Name.mkv` / `E02 - Show.mkv` / `Ep03.Show.mkv`.
// فقط وقتی معتبر است که پس از شماره یک جداکننده/پایان بیاید؛ `E1000` یا
// واژه‌هایی مثل `Extras` هرگز تطبیق نمی‌خورند.
static LEADING_E_EPISODE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*(?:\[[^\]]*\]\s*)?(?:ep|e)[\s._\-]*(\d{1,3})(?:@|[\s._\-\[]|$)").unwrap()
});

// پیشوند حذف‌شدنی برای استخراج عنوان از نام‌های قسمت‌اول:
// `01. Show` / `[Group] 01 - Show` / `E01@tag.Show` / `Ep02 - Show`.
static LEADING_EPISODE_TITLE_PREFIX_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*(?:\[[^\]]*\]\s*)?(?:\d{1,3}\s*[._\-]\s*|(?:ep|e)[\s._\-]*\d{1,3}(\s*@|[\s._\-]+))")
        .unwrap()
});

// شمارهٔ قسمتِ انتهای نام — `Show - 01` / `Show - 1` / `Show.01` / `Show 01`.
// جداکنندهٔ خط تیره هر شماره‌ای را می‌پذیرد؛ فرم بدون خط تیره فقط صفر-پیشوند
// است تا «Movie 2» (دنبالهٔ فیلم) قسمت شمرده نشود.
static TRAILING_DASH_EPISODE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(\p{L})[\s._\-]*[\-–—][\s._\-]*(\d{1,3})(?:[\s._\-]*[\[\(][^\]\)]*[\]\)])?\s*$",
    )
    .unwrap()
});
static TRAILING_ZERO_PAD_EPISODE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(\p{L})[\s._\-]+(0\d{1,2})(?:[\s._\-]*[\[\(][^\]\)]*[\]\)])?\s*$").unwrap()
});

// نشانگر صریح قسمت در انتها — `Show.E01` / `Show Ep01` / `Show Episode 1` / `Show قسمت 1`.
static TRAILING_MARKER_EPISODE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?:^|[\s._\-])(?:e|ep|episode|قسمت)[\s._\-]*(\d{1,3})(?:[\s._\-]*[\[\(][^\]\)]*[\]\)])?\s*$",
    )
    .unwrap()
});

// ادامهٔ زنجیرهٔ صریح قسمت‌ها: S01E01E02 / S01E01.E02 / S01E01_E02
// خط تیره عمداً جداکنندهٔ زنجیره نیست؛ `S01E01-E02` بازه است.
static EXPLICIT_EPISODE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^[\s._]*e(\d{1,3})").unwrap());

// ادامهٔ بازه: S01E01-12 / S01E01-E12 / S01E01 to E12
// گروه ۱ وجود `E` صریح و گروه ۲ ارقام نقطهٔ پایانی را نگه می‌دارد.
// مرز و تگ کیفیت در `range_continuation` بررسی می‌شوند.
static RANGE_CONTINUATION_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^[\s._\-]*(?:-|–|—|to\b|till\b)[\s._\-]*(e?)(\d{1,3})").unwrap()
});

// نشانگر `E` ناقص پس از جداکنندهٔ بازه: S01E01-E / S01E01-E.fa
// اگر بعد از `E` حرف بیاید (مثل `-Extended`) متن عنوان است، نه نشانگر ناقص.
static DANGLING_E_MARKER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^[\s._\-]*(?:-|–|—|to\b|till\b)[\s._\-]*e(?:$|[^\p{L}\p{N}])").unwrap()
});

// نام پوشه فصل: "Season 02" / "S02" / "Season 2"
static SEASON_DIR_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:season|s)[\s._\-]*(\d{1,2})$").unwrap());

// نام پوشه فصل فارسی: "فصل 1" / "فصل01"
static FA_SEASON_DIR_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*فصل[\s]*(\d{1,2})\s*$").unwrap());

// نشانه‌های فارسی در نام زیرنویس — ترتیب طولانی‌به-کوتاه مهم است
// تا «persian» به اشتباه با «per» نیمه‌تطبیق نشود.
static FA_NAME_TOKEN_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|[^a-z])(?:persian|farsi|fas|per|fa)(?:[^a-z]|$)|فارسی").unwrap()
});

// ---------------------------------------------------------------------------
// هویت فیلم — برای کشف بین‌فایلیِ ویدیوهای بدون الگوی فصل/قسمت
// ---------------------------------------------------------------------------

/// نشانگر «جزء/بخش» مجموعه‌های چندفیلمی — Part 2 / part.2 / [Part 2] / جزء ۲ / قسمت ۳.
/// ارقام صریح ASCII؛ همان الگوی `SE_RE` — regex crate از lookahead پشتیبانی
/// نمی‌کند، پس کاراکتر پس از رقم مصرف می‌شود: رقم بعدی یعنی «جزءِ کوتاه‌شده»
/// و رد می‌شود؛ کاراکتر غیررقمی/انتهای رشته یعنی نشانگر کامل.
static MOVIE_PART_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|[\s._\-\[\]()])(?:part|جزء|قسمت)[\s._\-]*([0-9]{1,2})(?:[^0-9]|$)")
        .unwrap()
});

/// توکن‌های عمومی رلیز که از عنوان فیلم حذف می‌شوند — فقط تطبیق کامل توکن؛
/// هیچ تطبیق جزئی‌ای وجود ندارد تا واژه‌های عنوان واقعی آسیب نبینند.
/// حذف نویز از **هر دو** stem یکسان انجام می‌شود؛ توکن کم‌شده فقط در حالت
/// مرزی تشخیص را سخت‌تر می‌کند، هرگز تطبیق اشتباه نمی‌سازد.
const MOVIE_TITLE_NOISE_TOKENS: &[&str] = &[
    // رزولوشن/کیفیت
    "480p",
    "576p",
    "720p",
    "1080p",
    "1080i",
    "2160p",
    "4k",
    "uhd",
    "hd",
    // منبع
    "web",
    "webdl",
    "webrip",
    "dl",
    "bluray",
    "blu",
    "ray",
    "bdrip",
    "brrip",
    "dvd",
    "dvdrip",
    "dvdscr",
    "hdtv",
    "hdrip",
    "remux",
    "nf",
    "amzn",
    "dsnp",
    // کدک/عمق رنگ
    "x264",
    "x265",
    "h264",
    "h265",
    "hevc",
    "avc",
    "av1",
    "264",
    "265",
    "8bit",
    "10bit",
    // صدا
    "aac",
    "ac3",
    "eac3",
    "dts",
    "ddp",
    "dd",
    "truehd",
    "atmos",
    // برش/نسخه — تشخیص نهایی برش با گیت طول ویدیو انجام می‌شود
    "proper",
    "repack",
    "extended",
    "unrated",
    "remastered",
    "imax",
    "dual",
];

/// هویت فیلم — عنوان نرمال‌شدهٔ فایل + شمارهٔ جزء (مجموعه‌های چندجزئی).
///
/// دو کپیِ متفاوتِ یک فیلم (رلیزهای متفاوت) باید عنوان یکسان بسازند؛
/// دو فیلم متفاوت معمولاً نه. عنوان خالی یا شمارهٔ جزءِ متناقض = هویت
/// قابل‌اعتماد نیست و `None` برمی‌گردد (fail-closed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MovieIdentity {
    pub title: String,
    pub part: Option<u32>,
}

/// حذف پسوند گروه رلیز (`-SPARKS`) فقط وقتی پیش از خط تیره یک نشانگر فنی
/// (رزولوشن/منبع/کدک) باشد — «Spider-Man» هرگز به «Spider» تبدیل نمی‌شود.
fn strip_release_group(stem: &str) -> &str {
    let Some(pos) = stem.rfind('-') else {
        return stem;
    };
    let prefix = &stem[..pos];
    let group = &stem[pos + 1..];
    let group_ok = !group.is_empty()
        && group.len() <= 20
        && group.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !group_ok {
        return stem;
    }
    let prefix_lower = prefix.to_lowercase();
    const TECH_MARKERS: &[&str] = &[
        "480p", "576p", "720p", "1080p", "1080i", "2160p", "4k", "uhd", "bluray", "blu", "ray",
        "web", "webdl", "webrip", "hdtv", "dvd", "remux", "x264", "x265", "h264", "h265", "hevc",
        "avc", "av1", "x.264", "x.265", "h.264", "h.265",
    ];
    if TECH_MARKERS
        .iter()
        .any(|marker| prefix_lower.contains(marker))
    {
        prefix
    } else {
        stem
    }
}

/// نرمال‌سازی عنوان فیلم از یک stem — حروف کوچک، جداکننده‌ها → فاصله،
/// حذف توکن‌های نویز رلیز و ارقام تنها (شمارش کانال صدا مثل 5.1).
/// سال و ارقام بلندتر حفظ می‌شوند — نشانگر هویت‌اند، نه نویز.
pub(crate) fn normalize_movie_title(stem: &str) -> String {
    // H.264 / X.265 پیش از split یکپارچه می‌شوند؛ وگرنه «h»/«x» باقی می‌ماند
    // و دو رلیز هم‌فیلم عنوان یکسان نمی‌سازند.
    let lowered = stem
        .to_lowercase()
        .replace("h.264", "h264")
        .replace("h.265", "h265")
        .replace("x.264", "x264")
        .replace("x.265", "x265");
    let mut out: Vec<&str> = Vec::new();
    for token in lowered.split(['.', '_', '-', '[', ']', '(', ')', ' ', ',']) {
        if token.is_empty() {
            continue;
        }
        if MOVIE_TITLE_NOISE_TOKENS.contains(&token) {
            continue;
        }
        // DD5.1 / AAC2.0 / DTS5 — پیشوند صوتی + شمارهٔ کانال، نه بخشی از عنوان
        const AUDIO_PREFIXES: &[&str] =
            &["dd", "ddp", "aac", "ac3", "eac3", "dts", "truehd", "atmos"];
        if AUDIO_PREFIXES.iter().any(|prefix| {
            token.strip_prefix(prefix).is_some_and(|suffix| {
                !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit())
            })
        }) {
            continue;
        }
        if token.len() <= 2 && token.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        out.push(token);
    }
    out.join(" ")
}

/// استخراج هویت فیلم از stem ویدیو — `None` یعنی عنوان قابل‌اعتماد نیست.
pub fn parse_movie_identity(file_stem: &str) -> Option<MovieIdentity> {
    // شمارهٔ جزء — چند نشانهٔ متناقض = مبهم و قابل‌اعتماد نیست
    let mut part: Option<u32> = None;
    for c in MOVIE_PART_RE.captures_iter(file_stem) {
        let value: u32 = c.get(1)?.as_str().parse().ok()?;
        match part {
            None => part = Some(value),
            Some(existing) if existing == value => {}
            Some(_) => return None,
        }
    }
    let without_part = MOVIE_PART_RE.replace_all(strip_release_group(file_stem), " ");
    let title = normalize_movie_title(&without_part);
    if title.is_empty() {
        return None;
    }
    Some(MovieIdentity { title, part })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpisodeMatch {
    pub season: u32,
    pub episode: u32,
    /// بایت آغازین الگوی قسمت در رشته ورودی (شامل کاراکتر جداکننده قبل از آن).
    pub token_start: usize,
    /// فصل در خود نام فایل آمده (SxxEyy / 2x05)؛ در الگوهای فقط-شماره
    /// (01. Show / Show - 01) فصل از نام پوشه می‌آید و پیش‌فرض ۱ است.
    pub explicit_season: bool,
}

/// آیا نام شامل یک سال چهاررقمی معقول است؟ (برای رد شمارهٔ ابتدایی فیلم‌ها)
fn contains_release_year(text: &str) -> bool {
    text.split(|ch: char| !ch.is_ascii_digit())
        .filter(|token| token.len() == 4)
        .filter_map(|token| token.parse::<u32>().ok())
        .any(|year| (1900..=2100).contains(&year))
}

/// شماره فصل و قسمت را از نام فایل ویدیویی استخراج می‌کند.
///
/// ترتیب: SxxEyy → 2x05 → شمارهٔ ابتدای نام → شمارهٔ انتهای نام.
/// الگوهای فقط-شماره فصل را ۱ می‌گذارند و `explicit_season=false` برمی‌گردانند
/// تا `resolve_titles` بتواند فصل پوشه (`Season 02`) را جایگزین کند.
pub fn parse_episode(file_stem: &str) -> Option<EpisodeMatch> {
    if let Some(c) = SE_RE.captures(file_stem) {
        let whole = c.get(0)?;
        return Some(EpisodeMatch {
            season: c[1].parse().ok()?,
            episode: c[2].parse().ok()?,
            token_start: whole.start(),
            explicit_season: true,
        });
    }
    if let Some(c) = X_RE.captures(file_stem) {
        let whole = c.get(0)?;
        return Some(EpisodeMatch {
            season: c[1].parse().ok()?,
            episode: c[2].parse().ok()?,
            token_start: whole.start(),
            explicit_season: true,
        });
    }
    if let Some(c) = LEADING_E_EPISODE_RE.captures(file_stem) {
        return Some(EpisodeMatch {
            season: 1,
            episode: c[1].parse().ok()?,
            token_start: 0,
            explicit_season: false,
        });
    }
    if let Some(c) = LEADING_EPISODE_RE.captures(file_stem) {
        let bracketed = c.get(1).is_some();
        let digits = c.get(2)?.as_str();
        // بدون پیشوند گروه، شمارهٔ صفر-پیشوند همیشه پذیرفته می‌شود. شمارهٔ
        // غیرصفر-پیشوند فقط وقتی پذیرفته می‌شود که نام سالِ چهاررقمی نداشته
        // باشد — «12.Angry.Men.1957» یا «2.Fast.2.Furious.2003» فیلم‌اند.
        let zero_padded = digits.len() >= 2 && digits.starts_with('0');
        let has_year = contains_release_year(file_stem);
        if bracketed || zero_padded || !has_year {
            return Some(EpisodeMatch {
                season: 1,
                episode: digits.parse().ok()?,
                token_start: 0,
                explicit_season: false,
            });
        }
    }
    if let Some(c) = TRAILING_DASH_EPISODE_RE.captures(file_stem) {
        let digits = c.get(2)?;
        return Some(EpisodeMatch {
            season: 1,
            episode: digits.as_str().parse().ok()?,
            token_start: digits.start(),
            explicit_season: false,
        });
    }
    if let Some(c) = TRAILING_ZERO_PAD_EPISODE_RE.captures(file_stem) {
        let digits = c.get(2)?;
        return Some(EpisodeMatch {
            season: 1,
            episode: digits.as_str().parse().ok()?,
            token_start: digits.start(),
            explicit_season: false,
        });
    }
    let c = TRAILING_MARKER_EPISODE_RE.captures(file_stem)?;
    let digits = c.get(1)?;
    Some(EpisodeMatch {
        season: 1,
        episode: digits.as_str().parse().ok()?,
        token_start: c.get(0)?.start(),
        explicit_season: false,
    })
}

/// هویت قسمت یک نام فایل.
///
/// سه شکل از هم متمایزند و هرگز با هم برابر نمی‌شوند:
/// - `Single`: یک قسمت (`S01E01`)
/// - `Range`: بازهٔ پیوسته (`S01E01-12`، `S01E01-E12`)
/// - `Sequence`: فهرست صریح قسمت‌ها (`S01E01E02`، `S01E01.E02.E03`)
///
/// `Range` و `Sequence` حتی اگر همان مجموعه قسمت‌ها را توصیف کنند برابر نیستند.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EpisodeIdentity {
    Single {
        season: u32,
        episode: u32,
    },
    Range {
        season: u32,
        episode_start: u32,
        episode_end: u32,
    },
    Sequence {
        season: u32,
        episodes: Vec<u32>,
    },
}

enum ChainItem {
    Stop,
    Valid { episode: u32, next: usize },
    Unsupported,
}

/// یک شناسهٔ صریح `E02` را از ابتدای متن مصرف می‌کند.
fn episode_chain_item(text: &str) -> ChainItem {
    let Some(c) = EXPLICIT_EPISODE_RE.captures(text) else {
        return ChainItem::Stop;
    };
    let Some(digits) = c.get(1) else {
        return ChainItem::Stop;
    };
    // `E1000` یعنی شناسهٔ خارج از پشتیبانی؛ نباید به `E100` کوتاه شود.
    if text[digits.end()..]
        .chars()
        .next()
        .is_some_and(|ch| ch.is_ascii_digit())
    {
        return ChainItem::Unsupported;
    }
    let Ok(episode) = digits.as_str().parse::<u32>() else {
        return ChainItem::Unsupported;
    };
    ChainItem::Valid {
        episode,
        next: digits.end(),
    }
}

enum RangeContinuation {
    NoRange,
    Valid { episode: u32, next: usize },
    Unsupported,
}

/// بازهٔ پیوسته را از ابتدای متن مصرف می‌کند.
///
/// سه حالت را از هم جدا می‌کند: نشانگر بازه وجود ندارد، بازهٔ معتبر است، یا
/// نشانگر وجود دارد ولی نقطهٔ پایانی خارج از پشتیبانی/مخلوط با زنجیره است.
/// تگ‌های کیفیت (`-720p`، `-1080i`) بازه نیستند.
fn range_continuation(text: &str) -> RangeContinuation {
    let Some(c) = RANGE_CONTINUATION_RE.captures(text) else {
        return if DANGLING_E_MARKER_RE.is_match(text) {
            RangeContinuation::Unsupported
        } else {
            RangeContinuation::NoRange
        };
    };
    let Some(digits) = c.get(2) else {
        return RangeContinuation::NoRange;
    };
    let explicit_episode = !c[1].is_empty();

    // کل رشتهٔ رقمی پس از نشانگر خوانده می‌شود؛ `-1080p` پیش از بررسی سرریز
    // باید به‌عنوان تگ کیفیت شناخته شود.
    let mut full_end = digits.end();
    for ch in text[full_end..].chars() {
        if !ch.is_ascii_digit() {
            break;
        }
        full_end += 1;
    }
    let after_full = text[full_end..].chars().next();

    if !explicit_episode
        && after_full
            .is_some_and(|ch| ch.eq_ignore_ascii_case(&'p') || ch.eq_ignore_ascii_case(&'i'))
    {
        return RangeContinuation::NoRange;
    }

    // نقطهٔ پایانی بیش از سه رقم (مثل `-E1000`) پشتیبانی نمی‌شود.
    if full_end > digits.end() {
        return RangeContinuation::Unsupported;
    }

    match after_full {
        None => {}
        Some(ch) if ch.is_ascii_alphabetic() => {
            if ch.eq_ignore_ascii_case(&'e') {
                let after_ch = text[full_end + ch.len_utf8()..].chars().next();
                let incomplete_or_mixed = match after_ch {
                    None => true,
                    Some(d) => d.is_ascii_digit() || !d.is_alphanumeric(),
                };
                // `-E02E03` (مخلوط) یا `-12E` / `-12E.fa` (ناقص) پشتیبانی نمی‌شود.
                if incomplete_or_mixed {
                    return RangeContinuation::Unsupported;
                }
            }
            // حروف دیگر (مثل `-10bit`، `-x264` یا `-Extended`) ادامهٔ بازه نیستند.
            return RangeContinuation::NoRange;
        }
        Some(_) => {}
    }

    let Ok(episode) = digits.as_str().parse::<u32>() else {
        return RangeContinuation::Unsupported;
    };
    RangeContinuation::Valid {
        episode,
        next: digits.end(),
    }
}

/// آیا پس از یک بازه، ادامهٔ قسمت دیگری مانده است؟ (فرم ترکیبی پشتیبانی نمی‌شود)
fn has_dangling_episode(text: &str) -> bool {
    match episode_chain_item(text) {
        ChainItem::Stop => matches!(
            range_continuation(text),
            RangeContinuation::Valid { .. } | RangeContinuation::Unsupported
        ),
        ChainItem::Valid { .. } | ChainItem::Unsupported => true,
    }
}

/// هویت کامل قسمت را از نام فایل استخراج می‌کند.
///
/// زنجیره‌های صریح با هر طولی دقیق حفظ می‌شوند (`S01E01E02E03` سه قسمت است)،
/// بازه‌ها با `Range` و فهرست‌های صریح با `Sequence` نمایش داده می‌شوند و
/// هرگز به هم تبدیل نمی‌شوند. شناسه‌های خارج از پشتیبانی (مثلاً `E1000`)
/// به‌جای کوتاه‌شدن، کل نتیجه را نامعتبر می‌کنند.
pub fn parse_episode_identity(name: &str) -> Option<EpisodeIdentity> {
    // الگوهای فقط-شماره (01. Show / Show - 01) بازه/زنجیره ندارند؛
    // یک قسمت صریح‌اند و فصلشان از متن فایل نمی‌آید.
    let anchor = parse_episode(name)?;
    if !anchor.explicit_season {
        return Some(EpisodeIdentity::Single {
            season: anchor.season,
            episode: anchor.episode,
        });
    }
    // انتهای شمارهٔ قسمت برای ادامهٔ زنجیره/بازه — همان الگوی SE/X.
    let token_end = if let Some(c) = SE_RE.captures(name) {
        c.get(2)?.end()
    } else {
        X_RE.captures(name)?.get(2)?.end()
    };
    parse_identity_tail(name, anchor.season, anchor.episode, token_end)
}

fn parse_identity_tail(
    name: &str,
    season: u32,
    first_episode: u32,
    mut pos: usize,
) -> Option<EpisodeIdentity> {
    let mut episodes = vec![first_episode];

    loop {
        match episode_chain_item(&name[pos..]) {
            ChainItem::Stop => break,
            ChainItem::Unsupported => return None,
            ChainItem::Valid { episode, next } => {
                episodes.push(episode);
                pos += next;
            }
        }
    }

    if episodes.len() > 1 {
        // ترکیب زنجیرهٔ صریح و بازه پشتیبانی نمی‌شود؛ به‌جای نادیده‌گرفتن رد می‌شود.
        if !matches!(range_continuation(&name[pos..]), RangeContinuation::NoRange) {
            return None;
        }
        return Some(EpisodeIdentity::Sequence { season, episodes });
    }

    match range_continuation(&name[pos..]) {
        RangeContinuation::NoRange => {}
        RangeContinuation::Unsupported => return None,
        RangeContinuation::Valid {
            episode: last,
            next,
        } => {
            if has_dangling_episode(&name[pos + next..]) {
                return None;
            }
            let start = first_episode.min(last);
            let end = first_episode.max(last);
            if start == end {
                return Some(EpisodeIdentity::Single {
                    season,
                    episode: start,
                });
            }
            return Some(EpisodeIdentity::Range {
                season,
                episode_start: start,
                episode_end: end,
            });
        }
    }

    Some(EpisodeIdentity::Single {
        season,
        episode: first_episode,
    })
}

/// اگر نام پوشه الگوی پوشه فصل باشد شماره فصل را برمی‌گرداند.
pub fn parse_season_dir(dir_name: &str) -> Option<u32> {
    SEASON_DIR_RE
        .captures(dir_name)
        .and_then(|c| c[1].parse().ok())
        .or_else(|| {
            FA_SEASON_DIR_RE
                .captures(dir_name)
                .and_then(|c| c[1].parse().ok())
        })
}

/// پسوند فایل را بدون نقطه و به‌صورت حروف کوچک برمی‌گرداند.
pub fn file_extension(file_name: &str) -> String {
    std::path::Path::new(file_name)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

pub fn is_video_file(file_name: &str) -> bool {
    let ext = file_extension(file_name);
    VIDEO_EXTENSIONS.contains(&ext.as_str())
}

pub fn is_subtitle_file(file_name: &str) -> bool {
    let ext = file_extension(file_name);
    SUBTITLE_EXTENSIONS.contains(&ext.as_str())
}

/// آیا نام فایل زیرنویس نشانه فارسی دارد؟ (fa / fas / per / farsi / persian / فارسی)
pub fn name_suggests_fa(file_name: &str) -> bool {
    FA_NAME_TOKEN_RE.is_match(file_name)
}

/// آیا یک متن آزاد (Language Tag یا عنوان Track) نشانه فارسی دارد؟
pub fn text_suggests_fa(text: &str) -> bool {
    FA_NAME_TOKEN_RE.is_match(text)
}

/// آیا نام زیرنویس کناری متعلق به همین ویدیو است؟
///
/// گارد مهم: `Show.S01E010.srt` نباید برای ویدیوی `Show.S01E01.mkv`
/// تطبیق داده شود — پس از پیشوند نام ویدیو نباید رقم بیاید.
pub fn sub_matches_video_stem(sub_stem: &str, video_stem: &str) -> bool {
    let s = sub_stem.to_lowercase();
    let v = video_stem.to_lowercase();
    if v.is_empty() || s.len() < v.len() || !s.starts_with(&v) {
        return false;
    }
    match s[v.len()..].chars().next() {
        None => true,
        Some(c) => !c.is_ascii_digit(),
    }
}

/// حذف تگ‌های گروه رلیز با پیشوند `@` — مثل `@Anime_Hub_Network`.
/// تگ تا فاصله/کروشه ادامه دارد؛ `_` داخل خود تگ است، نه جداکننده.
fn strip_at_tags(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_tag = false;
    for ch in raw.chars() {
        if ch == '@' {
            in_tag = true;
            continue;
        }
        if in_tag {
            if ch.is_whitespace() || matches!(ch, '[' | ']' | '(' | ')') {
                in_tag = false;
                out.push(ch);
            }
            continue;
        }
        out.push(ch);
    }
    out
}

/// حذف گروه‌های داخل کروشه/پرانتز که «تگ رلیز» هستند.
/// گروه تک‌واژه‌ای (`[SubsPlease]`، `[1080p]`) یا شامل `@` حذف می‌شود؛
/// عنوان چندواژه‌ای (`[Oshi no Ko]`) حفظ می‌شود.
fn strip_bracketed_release_tags(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut segment = String::new();
    let mut depth = 0usize;
    for ch in raw.chars() {
        match ch {
            '[' | '(' => {
                if depth == 0 {
                    segment.clear();
                } else {
                    segment.push(ch);
                }
                depth += 1;
            }
            ']' | ')' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    let content = segment.trim();
                    let keep = !content.is_empty()
                        && content.split_whitespace().count() > 1
                        && !content.contains('@');
                    if keep {
                        out.push(' ');
                        out.push_str(content);
                        out.push(' ');
                    }
                    segment.clear();
                } else {
                    segment.push(ch);
                }
            }
            _ => {
                if depth > 0 {
                    segment.push(ch);
                } else {
                    out.push(ch);
                }
            }
        }
    }
    if depth > 0 {
        // کروشهٔ نامتوازن — متن را دور نمی‌ریزیم؛ همان‌طور حفظ می‌شود.
        out.push_str(&segment);
    }
    out
}

// عبارت‌های فنی چندتکه که پس از تبدیل جداکننده‌ها یک‌جا حذف می‌شوند —
// «WEB-DL» نباید به «WEB DL» تبدیل شود و «Ray Donovan» نباید آسیب ببیند.
static SHOW_NAME_RELEASE_PHRASE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?:web[\s._-]?dl|web[\s._-]?rip|blu[\s._-]?ray|bd[\s._-]?rip|br[\s._-]?rip|dvd[\s._-]?rip|hd[\s._-]?tv|hd[\s._-]?rip|h[\s._-]?26[45]|x[\s._-]?26[45])",
    )
    .unwrap()
});

/// توکن‌های فنیِ **بی‌ابهام** برای نام سریال — برخلاف فهرست فیلم، واژه‌های
/// عمومی مثل `web`/`ray`/`hd` حذف نمی‌شوند تا عنوان‌هایی مثل «Ray Donovan»
/// یا «Web of Lies» سالم بمانند.
const SHOW_NAME_NOISE_TOKENS: &[&str] = &[
    "480p",
    "576p",
    "720p",
    "1080p",
    "1080i",
    "2160p",
    "4k",
    "uhd",
    "webdl",
    "webrip",
    "bluray",
    "bdrip",
    "brrip",
    "dvdrip",
    "dvdscr",
    "hdtv",
    "hdrip",
    "remux",
    "x264",
    "x265",
    "h264",
    "h265",
    "hevc",
    "avc",
    "av1",
    "8bit",
    "10bit",
    "aac",
    "ac3",
    "eac3",
    "dts",
    "ddp",
    "truehd",
    "atmos",
    "proper",
    "repack",
    "extended",
    "unrated",
    "remastered",
    "imax",
];

/// نام سریال را از متن خام قبل از الگوی قسمت تمیز می‌کند.
///
/// تگ گروه (`[@Anime_Hub_Network]`، `[SubsPlease]`)، توکن‌های فنی رلیز
/// (`1080p`، `WEB-DL`، `x264`) و جداکننده‌های نام‌گذاری حذف می‌شوند؛
/// عنوان واقعی (شامل عنوان‌های فارسی و چندواژه‌ای داخل کروشه) حفظ می‌شود.
pub fn clean_show_name(raw: &str) -> String {
    let stripped = strip_bracketed_release_tags(&strip_at_tags(raw));
    let without_phrases = SHOW_NAME_RELEASE_PHRASE_RE.replace_all(&stripped, " ");
    let mut out = String::with_capacity(without_phrases.len());
    let mut last_space = false;
    for ch in without_phrases.chars() {
        if ch.is_whitespace() || matches!(ch, '.' | '_' | '-' | '[' | ']' | '(' | ')') {
            if !last_space && !out.is_empty() {
                out.push(' ');
                last_space = true;
            }
        } else {
            out.push(ch);
            last_space = false;
        }
    }
    // حذف توکن‌های نویز رلیز در سطح توکن — فقط تطبیق کامل.
    let filtered: Vec<&str> = out
        .split_whitespace()
        .filter(|token| {
            let lower = token.to_lowercase();
            !SHOW_NAME_NOISE_TOKENS.contains(&lower.as_str())
        })
        .collect();
    filtered.join(" ")
}

/// عنوان نمایشی سریال را از نام فایل قسمت استخراج می‌کند.
///
/// - الگوهای میانی (`[Group] Show - 02`) از پیشوند قبل از قسمت استفاده می‌کنند.
/// - الگوهای قسمت‌اول (`01. Show`، `E01@Group.Show Name`) عنوان را از پسوند
///   پس از شمارهٔ قسمت می‌گیرند.
/// - اگر نام فایل عنوان قابل‌اعتمادی نداشته باشد (`S02E05.mkv`) `None`
///   برمی‌گردد تا caller به نام پوشه برگردد.
pub fn series_title_from_stem(stem: &str, token_start: usize) -> Option<String> {
    if token_start > 0 {
        let cleaned = clean_show_name(&stem[..token_start]);
        if !cleaned.is_empty() {
            return Some(cleaned);
        }
    }
    let captures = LEADING_EPISODE_TITLE_PREFIX_RE.captures(stem)?;
    let whole = captures.get(0)?;
    let mut rest = stem[whole.end()..].to_string();
    let separator = captures.get(1).map(|m| m.as_str()).unwrap_or("");
    if separator.contains('@') {
        // `E01@Group.Show Name`: تگ گروه تا اولین جداکننده حذف می‌شود.
        let trimmed = rest.trim_start();
        if let Some(index) = trimmed.find(['.', '_', '-', ' ']) {
            rest = trimmed[index + 1..].to_string();
        } else {
            rest.clear();
        }
    }
    let cleaned = clean_show_name(&rest);
    (!cleaned.is_empty()).then_some(cleaned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ep(name: &str) -> Option<(u32, u32)> {
        parse_episode(name).map(|m| (m.season, m.episode))
    }

    #[test]
    fn parses_standard_sxxeyy() {
        assert_eq!(ep("Dexter.S04E01.720p.BluRay.x264.mkv"), Some((4, 1)));
        assert_eq!(ep("dexter s04e01.mkv"), Some((4, 1)));
        assert_eq!(ep("Show.S01E10.Final.1080p.mkv"), Some((1, 10)));
        assert_eq!(ep("S01.E01.mkv"), Some((1, 1)));
        assert_eq!(ep("[SubsPlease] Show S02E03 (1080p).mkv"), Some((2, 3)));
    }

    #[test]
    fn parses_2x05_pattern() {
        assert_eq!(ep("Show.2x05.mkv"), Some((2, 5)));
        assert_eq!(ep("2x12 - Title.mkv"), Some((2, 12)));
    }

    #[test]
    fn does_not_confuse_e01_with_e010() {
        // E010 یعنی قسمت ۱۰، نه قسمت ۱
        assert_eq!(ep("Show.S04E010.mkv"), Some((4, 10)));
        assert_eq!(ep("Show.S04E0112.mkv"), None); // نامشخص — نباید حدس بزند
                                                   // تطبیق زیرنویس: E010 برای E01 نباید قبول شود
        assert!(!sub_matches_video_stem("Show.S01E010", "Show.S01E01"));
        assert!(sub_matches_video_stem("Show.S01E01.fa", "Show.S01E01"));
        assert!(sub_matches_video_stem("Show.S01E01", "Show.S01E01"));
        assert!(sub_matches_video_stem(
            "Show.S01E01.synced.fa",
            "Show.S01E01"
        ));
        assert!(!sub_matches_video_stem("Show.S01E02.fa", "Show.S01E01"));
    }

    #[test]
    fn ignores_resolutions_and_movies() {
        assert_eq!(ep("Movie.1920x1080.mkv"), None);
        assert_eq!(ep("Movie.2023.1080p.mkv"), None);
        assert_eq!(ep("My.Holiday.Video.mkv"), None);
        assert_eq!(ep("640x480.clip.mkv"), None);
    }

    #[test]
    fn parses_multi_episode_identities_exactly() {
        assert_eq!(
            parse_episode_identity("Dexter.S04E01-12.DVDRip.zip"),
            Some(EpisodeIdentity::Range {
                season: 4,
                episode_start: 1,
                episode_end: 12
            })
        );

        assert_eq!(
            parse_episode_identity("Show.S01E01-E04.zip"),
            Some(EpisodeIdentity::Range {
                season: 1,
                episode_start: 1,
                episode_end: 4
            })
        );

        // فرم چسبیده: S01E01E02 — دو قسمت، نه فقط قسمت اول
        assert_eq!(
            parse_episode_identity("Show.S01E01E02.zip"),
            Some(EpisodeIdentity::Sequence {
                season: 1,
                episodes: vec![1, 2]
            })
        );

        assert_eq!(
            parse_episode_identity("Show.S01E01.E02.zip"),
            Some(EpisodeIdentity::Sequence {
                season: 1,
                episodes: vec![1, 2]
            })
        );

        assert_eq!(
            parse_episode_identity("Show.S02E07.zip"),
            Some(EpisodeIdentity::Single {
                season: 2,
                episode: 7
            })
        );

        assert_eq!(parse_episode_identity("collection.2023.zip"), None);
    }

    #[test]
    fn episode_identity_distinguishes_single_range_and_sequence() {
        assert_eq!(
            parse_episode_identity("Show.S1E1.1080p"),
            Some(EpisodeIdentity::Single {
                season: 1,
                episode: 1
            })
        );
        assert_eq!(
            parse_episode_identity("Show.S01E01-12"),
            Some(EpisodeIdentity::Range {
                season: 1,
                episode_start: 1,
                episode_end: 12
            })
        );
        assert_eq!(
            parse_episode_identity("Show.S01E01-E02"),
            Some(EpisodeIdentity::Range {
                season: 1,
                episode_start: 1,
                episode_end: 2
            })
        );
        assert_eq!(
            parse_episode_identity("Show.S01E01E02"),
            Some(EpisodeIdentity::Sequence {
                season: 1,
                episodes: vec![1, 2]
            })
        );
        // فهرست صریح [1, 12] با بازهٔ پیوستهٔ 1..12 یکی نیست
        assert_eq!(
            parse_episode_identity("Show.S01E01E12"),
            Some(EpisodeIdentity::Sequence {
                season: 1,
                episodes: vec![1, 12]
            })
        );
        assert_ne!(
            parse_episode_identity("Show.S01E01E12"),
            parse_episode_identity("Show.S01E01-12")
        );
        // زنجیرهٔ سه‌قسمتی نباید به دو قسمت کوتاه شود
        assert_eq!(
            parse_episode_identity("Show.S01E01E02E03"),
            Some(EpisodeIdentity::Sequence {
                season: 1,
                episodes: vec![1, 2, 3]
            })
        );
        assert_eq!(
            parse_episode_identity("Show.S01E01E02E03E04"),
            Some(EpisodeIdentity::Sequence {
                season: 1,
                episodes: vec![1, 2, 3, 4]
            })
        );
        // ترکیب زنجیرهٔ صریح و بازه پشتیبانی نمی‌شود و باید کامل رد شود
        assert_eq!(parse_episode_identity("Show.S01E01E02-03"), None);
        // E010 قسمت ۱۰ است، نه بازه ۱..۰
        assert_eq!(
            parse_episode_identity("Show.S01E010"),
            Some(EpisodeIdentity::Single {
                season: 1,
                episode: 10
            })
        );
        assert_eq!(
            parse_episode_identity("Show.2x05"),
            Some(EpisodeIdentity::Single {
                season: 2,
                episode: 5
            })
        );
        assert_eq!(parse_episode_identity("Movie.2023.1080p"), None);
        // شناسهٔ چهاررقمی پشتیبانی نمی‌شود و هرگز نباید کوتاه شود
        assert_eq!(parse_episode_identity("Show.S01E01E1000"), None);
        // بازهٔ معکوس نرمال می‌شود؛ بازهٔ یک‌عضوی همان تک‌قسمت است
        assert_eq!(
            parse_episode_identity("Show.S01E12-01"),
            Some(EpisodeIdentity::Range {
                season: 1,
                episode_start: 1,
                episode_end: 12
            })
        );
        assert_eq!(
            parse_episode_identity("Show.S01E05-05"),
            Some(EpisodeIdentity::Single {
                season: 1,
                episode: 5
            })
        );
        // تگ کیفیت با خط تیره بازه نیست
        assert_eq!(
            parse_episode_identity("Show.S01E01-720p"),
            Some(EpisodeIdentity::Single {
                season: 1,
                episode: 1
            })
        );
        assert_eq!(
            parse_episode_identity("Show.S01E01E02-720p"),
            Some(EpisodeIdentity::Sequence {
                season: 1,
                episodes: vec![1, 2]
            })
        );
    }

    #[test]
    fn malformed_range_continuations_fail_closed() {
        // نقطهٔ پایانی چهاررقمی یا خارج از پشتیبانی نباید به Single تبدیل شود.
        assert_eq!(parse_episode_identity("Show.S01E01-E1000"), None);
        assert_eq!(parse_episode_identity("Show.S01E01-1000"), None);
        // ترکیب بازه و زنجیرهٔ صریح پشتیبانی نمی‌شود.
        assert_eq!(parse_episode_identity("Show.S01E01-E02E03"), None);
        assert_eq!(parse_episode_identity("Show.S01E01-12E13"), None);
        // نشانگر صریح E بدون شمارهٔ قسمت نباید به Single/Sequence تبدیل شود.
        assert_eq!(parse_episode_identity("Show.S01E01-E"), None);
        assert_eq!(parse_episode_identity("Show.S01E01-12E"), None);
        assert_eq!(parse_episode_identity("Show.S01E01E02-E"), None);
        // پسوند متنی معتبر بعد از قسمت نباید نشانگر ناقص تلقی شود.
        assert_eq!(
            parse_episode_identity("Show.S01E01-Extended"),
            Some(EpisodeIdentity::Single {
                season: 1,
                episode: 1
            })
        );
        assert_eq!(
            parse_episode_identity("Show.S01E01E02-Extended"),
            Some(EpisodeIdentity::Sequence {
                season: 1,
                episodes: vec![1, 2]
            })
        );
        // کنترل‌ها: بازهٔ معتبر و تگ کیفیت باید مثل قبل بمانند.
        assert_eq!(
            parse_episode_identity("Show.S01E01-12"),
            Some(EpisodeIdentity::Range {
                season: 1,
                episode_start: 1,
                episode_end: 12
            })
        );
        assert_eq!(
            parse_episode_identity("Show.S01E01-720p"),
            Some(EpisodeIdentity::Single {
                season: 1,
                episode: 1
            })
        );
        assert_eq!(
            parse_episode_identity("Show.S01E01-1080p"),
            Some(EpisodeIdentity::Single {
                season: 1,
                episode: 1
            })
        );
        assert_eq!(
            parse_episode_identity("Show.S01E01-10bit"),
            Some(EpisodeIdentity::Single {
                season: 1,
                episode: 1
            })
        );
    }

    #[test]
    fn parses_season_dirs() {
        assert_eq!(parse_season_dir("Season 04"), Some(4));
        assert_eq!(parse_season_dir("Season 2"), Some(2));
        assert_eq!(parse_season_dir("S02"), Some(2));
        assert_eq!(parse_season_dir("s01"), Some(1));
        assert_eq!(parse_season_dir("فصل 1"), Some(1));
        assert_eq!(parse_season_dir("فصل01"), Some(1));
        assert_eq!(parse_season_dir("Extras"), None);
        assert_eq!(parse_season_dir("Dexter"), None);
    }

    #[test]
    fn detects_fa_markers() {
        assert!(name_suggests_fa("Movie.fa.srt"));
        assert!(name_suggests_fa("Movie.farsi.srt"));
        assert!(name_suggests_fa("Movie.Persian.srt"));
        assert!(name_suggests_fa("Movie.FA.synced.srt"));
        assert!(name_suggests_fa("زیرنویس-فارسی.srt"));
        assert!(!name_suggests_fa("Movie.english.srt"));
        // «fast» و «supernatural» نباید fa حساب شوند
        assert!(!name_suggests_fa("Movie.fastsub.srt"));
        assert!(!name_suggests_fa("Supernatural.S01E01.srt"));
        // متن آزاد (Language Tag / عنوان Track)
        assert!(text_suggests_fa("fa"));
        assert!(text_suggests_fa("fas"));
        assert!(text_suggests_fa("per"));
        assert!(text_suggests_fa("farsi"));
        assert!(text_suggests_fa("Persian Subtitle"));
        assert!(text_suggests_fa("فارسی"));
        assert!(text_suggests_fa("زبان: فارسی"));
        assert!(!text_suggests_fa("english"));
        assert!(!text_suggests_fa("ara"));
        assert!(!text_suggests_fa("Forced"));
        assert!(!text_suggests_fa("Supernatural"));
        assert!(!text_suggests_fa("SDH"));
        // عنوان ترکیبی: نشانه فارسی وسط عنوان
        assert!(text_suggests_fa("Subs: Persian / English"));
    }

    #[test]
    fn cleans_show_names() {
        assert_eq!(clean_show_name("Dexter"), "Dexter");
        assert_eq!(clean_show_name("The.Bold.Type"), "The Bold Type");
        assert_eq!(clean_show_name("Show_Name-2020"), "Show Name 2020");
        assert_eq!(clean_show_name(""), "");
        assert_eq!(clean_show_name("..."), "");
        // تگ گروه رلیز و توکن‌های فنی نباید وارد query شوند.
        assert_eq!(clean_show_name("Odd Taxi [@Anime_Hub_Network]"), "Odd Taxi");
        assert_eq!(clean_show_name("[SubsPlease] Odd Taxi - "), "Odd Taxi");
        assert_eq!(clean_show_name("Odd Taxi 1080p WEB-DL x264"), "Odd Taxi");
        // عنوان چندواژه‌ای داخل کروشه عنوان است، نه تگ رلیز.
        assert_eq!(clean_show_name("[Oshi no Ko]"), "Oshi no Ko");
        // واژه‌های عمومی عنوان نباید قربانی نویززدایی شوند.
        assert_eq!(clean_show_name("Ray Donovan"), "Ray Donovan");
        assert_eq!(clean_show_name("Web of Lies"), "Web of Lies");
        assert_eq!(clean_show_name("Odd Taxi WEB-DL 1080p"), "Odd Taxi");
    }

    #[test]
    fn extracts_series_title_for_prefix_suffix_and_release_marker_names() {
        let summer = parse_episode("[AWHT] Summer Time Render - 02 [720p]").unwrap();
        assert_eq!(
            series_title_from_stem("[AWHT] Summer Time Render - 02 [720p]", summer.token_start)
                .as_deref(),
            Some("Summer Time Render")
        );
        let kanata = parse_episode("E01@nimeCityDram.Kanata no Astra").unwrap();
        assert_eq!(
            series_title_from_stem("E01@nimeCityDram.Kanata no Astra", kanata.token_start)
                .as_deref(),
            Some("Kanata no Astra")
        );
        let odd = parse_episode("01. Odd Taxi [@Anime_Hub_Network]").unwrap();
        assert_eq!(
            series_title_from_stem("01. Odd Taxi [@Anime_Hub_Network]", odd.token_start).as_deref(),
            Some("Odd Taxi")
        );
        // نام‌های فقط SxxEyy عنوانی در خود نام ندارند.
        let plain = parse_episode("S02E05").unwrap();
        assert_eq!(series_title_from_stem("S02E05", plain.token_start), None);
        let plain_mid = parse_episode("Show.S01E01.1080p").unwrap();
        assert_eq!(
            series_title_from_stem("Show.S01E01.1080p", plain_mid.token_start).as_deref(),
            Some("Show")
        );
    }

    /// Odd Taxi — نام واقعی کاربر: شمارهٔ صفر-پیشوند + تگ گروه.
    #[test]
    fn parses_leading_episode_numbers_from_real_world_names() {
        assert_eq!(ep("01. Odd Taxi [@Anime_Hub_Network]"), Some((1, 1)));
        assert_eq!(ep("13. Odd Taxi [@Anime_Hub_Network]"), Some((1, 13)));
        assert_eq!(ep("[SubsPlease] 02. Odd Taxi [1080p]"), Some((1, 2)));
        // فرم انتهایی رایج
        assert_eq!(ep("Odd Taxi - 01"), Some((1, 1)));
        assert_eq!(ep("Odd Taxi - 12 [1080p]"), Some((1, 12)));
        assert_eq!(ep("Odd Taxi.E03"), Some((1, 3)));
        assert_eq!(ep("Odd Taxi Ep04"), Some((1, 4)));
        assert_eq!(ep("Odd Taxi 05"), Some((1, 5)));
        // الگوی ابتدای نام با نشانگر E — رایج در پک‌های انیمه
        assert_eq!(ep("E01@nimeCityDram.Kanata no Astra"), Some((1, 1)));
        assert_eq!(ep("E12@nimeCityDram.Kanata no Astra"), Some((1, 12)));
        assert_eq!(ep("Ep03 - Some Show"), Some((1, 3)));
        assert_eq!(ep("E05.Some.Show"), Some((1, 5)));
        assert_eq!(ep("Extras"), None);
        assert_eq!(ep("E1000@Group.Show"), None);
        // فیلم‌هایی که شبیه شماره‌اند نباید قسمت شوند.
        assert_eq!(ep("12.Angry.Men.1957.1080p"), None);
        assert_eq!(ep("2.Fast.2.Furious.2003.1080p"), None);
        assert_eq!(ep("Movie.2023.1080p"), None);
        assert_eq!(ep("Movie.5.1.1080p"), None);
        assert_eq!(ep("Movie - 1080p"), None);
    }

    #[test]
    fn leading_episode_identity_is_single_and_show_name_is_clean() {
        assert_eq!(
            parse_episode_identity("01. Odd Taxi [@Anime_Hub_Network]"),
            Some(EpisodeIdentity::Single {
                season: 1,
                episode: 1
            })
        );
        // الگوی فقط-شماره هرگز بازه/زنجیره نمی‌سازد؛ فرم مبهم fail-closed است.
        assert_eq!(parse_episode_identity("Odd Taxi - 01-02"), None);
    }

    /// هویت فیلم — دو رلیز متفاوت یک فیلم باید عنوان یکسان بسازند.
    #[test]
    fn parses_movie_identity_across_release_variants() {
        let base = parse_movie_identity("Movie.A.2023.1080p.BluRay.x264").unwrap();
        assert_eq!(base.title, "movie a 2023");
        assert_eq!(base.part, None);
        // رلیز دیگر همان فیلم — عنوان یکسان
        let variant = parse_movie_identity("Movie A 2023 720p WEB-DL").unwrap();
        assert_eq!(variant, base);
        // نسخهٔ Extended — جزء ندارد ولی عنوان با حذف نویز یکی می‌ماند
        let extended = parse_movie_identity("Movie.A.2023.Extended.1080p").unwrap();
        assert_eq!(extended, base);
        // فیلم متفاوت — عنوان متفاوت
        let other = parse_movie_identity("Movie.B.2023.1080p").unwrap();
        assert_ne!(other.title, base.title);
        // سال متفاوت = هویت متفاوت
        let other_year = parse_movie_identity("Movie.A.2019.1080p").unwrap();
        assert_ne!(other_year.title, base.title);
    }

    /// گروه رلیز و کدک نقطه‌دار نباید هویت فیلم را بشکنند.
    #[test]
    fn movie_identity_ignores_release_group_and_dotted_codecs() {
        let a = parse_movie_identity("Movie.A.2023.1080p.BluRay.x264-SPARKS").unwrap();
        let b = parse_movie_identity("Movie.A.2023.720p.WEB-DL.DD5.1.H.264-NTb").unwrap();
        assert_eq!(a, b);
        assert_eq!(a.title, "movie a 2023");
        // خط تیرهٔ عنوان واقعی («Spider-Man») نباید گروه رلیز تلقی شود
        let spider = parse_movie_identity("Spider-Man.2002.1080p.BluRay.x264-SPARKS").unwrap();
        assert_eq!(spider.title, "spider man 2002");
        let spider_plain = parse_movie_identity("Spider-Man.2002.1080p").unwrap();
        assert_eq!(spider_plain.title, "spider man 2002");
        // H.264/X.265 با نقطه هم نویز است، نه بخشی از عنوان
        let dotted = parse_movie_identity("Movie.A.2023.X.265-GROUP").unwrap();
        assert_eq!(dotted.title, "movie a 2023");
    }

    /// شمارهٔ جزء — سازگار بین رلیزها، متناقض = fail-closed.
    #[test]
    fn parses_movie_part_markers() {
        let p1 = parse_movie_identity("Movie.A.Part.1.2023.1080p").unwrap();
        assert_eq!(p1.part, Some(1));
        assert_eq!(p1.title, "movie a 2023");
        // فرمت دیگر همان جزء — جداکنندهٔ متفاوت
        let p1b = parse_movie_identity("Movie A Part2 2023 720p").unwrap();
        assert_eq!(p1b.part, Some(2));
        assert_ne!(p1b.part, p1.part);
        let p2 = parse_movie_identity("[Movie.A][Part 2][1080p]").unwrap();
        assert_eq!(p2.part, Some(2));
        assert_eq!(p2.title, "movie a");
        // فارسی: جزء/قسمت
        let fa = parse_movie_identity("Movie.A.جزء.2.1080p").unwrap();
        assert_eq!(fa.part, Some(2));
        let fa2 = parse_movie_identity("Movie.A.قسمت 2.1080p").unwrap();
        assert_eq!(fa2, fa);
        // دو نشانهٔ متناقض → کل هویت رد می‌شود (نشانه‌های با محتوای بین‌شان)
        assert!(parse_movie_identity("Movie.Part.1.2023.Part.2").is_none());
        // هم‌جوارِ جداکنندهٔ مشترک — همان محدودیت consume-style موجود SE_RE؛
        // نشانهٔ اول ثبت می‌شود و ورودی این‌قدر مرضی است که ریسکی نمی‌سازد
        assert_eq!(
            parse_movie_identity("Movie.Part.1.Part.2")
                .expect("نشانهٔ اول معتبر است")
                .part,
            Some(1)
        );
        // واژه‌های مشابه جزء نیستند
        assert_eq!(
            parse_movie_identity("Departed.2006.1080p").unwrap().part,
            None
        );
        assert_eq!(
            parse_movie_identity("A.Partial.History.1080p")
                .unwrap()
                .part,
            None
        );
        // عنوان خالی پس از نویززدایی → قابل‌اعتماد نیست
        assert!(parse_movie_identity("1080p.x264.5.1").is_none());
    }

    #[test]
    fn file_type_checks() {
        for n in ["a.mkv", "b.MP4", "c.WebM", "d.m2ts"] {
            assert!(is_video_file(n), "{n}");
        }
        assert!(!is_video_file("e.txt"));
        assert!(!is_video_file("f.srt"));
        assert!(is_subtitle_file("f.srt"));
        assert!(is_subtitle_file("g.ASS"));
        assert!(!is_subtitle_file("a.mkv"));
    }
}
