//! ظاهر زیرنویس — تولید ASS استایل‌دار، فونت‌های نصب‌شدهٔ ویندوز و اعمال امن.
//!
//! قراردادها:
//! - SRT نمی‌تواند فونت/رنگ/خط دور/پس‌زمینه را حفظ کند؛ برای همین هرگز SRT
//!   منبع را بازنویسی نمی‌کنیم و استایل کامل را در فایل ASS جدید
//!   (`<stem>.styled.ass` یا نسخهٔ شماره‌دار) کنار ویدیو می‌نویسیم.
//! - SoftSub در MKV می‌تواند ASS را واقعاً داخل کانتینر نگه دارد؛ نسخهٔ
//!   جدید `<stem>.styled.mkv` با stream-copy ویدیو/صدا و یک Track ASS ساخته
//!   می‌شود و ویدیوی فعلی دست‌نخورده می‌ماند.
//! - MP4/MOV/WebM استایل کامل ASS را در SoftSub حفظ نمی‌کنند؛ در این حالت
//!   صریحاً همان ASS کنار ویدیو ساخته می‌شود و ویدیو تغییر نمی‌کند.
//! - هاردساب/زیرنویس تصویری قابل استایل‌دهی نیست و با پیام روشن رد می‌شود.
//! - هیچ فایل موجودی بازنویسی نمی‌شود؛ خروجی‌ها همیشه نام جدید می‌گیرند.
//! - متن فارسی هرگز معکوس نمی‌شود؛ ترتیب cueها و زمان‌ها حفظ می‌شود.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::archive::listing::is_link_or_reparse;
use crate::models::{SubtitleCue, SubtitleKind, SubtitleStream};
use crate::settings::{normalize_hex_color, SubtitleAppearance};
use crate::subtitle::encoding::{analyze_subtitle_bytes, convert_to_utf8_text};
use crate::subtitle::validation::validate_bytes_for_extension;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const REMUX_TIMEOUT: Duration = Duration::from_secs(10 * 60);
static TEMP_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum AppearanceApplyStatus {
    /// فایل ASS استایل‌دار کنار ویدیو ساخته شد (SRT/ویدیو دست‌نخورده).
    AssSidecar,
    /// نسخهٔ جدید MKV با ASS داخل کانتینر ساخته شد (ویدیوی فعلی دست‌نخورده).
    StyledVideo,
    /// مورد قابل استایل‌دهی نبود (مثلاً هاردساب یا نبود زیرنویس متنی).
    Skipped,
    /// خطای واقعی در خواندن/تبدیل/نوشتن.
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AppearanceApplyItem {
    pub video_path: String,
    pub video_file_name: String,
    pub status: AppearanceApplyStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AppearanceApplyResult {
    pub items: Vec<AppearanceApplyItem>,
}

#[derive(Debug, Clone, Default)]
pub struct AppearanceTools {
    pub ffmpeg: Option<PathBuf>,
    pub ffprobe: Option<PathBuf>,
}

/// کانتینرهایی که ASS داخل SoftSub را با استایل کامل حفظ می‌کنند.
pub fn supports_ass_embedding(extension: &str) -> bool {
    extension
        .trim_start_matches('.')
        .eq_ignore_ascii_case("mkv")
}

pub fn ass_time(ms: i64) -> String {
    let total_cs = ((ms.max(0) + 5) / 10) as u64;
    let hours = total_cs / 360_000;
    let minutes = (total_cs % 360_000) / 6_000;
    let seconds = (total_cs % 6_000) / 100;
    let centis = total_cs % 100;
    format!("{hours}:{minutes:02}:{seconds:02}.{centis:02}")
}

fn parse_ass_time(raw: &str) -> Option<i64> {
    let parts: Vec<&str> = raw.trim().split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let hours: i64 = parts[0].trim().parse().ok()?;
    let minutes: i64 = parts[1].trim().parse().ok()?;
    let (seconds_part, fraction_part) = parts[2].trim().split_once(['.', ','])?;
    let seconds: i64 = seconds_part.parse().ok()?;
    if !(0..60).contains(&minutes) || !(0..60).contains(&seconds) || hours < 0 {
        return None;
    }
    let fraction: String = fraction_part
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    if fraction.is_empty() {
        return None;
    }
    let millis = match fraction.len() {
        1 => fraction.parse::<i64>().ok()? * 100,
        2 => fraction.parse::<i64>().ok()? * 10,
        _ => fraction[..3].parse::<i64>().ok()?,
    };
    Some(((hours * 60 + minutes) * 60 + seconds) * 1000 + millis)
}

fn background_alpha(opacity: u32) -> u8 {
    let opacity = opacity.min(100);
    (((100 - opacity) * 255 + 50) / 100) as u8
}

pub fn hex_to_ass_color(hex: &str, alpha: u8) -> String {
    let normalized = normalize_hex_color(hex).unwrap_or_else(|| "#FFFFFF".into());
    let r = &normalized[1..3];
    let g = &normalized[3..5];
    let b = &normalized[5..7];
    format!("&H{alpha:02X}{b}{g}{r}")
}

fn decode_source_bytes(bytes: &[u8]) -> Result<String, String> {
    let report = analyze_subtitle_bytes(bytes);
    convert_to_utf8_text(bytes, report.kind)
        .map(|text| text.trim_start_matches('\u{feff}').to_string())
}

static SRT_TIMING_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^\s*(\d{1,2}):(\d{2}):(\d{2})[.,](\d{1,3})\s*-->\s*(\d{1,2}):(\d{2}):(\d{2})[.,](\d{1,3})",
    )
    .unwrap()
});

fn srt_parts_to_ms(parts: &regex::Captures<'_>, offset: usize) -> i64 {
    let hours: i64 = parts[offset].parse().unwrap_or(0);
    let minutes: i64 = parts[offset + 1].parse().unwrap_or(0);
    let seconds: i64 = parts[offset + 2].parse().unwrap_or(0);
    let frac = &parts[offset + 3];
    let mut millis: i64 = frac.parse().unwrap_or(0);
    if frac.len() < 3 {
        millis *= 10_i64.pow((3 - frac.len()) as u32);
    }
    ((hours * 60 + minutes) * 60 + seconds) * 1000 + millis
}

/// parse بردبارتر SRT برای فایل‌های واقعی: بعضی زیرنویس‌های فارسی خط خالی
/// داخل متن cue دارند (که SRT سخت‌گیرانه را می‌شکند). مرز cueها تایم‌کدها
/// هستند؛ شمارهٔ cue بعدی از انتهای متن قبلی حذف می‌شود و ترتیب/زمان/متن
/// (شامل خطوط خالی داخلی) حفظ می‌گردد.
fn parse_srt_text(text: &str) -> Vec<SubtitleCue> {
    let mut cues: Vec<SubtitleCue> = Vec::new();
    let mut current: Option<(i64, i64, Vec<String>)> = None;
    let finalize = |current: &mut Option<(i64, i64, Vec<String>)>, cues: &mut Vec<SubtitleCue>| {
        let Some((start, end, mut lines)) = current.take() else {
            return;
        };
        while lines.last().is_some_and(|line| line.trim().is_empty()) {
            lines.pop();
        }
        if lines.last().is_some_and(|line| {
            let trimmed = line.trim();
            !trimmed.is_empty() && trimmed.chars().all(|c| c.is_ascii_digit())
        }) {
            // شمارهٔ cue بعدی که پس از خط خالی وارد بافر شده است.
            lines.pop();
        }
        while lines.first().is_some_and(|line| line.trim().is_empty()) {
            lines.remove(0);
        }
        while lines.last().is_some_and(|line| line.trim().is_empty()) {
            lines.pop();
        }
        let cleaned = lines.join("\n");
        if !cleaned.trim().is_empty() {
            cues.push(SubtitleCue {
                start_ms: start,
                end_ms: end.max(start + 1),
                text: cleaned,
            });
        }
    };

    for raw in text.lines() {
        let line = raw.trim_end_matches('\r');
        if let Some(caps) = SRT_TIMING_RE.captures(line) {
            finalize(&mut current, &mut cues);
            let start = srt_parts_to_ms(&caps, 1);
            let end = srt_parts_to_ms(&caps, 5);
            current = Some((start, end, Vec::new()));
        } else if let Some((_, _, lines)) = current.as_mut() {
            lines.push(line.to_string());
        }
    }
    finalize(&mut current, &mut cues);
    cues
}

/// parse متن SRT با حفظ ترتیب/زمان‌ها؛ فقط فایل‌های معتبر فارسی.
pub fn parse_srt_cues(bytes: &[u8]) -> Result<Vec<SubtitleCue>, String> {
    let validation = validate_bytes_for_extension(bytes, "srt");
    if !validation.valid {
        return Err(format!(
            "زیرنویس SRT منبع معتبر نیست: {}",
            validation.error.unwrap_or_else(|| "دلیل نامشخص".into())
        ));
    }
    if !validation.has_persian {
        return Err("زیرنویس منبع متن فارسی ندارد — استایل‌دهی انجام نشد.".into());
    }
    let text = decode_source_bytes(bytes)?;
    let cues = parse_srt_text(&text);
    if cues.is_empty() {
        return Err("زیرنویس SRT منبع هیچ cueای ندارد.".into());
    }
    Ok(cues)
}

fn strip_prefix_ci<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    if line.len() >= prefix.len() && line[..prefix.len()].eq_ignore_ascii_case(prefix) {
        Some(&line[prefix.len()..])
    } else {
        None
    }
}

fn clean_ass_event_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_tag = false;
    for ch in raw.chars() {
        match ch {
            '{' => in_tag = true,
            '}' if in_tag => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.replace("\\N", "\n")
        .replace("\\n", "\n")
        .replace("\\h", " ")
        .trim()
        .to_string()
}

/// parse متن ASS/SSA منبع — تگ‌های استایل قبلی حذف و متن خالص برای build
/// جدید آماده می‌شود؛ زمان‌ها و ترتیب Dialogueها حفظ می‌شوند.
pub fn parse_ass_cues(bytes: &[u8]) -> Result<Vec<SubtitleCue>, String> {
    let validation = validate_bytes_for_extension(bytes, "ass");
    if !validation.valid {
        return Err(format!(
            "زیرنویس ASS/SSA منبع معتبر نیست: {}",
            validation.error.unwrap_or_else(|| "دلیل نامشخص".into())
        ));
    }
    if !validation.has_persian {
        return Err("زیرنویس منبع متن فارسی ندارد — استایل‌دهی انجام نشد.".into());
    }
    let text = decode_source_bytes(bytes)?;
    let mut cues = Vec::new();
    let mut in_events = false;
    let mut fields: Vec<String> = Vec::new();
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.eq_ignore_ascii_case("[events]") {
            in_events = true;
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_events = false;
            continue;
        }
        if !in_events {
            continue;
        }
        if let Some(rest) = strip_prefix_ci(line, "format:") {
            fields = rest
                .split(',')
                .map(|field| field.trim().to_ascii_lowercase())
                .collect();
            continue;
        }
        let Some(rest) = strip_prefix_ci(line, "dialogue:") else {
            continue;
        };
        let default_fields: [&str; 10] = [
            "layer", "start", "end", "style", "name", "marginl", "marginr", "marginv", "effect",
            "text",
        ];
        let fallback_fields: Vec<String>;
        let active_fields: &[String] = if fields.is_empty() {
            // Fallback امن فقط برای سازگاری؛ validator وجود Format را الزامی می‌کند.
            fallback_fields = default_fields.iter().map(|s| s.to_string()).collect();
            &fallback_fields
        } else {
            &fields
        };
        if rest.trim().is_empty() {
            continue;
        }
        let parts: Vec<&str> = rest.splitn(active_fields.len(), ',').collect();
        if parts.len() < active_fields.len() {
            continue;
        }
        let index_of = |name: &str| active_fields.iter().position(|f| f == name);
        let (Some(start_idx), Some(end_idx), Some(text_idx)) =
            (index_of("start"), index_of("end"), index_of("text"))
        else {
            continue;
        };
        let (Some(start_ms), Some(end_ms)) = (
            parse_ass_time(parts[start_idx]),
            parse_ass_time(parts[end_idx]),
        ) else {
            continue;
        };
        let raw_text = if text_idx == active_fields.len() - 1 {
            parts[text_idx].to_string()
        } else {
            parts[text_idx..].join(",")
        };
        let cleaned = clean_ass_event_text(&raw_text);
        if cleaned.is_empty() {
            continue;
        }
        cues.push(SubtitleCue {
            start_ms,
            end_ms: end_ms.max(start_ms),
            text: cleaned,
        });
    }
    if cues.is_empty() {
        return Err("هیچ دیالوگ قابل‌استفاده‌ای در زیرنویس ASS/SSA منبع پیدا نشد.".into());
    }
    Ok(cues)
}

pub fn parse_source_cues(path: &Path) -> Result<Vec<SubtitleCue>, String> {
    let bytes = fs::read(path)
        .map_err(|error| format!("خواندن زیرنویس «{}» ناموفق بود: {error}", path.display()))?;
    let ext = path
        .extension()
        .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "srt" => parse_srt_cues(&bytes),
        "ass" | "ssa" => parse_ass_cues(&bytes),
        other => Err(format!(
            "فرمت زیرنویس «.{other}» برای ساخت خروجی ASS استایل‌دار پشتیبانی نمی‌شود (فقط SRT/ASS/SSA)."
        )),
    }
}

/// ساخت کامل فایل ASS استایل‌دار — PlayRes ثابت 1920×1080، رنگ‌ها BGR،
/// BorderStyle=3 فقط وقتی پس‌زمینه واقعاً پوشش دارد.
pub fn build_styled_ass(appearance: &SubtitleAppearance, cues: &[SubtitleCue]) -> String {
    let mut a = appearance.clone();
    a.sanitized_in_place();
    let primary = hex_to_ass_color(&a.primary_color, 0x00);
    let outline = hex_to_ass_color(&a.outline_color, 0x00);
    let back = hex_to_ass_color(&a.background_color, background_alpha(a.background_opacity));
    let border_style = if a.background_opacity > 0 { 3 } else { 1 };

    let mut out = String::new();
    out.push_str("[Script Info]\n");
    out.push_str("Title: SubSync Studio Styled Persian Subtitle\n");
    out.push_str("ScriptType: v4.00+\n");
    out.push_str("WrapStyle: 0\n");
    out.push_str("ScaledBorderAndShadow: yes\n");
    out.push_str("YCbCr Matrix: TV.709\n");
    out.push_str("PlayResX: 1920\n");
    out.push_str("PlayResY: 1080\n\n");
    out.push_str("[V4+ Styles]\n");
    out.push_str("Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n");
    out.push_str(&format!(
        "Style: Default,{},{},{},{},{},{},0,0,0,0,100,100,0,0,{},{},{},{},64,64,{},1\n\n",
        a.font_name,
        a.font_size,
        primary,
        primary,
        outline,
        back,
        border_style,
        a.outline,
        a.shadow,
        a.alignment,
        a.margin_v,
    ));
    out.push_str("[Events]\n");
    out.push_str(
        "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
    );
    for cue in cues {
        let text = cue
            .text
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .replace('\n', "\\N");
        out.push_str(&format!(
            "Dialogue: 0,{},{},Default,,0,0,0,,{}\n",
            ass_time(cue.start_ms),
            ass_time(cue.end_ms),
            text
        ));
    }
    out
}

// ---------------------------------------------------------------------------
// فونت‌های نصب‌شدهٔ ویندوز
// ---------------------------------------------------------------------------

fn be_u16(bytes: &[u8]) -> Option<u16> {
    Some(u16::from_be_bytes([*bytes.first()?, *bytes.get(1)?]))
}

fn be_u32(bytes: &[u8]) -> Option<u32> {
    Some(u32::from_be_bytes([
        *bytes.first()?,
        *bytes.get(1)?,
        *bytes.get(2)?,
        *bytes.get(3)?,
    ]))
}

fn decode_utf16be(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|chunk| u16::from_be_bytes(*chunk))
        .collect();
    String::from_utf16_lossy(&units)
}

fn clean_font_name(raw: &str) -> Option<String> {
    let trimmed = raw.replace('\0', "").trim().to_string();
    if trimmed.is_empty() || trimmed.chars().count() > 64 {
        return None;
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return None;
    }
    if trimmed.chars().any(|c| {
        matches!(
            c,
            '\'' | '"' | ',' | ':' | ';' | '\\' | '/' | '%' | '`' | '='
        )
    }) {
        return None;
    }
    Some(trimmed)
}

fn parse_name_table(data: &[u8]) -> Option<String> {
    let count = be_u16(data.get(2..4)?)? as usize;
    let string_offset = be_u16(data.get(4..6)?)? as usize;
    let mut best: Option<(u32, String)> = None;
    for index in 0..count.min(4096) {
        let start = 6 + index * 12;
        let record = data.get(start..start + 12)?;
        let platform = be_u16(&record[0..2])?;
        let language = be_u16(&record[4..6])?;
        let name_id = be_u16(&record[6..8])?;
        if name_id != 1 && name_id != 16 {
            continue;
        }
        let length = be_u16(&record[8..10])? as usize;
        let offset = be_u16(&record[10..12])? as usize;
        let value_start = string_offset.checked_add(offset)?;
        let value_end = value_start.checked_add(length)?;
        let bytes = data.get(value_start..value_end)?;
        let candidate = if platform == 0 || platform == 3 {
            decode_utf16be(bytes)
        } else if platform == 1 {
            bytes.iter().map(|&b| b as char).collect::<String>()
        } else {
            String::from_utf8_lossy(bytes).into_owned()
        };
        let Some(cleaned) = clean_font_name(&candidate) else {
            continue;
        };
        let mut score = 0u32;
        if name_id == 16 {
            score += 20;
        }
        if platform == 3 {
            score += 5;
        }
        if language == 0x0409 {
            score += 5;
        }
        if best
            .as_ref()
            .is_none_or(|(best_score, _)| score > *best_score)
        {
            best = Some((score, cleaned));
        }
    }
    best.map(|(_, name)| name)
}

pub(crate) fn read_font_family(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let mut header = [0u8; 12];
    file.read_exact(&mut header).ok()?;
    let mut directory_start = 12u64;
    let num_tables;
    if &header[0..4] == b"ttcf" {
        let num_fonts = be_u32(&header[8..12])?;
        if num_fonts == 0 {
            return None;
        }
        let mut first_offset = [0u8; 4];
        file.seek(SeekFrom::Start(12)).ok()?;
        file.read_exact(&mut first_offset).ok()?;
        let font_offset = be_u32(&first_offset)? as u64;
        file.seek(SeekFrom::Start(font_offset)).ok()?;
        let mut sfnt = [0u8; 12];
        file.read_exact(&mut sfnt).ok()?;
        num_tables = be_u16(&sfnt[4..6])? as usize;
        directory_start = font_offset + 12;
    } else {
        num_tables = be_u16(&header[4..6])? as usize;
    }
    if num_tables == 0 || num_tables > 512 {
        return None;
    }
    let mut name_offset = None;
    let mut name_length = None;
    let mut record = [0u8; 16];
    for index in 0..num_tables {
        file.seek(SeekFrom::Start(directory_start + (index as u64) * 16))
            .ok()?;
        file.read_exact(&mut record).ok()?;
        if &record[0..4] == b"name" {
            name_offset = Some(be_u32(&record[8..12])? as u64);
            name_length = Some(be_u32(&record[12..16])? as usize);
            break;
        }
    }
    let offset = name_offset?;
    let length = name_length?;
    if length == 0 || length > 2 * 1024 * 1024 {
        return None;
    }
    let mut data = vec![0u8; length];
    file.seek(SeekFrom::Start(offset)).ok()?;
    file.read_exact(&mut data).ok()?;
    parse_name_table(&data)
}

fn fallback_font_name(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_string_lossy();
    let cleaned = stem.replace(['_', '-'], " ");
    let cleaned = cleaned
        .split_whitespace()
        .filter(|token| {
            !matches!(
                token.to_ascii_lowercase().as_str(),
                "regular"
                    | "bold"
                    | "italic"
                    | "oblique"
                    | "light"
                    | "medium"
                    | "semibold"
                    | "black"
                    | "thin"
                    | "book"
                    | "condensed"
                    | "narrow"
            )
        })
        .collect::<Vec<_>>()
        .join(" ");
    clean_font_name(&cleaned).or_else(|| clean_font_name(&stem))
}

pub(crate) fn font_dirs_for_scan() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(windir) = std::env::var_os("WINDIR") {
        dirs.push(PathBuf::from(windir).join("Fonts"));
    } else {
        dirs.push(PathBuf::from(r"C:\Windows\Fonts"));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(
            PathBuf::from(local)
                .join("Microsoft")
                .join("Windows")
                .join("Fonts"),
        );
    }
    dirs
}

/// اسکن پوشه‌های فونت و برگرداندن خانواده‌های یکتا — بدون وابستگی خارجی.
pub fn scan_font_families(dirs: &[PathBuf]) -> Vec<String> {
    let mut found: BTreeMap<String, String> = BTreeMap::new();
    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if !matches!(ext.as_str(), "ttf" | "otf" | "ttc" | "otc") {
                continue;
            }
            if let Some(family) = read_font_family(&path).or_else(|| fallback_font_name(&path)) {
                let key = family.to_lowercase();
                found.entry(key).or_insert(family);
            }
        }
    }
    let mut values: Vec<String> = found.into_values().collect();
    values.sort_by_key(|value| value.to_lowercase());
    values
}

static FONT_FAMILY_CACHE: LazyLock<Vec<String>> =
    LazyLock::new(|| scan_font_families(&font_dirs_for_scan()));

pub fn installed_font_families() -> Vec<String> {
    FONT_FAMILY_CACHE.clone()
}

// ---------------------------------------------------------------------------
// اعمال امن ظاهر روی خروجی‌های واقعی
// ---------------------------------------------------------------------------

struct TempWorkspace {
    path: PathBuf,
}

impl TempWorkspace {
    fn create(parent: &Path, prefix: &str) -> Result<Self, String> {
        for _ in 0..16 {
            let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|value| value.as_nanos())
                .unwrap_or_default();
            let path = parent.join(format!(
                "{prefix}{}-{nanos:x}-{counter:x}",
                std::process::id()
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self { path }),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => {
                    return Err(format!("ساخت پوشهٔ موقت ظاهر زیرنویس ناموفق بود: {error}"))
                }
            }
        }
        Err("ساخت پوشهٔ موقت یکتا برای ظاهر زیرنویس ناموفق بود.".into())
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempWorkspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn commit_new_output(
    candidate: &Path,
    parent: &Path,
    stem: &str,
    suffix: &str,
    extension: &str,
) -> Result<PathBuf, String> {
    for index in 1..=1000 {
        let filename = if index == 1 {
            format!("{stem}{suffix}.{extension}")
        } else {
            format!("{stem}{suffix}-{index}.{extension}")
        };
        let target = parent.join(filename);
        if target.exists() {
            continue;
        }
        match fs::hard_link(candidate, &target) {
            Ok(()) => return Ok(target),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => match crate::archive::placement::place_subtitle(candidate, &target) {
                Ok(_) => return Ok(target),
                Err(crate::archive::placement::PlacementError::TargetExists(_)) => continue,
                Err(error) => {
                    return Err(format!(
                        "نوشتن خروجی استایل‌دار «{}» ناموفق بود: {error}",
                        target.display()
                    ))
                }
            },
        }
    }
    Err("نام آزاد برای خروجی استایل‌دار پیدا نشد.".into())
}

fn run_child_with_deadline(
    mut child: Child,
    cancel: &AtomicBool,
    timeout: Duration,
    label: &str,
) -> Result<(), String> {
    let mut stderr_pipe = child
        .stderr
        .take()
        .ok_or_else(|| format!("{label}: لولهٔ خطای ابزار باز نشد"))?;
    let stderr_reader = std::thread::spawn(move || {
        let mut value = String::new();
        let _ = stderr_pipe.read_to_string(&mut value);
        value
    });
    let deadline = Instant::now() + timeout;
    let status = loop {
        if cancel.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            drop(stderr_reader);
            return Err("عملیات ظاهر زیرنویس لغو شد.".into());
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(80));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                drop(stderr_reader);
                return Err(format!("{label} بیش از زمان مجاز طول کشید."));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                drop(stderr_reader);
                return Err(format!("{label}: انتظار برای ابزار ناموفق بود: {error}"));
            }
        }
    };
    let stderr = stderr_reader.join().unwrap_or_default();
    if !status.success() {
        let detail = stderr
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .take(4)
            .collect::<Vec<_>>()
            .join(" | ");
        return Err(if detail.is_empty() {
            format!(
                "{label}: ابزار با کد خروج {} شکست خورد.",
                status.code().unwrap_or(-1)
            )
        } else {
            format!("{label} ناموفق بود: {detail}")
        });
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn remux_styled_mkv(
    ffmpeg: &Path,
    ffprobe: &Path,
    video: &Path,
    styled_ass: &Path,
    replace_stream_index: u32,
    original_subtitle_count: usize,
    candidate: &Path,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let spec_index = original_subtitle_count.saturating_sub(1);
    let spec = spec_index.to_string();
    let mut command = Command::new(ffmpeg);
    command.args(["-nostdin", "-hide_banner", "-loglevel", "error", "-n", "-i"]);
    command.arg(video);
    command.arg("-i").arg(styled_ass);
    command.args(["-map", "0"]);
    command.arg("-map");
    command.arg(format!("-0:{replace_stream_index}"));
    command.args([
        "-map",
        "1:0",
        "-map_metadata",
        "0",
        "-map_chapters",
        "0",
        "-c",
        "copy",
    ]);
    command.arg(format!("-c:s:{spec}")).arg("ass");
    command
        .arg(format!("-metadata:s:s:{spec}"))
        .arg("language=fas");
    command
        .arg(format!("-metadata:s:s:{spec}"))
        .arg("title=Persian (Styled)");
    command.arg(format!("-disposition:s:{spec}")).arg("default");
    command.arg(candidate);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let child = command
        .spawn()
        .map_err(|error| format!("اجرای FFmpeg برای ساخت خروجی MKV ناموفق بود: {error}"))?;
    run_child_with_deadline(child, cancel, REMUX_TIMEOUT, "ساخت خروجی MKV استایل‌دار")?;

    let streams = crate::media::ffprobe::probe_subtitle_streams(ffprobe, candidate, cancel)
        .map_err(|error| {
            format!(
                "بازبینی خروجی استایل‌دار با FFprobe ناموفق بود: {}",
                error.message()
            )
        })?;
    if streams.len() != original_subtitle_count {
        return Err(format!(
            "بازبینی خروجی استایل‌دار ناموفق بود: انتظار {} زیرنویس، اما {} پیدا شد.",
            original_subtitle_count,
            streams.len()
        ));
    }
    let Some(new_stream) = streams.iter().max_by_key(|stream| stream.stream_index) else {
        return Err("بازبینی خروجی استایل‌دار: هیچ زیرنویسی پیدا نشد.".into());
    };
    if new_stream.kind != SubtitleKind::Text
        || !new_stream.codec_name.eq_ignore_ascii_case("ass")
        || !new_stream.persian_candidate
    {
        return Err("بازبینی خروجی استایل‌دار ناموفق بود: Track نهایی ASS فارسی معتبر نیست.".into());
    }
    Ok(())
}

struct SidecarSource {
    path: PathBuf,
    synced: bool,
}

fn find_sidecar_source(video: &Path) -> Option<SidecarSource> {
    let stem = video.file_stem()?.to_string_lossy().to_string();
    let parent = video.parent()?;
    let inspection = crate::subsource::plan::inspect_persian_sidecars(video).ok()?;
    let parseable = |path: &Path| {
        let ext = path
            .extension()
            .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        matches!(ext.as_str(), "srt" | "ass" | "ssa")
    };
    let valid: Vec<PathBuf> = inspection
        .valid
        .into_iter()
        .filter(|path| parseable(path))
        .collect();
    if valid.is_empty() {
        return None;
    }
    let exact_name = format!("{stem}.srt").to_lowercase();
    let synced = valid
        .iter()
        .find(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().to_lowercase() == exact_name)
                .unwrap_or(false)
        })
        .cloned()
        .or_else(|| {
            valid
                .iter()
                .find(|path| crate::output_naming::is_synced_sidecar_path(video, path))
                .cloned()
        });
    if let Some(path) = synced {
        return Some(SidecarSource { path, synced: true });
    }
    let path = valid.into_iter().next()?;
    // فقط فایل‌های داخل همان پوشه؛ inspect_persian_sidecars همین را تضمین می‌کند.
    let _ = parent;
    Some(SidecarSource {
        path,
        synced: false,
    })
}

fn select_embedded_persian_text_stream(streams: &[SubtitleStream]) -> Option<&SubtitleStream> {
    streams
        .iter()
        .filter(|stream| {
            stream.kind == SubtitleKind::Text
                && (stream.persian_candidate || stream.persian_confirmed)
        })
        .max_by_key(|stream| {
            let synced_bonus = stream
                .title
                .as_deref()
                .map(|title| title.to_lowercase().contains("synced"))
                .unwrap_or(false) as u32;
            (synced_bonus, stream.stream_index)
        })
}

fn failed_item(
    video: &Path,
    status: AppearanceApplyStatus,
    reason: impl Into<String>,
) -> AppearanceApplyItem {
    AppearanceApplyItem {
        video_path: video.to_string_lossy().into_owned(),
        video_file_name: video
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| video.to_string_lossy().into_owned()),
        status,
        output_path: None,
        format: None,
        reason: Some(reason.into()),
    }
}

fn apply_one(
    video: &Path,
    appearance: &SubtitleAppearance,
    tools: &AppearanceTools,
    cancel: &AtomicBool,
) -> AppearanceApplyItem {
    if cancel.load(Ordering::SeqCst) {
        return failed_item(video, AppearanceApplyStatus::Skipped, "عملیات لغو شد.");
    }
    let meta = match fs::symlink_metadata(video) {
        Ok(meta) => meta,
        Err(error) => {
            return failed_item(
                video,
                AppearanceApplyStatus::Failed,
                format!("فایل ویدیو در دسترس نیست: {error}"),
            )
        }
    };
    if !meta.is_file() || is_link_or_reparse(&meta) {
        return failed_item(
            video,
            AppearanceApplyStatus::Failed,
            "ویدیو باید فایل معمولی و بدون symlink/reparse باشد.",
        );
    }
    let Some(parent) = video.parent().filter(|path| !path.as_os_str().is_empty()) else {
        return failed_item(
            video,
            AppearanceApplyStatus::Failed,
            "پوشهٔ والد ویدیو مشخص نیست.",
        );
    };
    let Some(stem) = video.file_stem().map(|s| s.to_string_lossy().into_owned()) else {
        return failed_item(
            video,
            AppearanceApplyStatus::Failed,
            "نام فایل ویدیو معتبر نیست.",
        );
    };
    let ext = video
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();

    let probe = tools
        .ffprobe
        .as_ref()
        .map(|ffprobe| crate::media::ffprobe::probe_subtitle_streams(ffprobe, video, cancel));
    let streams: &[SubtitleStream] = match probe.as_ref() {
        Some(Ok(streams)) => streams.as_slice(),
        _ => &[],
    };
    let probe_error = match probe.as_ref() {
        Some(Err(error)) => Some(error.message()),
        None => Some("ابزار FFprobe در دسترس نیست".into()),
        _ => None,
    };

    let sidecar = find_sidecar_source(video);
    let embedded = select_embedded_persian_text_stream(streams);
    let embedded_is_synced = embedded
        .and_then(|stream| stream.title.as_deref())
        .map(|title| title.to_lowercase().contains("synced"))
        .unwrap_or(false);
    let prefer_embedded = embedded.is_some() && (embedded_is_synced || sidecar.is_none());

    if prefer_embedded {
        let stream = embedded.expect("checked above");
        let Some(ffmpeg) = tools.ffmpeg.as_ref() else {
            return failed_item(
                video,
                AppearanceApplyStatus::Failed,
                "ابزار FFmpeg برای استخراج زیرنویس داخلی در دسترس نیست.",
            );
        };
        let extract_ws = match TempWorkspace::create(&std::env::temp_dir(), "subsync-style-") {
            Ok(ws) => ws,
            Err(error) => return failed_item(video, AppearanceApplyStatus::Failed, error),
        };
        let srt_path = match crate::subtitle::extraction::extract_track_to_temp(
            ffmpeg,
            video,
            stream.stream_index,
            extract_ws.path(),
            cancel,
        ) {
            Ok((path, _validation)) => path,
            Err(error) => {
                return failed_item(
                    video,
                    AppearanceApplyStatus::Failed,
                    format!("استخراج زیرنویس داخلی ناموفق بود: {}", error.message()),
                )
            }
        };
        let cues = match fs::read(&srt_path)
            .map_err(|error| format!("خواندن زیرنویس استخراج‌شده ناموفق بود: {error}"))
            .and_then(|bytes| parse_srt_cues(&bytes))
        {
            Ok(cues) => cues,
            Err(error) => return failed_item(video, AppearanceApplyStatus::Failed, error),
        };
        let ass_text = build_styled_ass(appearance, &cues);

        if supports_ass_embedding(&ext) {
            let Some(ffprobe) = tools.ffprobe.as_ref() else {
                return failed_item(
                    video,
                    AppearanceApplyStatus::Failed,
                    "ابزار FFprobe برای بازبینی خروجی MKV در دسترس نیست.",
                );
            };
            let remux_ws = match TempWorkspace::create(parent, ".subsync-style-") {
                Ok(ws) => ws,
                Err(error) => return failed_item(video, AppearanceApplyStatus::Failed, error),
            };
            let styled_ass = remux_ws.path().join("styled.ass");
            if let Err(error) = fs::write(&styled_ass, ass_text.as_bytes()) {
                return failed_item(
                    video,
                    AppearanceApplyStatus::Failed,
                    format!("نوشتن ASS موقت ناموفق بود: {error}"),
                );
            }
            let candidate = remux_ws.path().join("styled-candidate.mkv");
            let original_subtitle_count = streams.len();
            if let Err(error) = remux_styled_mkv(
                ffmpeg,
                ffprobe,
                video,
                &styled_ass,
                stream.stream_index,
                original_subtitle_count,
                &candidate,
                cancel,
            ) {
                return failed_item(video, AppearanceApplyStatus::Failed, error);
            }
            match commit_new_output(&candidate, parent, &stem, ".styled", "mkv") {
                Ok(target) => {
                    return AppearanceApplyItem {
                        video_path: video.to_string_lossy().into_owned(),
                        video_file_name: video
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                        status: AppearanceApplyStatus::StyledVideo,
                        output_path: Some(target.to_string_lossy().into_owned()),
                        format: Some("mkv".into()),
                        reason: Some(
                            "نسخهٔ جدید MKV با زیرنویس ASS استایل‌دار ساخته شد؛ ویدیوی فعلی و Trackهای دیگر دست‌نخورده ماندند."
                                .into(),
                        ),
                    }
                }
                Err(error) => return failed_item(video, AppearanceApplyStatus::Failed, error),
            }
        }

        // کانتینر غیر MKV: ASS را داخل SoftSub با استایل کامل نمی‌توان حفظ کرد.
        let ass_candidate = extract_ws.path().join("styled-candidate.ass");
        if let Err(error) = fs::write(&ass_candidate, ass_text.as_bytes()) {
            return failed_item(
                video,
                AppearanceApplyStatus::Failed,
                format!("نوشتن ASS موقت ناموفق بود: {error}"),
            );
        }
        return match commit_new_output(&ass_candidate, parent, &stem, ".styled", "ass") {
            Ok(target) => AppearanceApplyItem {
                video_path: video.to_string_lossy().into_owned(),
                video_file_name: video
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                status: AppearanceApplyStatus::AssSidecar,
                output_path: Some(target.to_string_lossy().into_owned()),
                format: Some("ass".into()),
                reason: Some(format!(
                    "کانتینر «.{ext}» استایل کامل ASS را در SoftSub پشتیبانی نمی‌کند؛ فایل ASS کنار ویدیو ساخته شد و ویدیو تغییر نکرد."
                )),
            },
            Err(error) => failed_item(video, AppearanceApplyStatus::Failed, error),
        };
    }

    if let Some(sidecar) = sidecar {
        let cues = match parse_source_cues(&sidecar.path) {
            Ok(cues) => cues,
            Err(error) => return failed_item(video, AppearanceApplyStatus::Failed, error),
        };
        // منبع ASS/SSA ممکن است از قبل استایل داشته باشد؛ متن/زمان‌ها حفظ و
        // استایل جدید اعمال می‌شود. منبع هرگز تغییر نمی‌کند.
        let ass_text = build_styled_ass(appearance, &cues);
        let ws = match TempWorkspace::create(&std::env::temp_dir(), "subsync-style-") {
            Ok(ws) => ws,
            Err(error) => return failed_item(video, AppearanceApplyStatus::Failed, error),
        };
        let candidate = ws.path().join("styled-candidate.ass");
        if let Err(error) = fs::write(&candidate, ass_text.as_bytes()) {
            return failed_item(
                video,
                AppearanceApplyStatus::Failed,
                format!("نوشتن ASS موقت ناموفق بود: {error}"),
            );
        }
        return match commit_new_output(&candidate, parent, &stem, ".styled", "ass") {
            Ok(target) => AppearanceApplyItem {
                video_path: video.to_string_lossy().into_owned(),
                video_file_name: video
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                status: AppearanceApplyStatus::AssSidecar,
                output_path: Some(target.to_string_lossy().into_owned()),
                format: Some("ass".into()),
                reason: Some(if sidecar.synced {
                    "فایل SRT/زیرنویس فعلی دست‌نخورده ماند؛ استایل کامل در فایل ASS کنار ویدیو ذخیره شد."
                        .into()
                } else {
                    "زیرنویس منبع دست‌نخورده ماند؛ نسخهٔ ASS استایل‌دار جدید کنار ویدیو ساخته شد."
                        .into()
                }),
            },
            Err(error) => failed_item(video, AppearanceApplyStatus::Failed, error),
        };
    }

    let has_image_subtitle = streams
        .iter()
        .any(|stream| stream.kind == SubtitleKind::Image);
    if has_image_subtitle {
        return failed_item(
            video,
            AppearanceApplyStatus::Skipped,
            "این ویدیو زیرنویس تصویری/هاردساب دارد؛ ظاهر آن پس از حک‌شدن در تصویر قابل تغییر نیست.",
        );
    }
    if let Some(error) = probe_error {
        return failed_item(
            video,
            AppearanceApplyStatus::Failed,
            format!(
                "بررسی زیرنویس‌های داخلی ممکن نشد و زیرنویس کناری قابل استایل‌دهی هم پیدا نشد: {error}"
            ),
        );
    }
    failed_item(
        video,
        AppearanceApplyStatus::Skipped,
        "زیرنویس متنی قابل استایل‌دهی پیدا نشد؛ ابتدا زیرنویس را بازیابی کنید.",
    )
}

/// خروجی پیش‌نمایش ASS — دقیقاً همان ASS ای که مسیر خروجی استایل‌دار می‌سازد.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SubtitlePreviewAss {
    pub ass: String,
    pub cue_count: usize,
    pub source_kind: String,
    pub source_label: String,
}

fn valid_preview_hint(video: &Path, hint: &Path) -> Option<PathBuf> {
    let meta = fs::symlink_metadata(hint).ok()?;
    if !meta.is_file() || is_link_or_reparse(&meta) {
        return None;
    }
    let ext = hint
        .extension()
        .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if !matches!(ext.as_str(), "srt" | "ass" | "ssa") {
        return None;
    }
    let video_parent = video.parent()?;
    let hint_parent = hint.parent()?;
    let same_parent = video_parent
        .canonicalize()
        .ok()
        .zip(hint_parent.canonicalize().ok())
        .is_some_and(|(a, b)| {
            a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
        });
    same_parent.then(|| hint.to_path_buf())
}

/// ساخت ASS پیش‌نمایش از همان مسیر منبع استایل‌دهی (sidecar/internal) — خروجی
/// SRT/ASS اصلی دست‌نخورده می‌ماند و متن/زمان‌ها با همان مولد خروجی واقعی
/// (`build_styled_ass`) به ASS تبدیل می‌شوند.
pub fn build_preview_ass(
    video: &Path,
    subtitle_hint: Option<&Path>,
    appearance: &SubtitleAppearance,
    tools: &AppearanceTools,
    cancel: &AtomicBool,
) -> Result<SubtitlePreviewAss, String> {
    if cancel.load(Ordering::SeqCst) {
        return Err("ساخت پیش‌نمایش لغو شد.".into());
    }
    let meta = fs::symlink_metadata(video)
        .map_err(|error| format!("فایل ویدیو در دسترس نیست: {error}"))?;
    if !meta.is_file() || is_link_or_reparse(&meta) {
        return Err("ویدیو باید فایل معمولی و بدون symlink/reparse باشد.".into());
    }

    let make = |cues: &[crate::models::SubtitleCue],
                source_kind: &str,
                source_label: String|
     -> SubtitlePreviewAss {
        SubtitlePreviewAss {
            ass: build_styled_ass(appearance, cues),
            cue_count: cues.len(),
            source_kind: source_kind.to_string(),
            source_label,
        }
    };

    if let Some(hint) = subtitle_hint.and_then(|hint| valid_preview_hint(video, hint)) {
        let cues = parse_source_cues(&hint)?;
        let ext = hint
            .extension()
            .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let label = hint
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| hint.to_string_lossy().into_owned());
        return Ok(make(&cues, &ext, label));
    }

    let probe = tools
        .ffprobe
        .as_ref()
        .map(|ffprobe| crate::media::ffprobe::probe_subtitle_streams(ffprobe, video, cancel));
    let streams: &[SubtitleStream] = match probe.as_ref() {
        Some(Ok(streams)) => streams.as_slice(),
        _ => &[],
    };
    let sidecar = find_sidecar_source(video);
    let embedded = select_embedded_persian_text_stream(streams);
    let embedded_is_synced = embedded
        .and_then(|stream| stream.title.as_deref())
        .map(|title| title.to_lowercase().contains("synced"))
        .unwrap_or(false);
    let prefer_embedded = embedded.is_some() && (embedded_is_synced || sidecar.is_none());

    if prefer_embedded {
        let stream = embedded.expect("checked above");
        let ffmpeg = tools.ffmpeg.as_ref().ok_or_else(|| {
            String::from("ابزار FFmpeg برای استخراج زیرنویس داخلی در دسترس نیست.")
        })?;
        let workspace = TempWorkspace::create(&std::env::temp_dir(), "subsync-preview-sub-")?;
        let srt_path = crate::subtitle::extraction::extract_track_to_temp(
            ffmpeg,
            video,
            stream.stream_index,
            workspace.path(),
            cancel,
        )
        .map_err(|error| {
            format!(
                "استخراج زیرنویس داخلی برای پیش‌نمایش ناموفق بود: {}",
                error.message()
            )
        })?
        .0;
        let cues = fs::read(&srt_path)
            .map_err(|error| format!("خواندن زیرنویس استخراج‌شده ناموفق بود: {error}"))
            .and_then(|bytes| parse_srt_cues(&bytes))?;
        let label = stream
            .title
            .clone()
            .filter(|title| !title.trim().is_empty())
            .unwrap_or_else(|| format!("embedded stream {}", stream.stream_index));
        return Ok(make(&cues, "embedded", label));
    }

    if let Some(sidecar) = sidecar {
        let cues = parse_source_cues(&sidecar.path)?;
        let ext = sidecar
            .path
            .extension()
            .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let label = sidecar
            .path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| sidecar.path.to_string_lossy().into_owned());
        return Ok(make(&cues, &ext, label));
    }

    if streams
        .iter()
        .any(|stream| stream.kind == SubtitleKind::Image)
    {
        return Err(String::from(
            "این ویدیو زیرنویس تصویری/هاردساب دارد؛ زیرنویس قابل پیش‌نمایش یا استایل‌دهی پیدا نشد.",
        ));
    }
    Err(String::from(
        "زیرنویس متنی قابل پیش‌نمایش برای این ویدیو پیدا نشد.",
    ))
}

/// اعمال امن ظاهر روی ویدیوهای داده‌شده. هیچ فایل موجودی بازنویسی نمی‌شود؛
/// خطای هر ویدیو در همان آیتم گزارش می‌شود تا بقیه ادامه یابند.
pub fn apply_to_videos(
    videos: &[PathBuf],
    appearance: &SubtitleAppearance,
    tools: &AppearanceTools,
    cancel: &AtomicBool,
) -> AppearanceApplyResult {
    let mut normalized = appearance.clone();
    normalized.sanitized_in_place();
    let items = videos
        .iter()
        .map(|video| apply_one(video, &normalized, tools, cancel))
        .collect();
    AppearanceApplyResult { items }
}

// ---------------------------------------------------------------------------
// تست‌ها
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "subsync-appearance-{tag}-{}-{}",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    const SRT_FA: &str = "1\r\n00:00:01,000 --> 00:00:04,000\r\nسلام دنیا\r\nخط دوم\r\n\r\n2\r\n00:00:05,500 --> 00:00:07,250\r\nپایان\r\n";

    #[test]
    fn color_conversion_is_bgr_and_opacity_alpha_is_inverted() {
        assert_eq!(hex_to_ass_color("#FF0000", 0x00), "&H000000FF");
        assert_eq!(hex_to_ass_color("#00FF00", 0x00), "&H0000FF00");
        assert_eq!(hex_to_ass_color("#0000FF", 0x00), "&H00FF0000");
        assert_eq!(hex_to_ass_color("#FFFFFF", 0x00), "&H00FFFFFF");
        assert_eq!(background_alpha(100), 0);
        assert_eq!(background_alpha(0), 255);
        assert_eq!(background_alpha(65), 89);
        assert!(normalize_hex_color("#abc123").is_some());
        assert!(normalize_hex_color("#GGGGGG").is_none());
    }

    #[test]
    fn generated_ass_contains_supported_style_and_preserves_persian_timing_order() {
        let cues = parse_srt_cues(SRT_FA.as_bytes()).unwrap();
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0].start_ms, 1000);
        assert_eq!(cues[0].end_ms, 4000);
        assert_eq!(cues[1].start_ms, 5500);
        assert_eq!(cues[1].end_ms, 7250);
        assert_eq!(cues[0].text, "سلام دنیا\nخط دوم");

        let appearance = SubtitleAppearance {
            font_name: "Vazirmatn".into(),
            font_size: 64,
            primary_color: "#FFCC00".into(),
            outline_color: "#112233".into(),
            outline: 4,
            shadow: 1,
            background_color: "#000000".into(),
            background_opacity: 50,
            alignment: 2,
            margin_v: 80,
        };
        let ass = build_styled_ass(&appearance, &cues);
        assert!(ass.contains("PlayResX: 1920"));
        assert!(ass.contains("PlayResY: 1080"));
        assert!(ass.contains("Style: Default,Vazirmatn,64,"));
        assert!(ass.contains("&H0000CCFF"), "primary BGR: {ass}");
        assert!(ass.contains("&H00332211"), "outline BGR: {ass}");
        assert!(
            ass.contains("BorderStyle=3") || ass.contains(",3,4,1,2,64,64,80,1"),
            "{ass}"
        );
        assert!(ass.contains("Dialogue: 0,0:00:01.00,0:00:04.00,Default,,0,0,0,,سلام دنیا\\Nخط دوم"));
        assert!(ass.contains("Dialogue: 0,0:00:05.50,0:00:07.25,Default,,0,0,0,,پایان"));
        // ترتیب و متن فارسی دست‌نخورده (بدون معکوس‌سازی دستی)
        let first = ass.find("سلام دنیا").unwrap();
        let second = ass.find("پایان").unwrap();
        assert!(first < second);
    }

    #[test]
    fn zero_background_opacity_uses_normal_outline_style() {
        let cues = parse_srt_cues(SRT_FA.as_bytes()).unwrap();
        let appearance = SubtitleAppearance {
            background_opacity: 0,
            ..Default::default()
        };
        let ass = build_styled_ass(&appearance, &cues);
        assert!(ass.contains(",1,3,0,2,64,64,56,1"), "{ass}");
        assert!(!ass.contains(",3,3,0,2,64,64,56,1"));
    }

    #[test]
    fn invalid_appearance_values_are_sanitized_before_generation() {
        let cues = parse_srt_cues(SRT_FA.as_bytes()).unwrap();
        let appearance = SubtitleAppearance {
            font_name: "bad,name".into(),
            font_size: 999,
            primary_color: "nope".into(),
            outline_color: "#GGGGGG".into(),
            outline: 99,
            shadow: 99,
            background_color: "".into(),
            background_opacity: 999,
            alignment: 99,
            margin_v: 9999,
        };
        let ass = build_styled_ass(&appearance, &cues);
        assert!(ass.contains("Style: Default,Tahoma,160,"));
        assert!(ass.contains("&H00FFFFFF"));
        assert!(ass.contains("&H00000000"));
        assert!(ass.contains(",10,10,9,64,64,400,1"), "{ass}");
        let mut loaded = appearance;
        loaded.sanitized_in_place();
        assert_eq!(loaded.font_name, "Tahoma");
        assert_eq!(loaded.primary_color, "#FFFFFF");
        assert_eq!(loaded.outline, 10);
        assert_eq!(loaded.background_opacity, 100);
        assert_eq!(loaded.alignment, 9);
    }

    #[test]
    fn preview_ass_uses_same_generator_and_leaves_srt_and_video_untouched() {
        let dir = temp_dir("preview-ass");
        let video = dir.join("Show.S01E01.mkv");
        fs::write(&video, b"video-bytes").unwrap();
        let srt_path = dir.join("Show.S01E01.fa.srt");
        let srt_before = SRT_FA.as_bytes().to_vec();
        fs::write(&srt_path, &srt_before).unwrap();
        let appearance = SubtitleAppearance {
            font_name: "Vazirmatn".into(),
            font_size: 66,
            primary_color: "#FFCC00".into(),
            outline_color: "#112233".into(),
            outline: 4,
            shadow: 1,
            background_color: "#000000".into(),
            background_opacity: 55,
            alignment: 2,
            margin_v: 70,
        };
        let tools = AppearanceTools::default();
        let cancel = AtomicBool::new(false);
        let preview =
            build_preview_ass(&video, Some(&srt_path), &appearance, &tools, &cancel).unwrap();
        let expected = build_styled_ass(&appearance, &parse_srt_cues(&srt_before).unwrap());
        assert_eq!(preview.ass, expected);
        assert_eq!(preview.cue_count, 2);
        assert_eq!(preview.source_kind, "srt");
        assert_eq!(preview.source_label, "Show.S01E01.fa.srt");
        assert_eq!(fs::read(&srt_path).unwrap(), srt_before);
        assert_eq!(fs::read(&video).unwrap(), b"video-bytes");

        // بدون hint هم از همین sidecar کنار ویدیو استفاده می‌شود.
        let from_sidecar = build_preview_ass(&video, None, &appearance, &tools, &cancel).unwrap();
        assert_eq!(from_sidecar.ass, expected);
        assert_eq!(from_sidecar.cue_count, 2);

        // ASS واقعی: محتوای همان فایل ASS مبنای ساخت خروجی با ظاهر جاری است.
        let ass_path = dir.join("Show.S01E01.fa.ass");
        fs::write(&ass_path, &expected).unwrap();
        let ass_preview =
            build_preview_ass(&video, Some(&ass_path), &appearance, &tools, &cancel).unwrap();
        assert_eq!(ass_preview.source_kind, "ass");
        assert_eq!(ass_preview.cue_count, 2);
        assert!(ass_preview.ass.contains("Style: Default,Vazirmatn,66,"));
        assert!(ass_preview.ass.contains("سلام دنیا"));
        // لغو صریح پیش از کار
        let cancelled = AtomicBool::new(true);
        assert!(
            build_preview_ass(&video, Some(&srt_path), &appearance, &tools, &cancelled).is_err()
        );
        // هاردساب/بدون منبع → خطای روشن، بدون خواندن مسیر دلخواه
        let outside = std::env::temp_dir().join("outside-preview-hint.srt");
        fs::write(&outside, &srt_before).unwrap();
        let no_source_video = dir.join("Empty.mkv");
        fs::write(&no_source_video, b"x").unwrap();
        assert!(build_preview_ass(
            &no_source_video,
            Some(&outside),
            &appearance,
            &tools,
            &cancel
        )
        .is_err());
        let _ = fs::remove_file(&outside);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parser_tolerates_real_world_blank_lines_inside_cue_text() {
        let srt = "1\r\n00:00:01,000 --> 00:00:05,000\r\nسلام\r\n\r\n\r\nخط دوم پس از فاصله\r\n\r\n2\r\n00:00:06,000 --> 00:00:08,000\r\nپایان\r\n";
        let cues = parse_srt_cues(srt.as_bytes()).unwrap();
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0].start_ms, 1000);
        assert_eq!(cues[0].end_ms, 5000);
        assert!(cues[0].text.contains("سلام"));
        assert!(cues[0].text.contains("خط دوم پس از فاصله"));
        assert_eq!(cues[1].start_ms, 6000);
        assert_eq!(cues[1].text, "پایان");
    }

    #[test]
    fn parse_ass_source_strips_old_override_tags_and_keeps_order_timing() {
        let ass = "[Script Info]\nScriptType: v4.00+\n\n[V4+ Styles]\nFormat: Name, Fontname\nStyle: Default,Arial\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:02.00,0:00:04.50,Default,,0,0,0,,{\\b1}سلام{\\b0}\\Nدنیا\nComment: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,ignored\nDialogue: 0,0:00:08.00,0:00:09.25,Default,,0,0,0,,پایان\n";
        let cues = parse_ass_cues(ass.as_bytes()).unwrap();
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0].start_ms, 2000);
        assert_eq!(cues[0].end_ms, 4500);
        assert_eq!(cues[0].text, "سلام\nدنیا");
        assert_eq!(cues[1].start_ms, 8000);
        assert_eq!(cues[1].end_ms, 9250);
    }

    #[test]
    fn non_persian_or_invalid_sources_are_rejected() {
        let latin = "1\n00:00:01,000 --> 00:00:02,000\nhello\n";
        assert!(parse_srt_cues(latin.as_bytes()).is_err());
        assert!(parse_ass_cues(b"not ass").is_err());
        assert!(parse_source_cues(Path::new("D:/x/file.vtt")).is_err());
    }

    #[test]
    fn sidecar_apply_creates_versioned_ass_and_never_touches_srt_or_video() {
        let dir = temp_dir("sidecar");
        let video = dir.join("Show.S01E01.mkv");
        let srt = dir.join("Show.S01E01.srt");
        fs::write(&video, b"ORIGINAL-VIDEO").unwrap();
        fs::write(&srt, SRT_FA.as_bytes()).unwrap();
        let cancel = AtomicBool::new(false);
        let appearance = SubtitleAppearance::default();

        let first = apply_to_videos(
            std::slice::from_ref(&video),
            &appearance,
            &AppearanceTools::default(),
            &cancel,
        );
        assert_eq!(first.items.len(), 1);
        assert_eq!(first.items[0].status, AppearanceApplyStatus::AssSidecar);
        let first_path = PathBuf::from(first.items[0].output_path.clone().unwrap());
        assert_eq!(first_path.file_name().unwrap(), "Show.S01E01.styled.ass");
        let ass = fs::read_to_string(&first_path).unwrap();
        assert!(ass.contains("سلام دنیا"));
        assert!(ass.contains("Fontname") || ass.contains("Style: Default,Tahoma,56,"));
        assert_eq!(fs::read(&video).unwrap(), b"ORIGINAL-VIDEO");
        assert_eq!(fs::read(&srt).unwrap(), SRT_FA.as_bytes());

        let second = apply_to_videos(
            std::slice::from_ref(&video),
            &appearance,
            &AppearanceTools::default(),
            &cancel,
        );
        let second_path = PathBuf::from(second.items[0].output_path.clone().unwrap());
        assert_eq!(second_path.file_name().unwrap(), "Show.S01E01.styled-2.ass");
        assert!(first_path.exists() && second_path.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_source_or_image_only_is_reported_non_editable_without_output() {
        let dir = temp_dir("nosource");
        let video = dir.join("HardSub.S01E01.mkv");
        fs::write(&video, b"VIDEO").unwrap();
        let cancel = AtomicBool::new(false);
        let result = apply_to_videos(
            std::slice::from_ref(&video),
            &SubtitleAppearance::default(),
            &AppearanceTools::default(),
            &cancel,
        );
        assert_ne!(result.items[0].status, AppearanceApplyStatus::AssSidecar);
        assert_ne!(result.items[0].status, AppearanceApplyStatus::StyledVideo);
        assert!(result.items[0].output_path.is_none());
        assert!(!dir.join("HardSub.S01E01.styled.ass").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn container_capability_is_explicit_for_softsub_formats() {
        assert!(supports_ass_embedding("mkv"));
        assert!(supports_ass_embedding(".MKV"));
        assert!(!supports_ass_embedding("mp4"));
        assert!(!supports_ass_embedding("mov"));
        assert!(!supports_ass_embedding("webm"));
        assert_eq!(ass_time(0), "0:00:00.00");
        assert_eq!(ass_time(3_723_456), "1:02:03.46");
        assert_eq!(parse_ass_time("1:02:03.46"), Some(3_723_460));
    }

    fn minimal_ttf_with_family(family: &str) -> Vec<u8> {
        let mut name_table = Vec::new();
        let utf16: Vec<u8> = family
            .encode_utf16()
            .flat_map(|unit| unit.to_be_bytes())
            .collect();
        name_table.extend_from_slice(&0u16.to_be_bytes()); // format
        name_table.extend_from_slice(&1u16.to_be_bytes()); // count
        name_table.extend_from_slice(&18u16.to_be_bytes()); // stringOffset (6 + 12)
        name_table.extend_from_slice(&3u16.to_be_bytes()); // platform Windows
        name_table.extend_from_slice(&1u16.to_be_bytes()); // encoding Unicode BMP
        name_table.extend_from_slice(&0x0409u16.to_be_bytes()); // en-US
        name_table.extend_from_slice(&1u16.to_be_bytes()); // nameID family
        name_table.extend_from_slice(&(utf16.len() as u16).to_be_bytes());
        name_table.extend_from_slice(&0u16.to_be_bytes());
        name_table.extend_from_slice(&utf16);

        let mut font = Vec::new();
        font.extend_from_slice(&0x0001_0000u32.to_be_bytes()); // sfnt version
        font.extend_from_slice(&1u16.to_be_bytes()); // numTables
        font.extend_from_slice(&[0u8; 6]); // search hints
        font.extend_from_slice(b"name");
        font.extend_from_slice(&0u32.to_be_bytes()); // checksum
        font.extend_from_slice(&28u32.to_be_bytes()); // offset (12 + 16)
        font.extend_from_slice(&(name_table.len() as u32).to_be_bytes());
        font.extend_from_slice(&name_table);
        font
    }

    #[test]
    fn font_scanner_reads_family_name_and_falls_back_cleanly() {
        let dir = temp_dir("fonts");
        fs::write(dir.join("Vazir.ttf"), minimal_ttf_with_family("Vazirmatn")).unwrap();
        fs::write(dir.join("Broken-Bold.otf"), b"not-a-font").unwrap();
        let families = scan_font_families(std::slice::from_ref(&dir));
        assert!(families.contains(&"Vazirmatn".to_string()), "{families:?}");
        assert!(families.contains(&"Broken".to_string()), "{families:?}");
        let _ = fs::remove_dir_all(&dir);
    }

    /// تست زندهٔ ffmpeg/ffprobe (فقط `--ignored`) — MKV SoftSub واقعی با ASS
    /// استایل‌دار remux می‌شود و MP4 به ASS کناری صریح برمی‌گردد.
    #[test]
    #[ignore]
    fn live_softsub_mkv_embeds_ass_and_mp4_falls_back_to_explicit_ass_sidecar() {
        let install_dir = PathBuf::from(r"C:\ProgramData\SubSync Studio\data\tools\ffmpeg");
        let ffmpeg = if install_dir.join("ffmpeg.exe").is_file() {
            install_dir.join("ffmpeg.exe")
        } else {
            crate::tools::resolve_tool_path("ffmpeg", &Default::default()).expect("ffmpeg در PATH")
        };
        let ffprobe = if install_dir.join("ffprobe.exe").is_file() {
            install_dir.join("ffprobe.exe")
        } else {
            crate::tools::resolve_tool_path("ffprobe", &Default::default())
                .expect("ffprobe در PATH")
        };
        let dir = temp_dir("live-softsub");
        let srt = dir.join("fixture.srt");
        fs::write(&srt, SRT_FA).unwrap();
        let make_video = |name: &str, args: &[&str]| {
            let mut cmd = Command::new(&ffmpeg);
            cmd.args(["-y", "-f", "lavfi", "-i", "color=c=black:s=320x240:d=2"])
                .args(["-f", "lavfi", "-i", "sine=d=2"])
                .arg("-i")
                .arg(&srt)
                .args(["-map", "0:v", "-map", "1:a", "-map", "2:s"])
                .args(["-metadata:s:s:0", "language=fas"])
                .args(["-metadata:s:s:0", "title=Persian (Synced)"])
                .args(args)
                .arg(dir.join(name))
                .stdout(Stdio::null())
                .stderr(Stdio::piped());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(CREATE_NO_WINDOW);
            }
            let out = cmd.output().expect("ffmpeg");
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
        };
        make_video(
            "Movie.mkv",
            &["-c:v", "mpeg4", "-q:v", "7", "-c:a", "aac", "-c:s", "srt"],
        );
        make_video(
            "Movie.mp4",
            &[
                "-c:v", "mpeg4", "-q:v", "7", "-c:a", "aac", "-c:s", "mov_text",
            ],
        );

        let cancel = AtomicBool::new(false);
        let tools = AppearanceTools {
            ffmpeg: Some(ffmpeg.clone()),
            ffprobe: Some(ffprobe.clone()),
        };
        let appearance = SubtitleAppearance {
            primary_color: "#00FF00".into(),
            background_opacity: 55,
            ..Default::default()
        };

        let mkv = dir.join("Movie.mkv");
        let mkv_before = fs::read(&mkv).unwrap();
        let result = apply_to_videos(std::slice::from_ref(&mkv), &appearance, &tools, &cancel);
        assert_eq!(result.items.len(), 1);
        assert_eq!(
            result.items[0].status,
            AppearanceApplyStatus::StyledVideo,
            "{:?}",
            result.items[0]
        );
        assert_eq!(
            fs::read(&mkv).unwrap(),
            mkv_before,
            "منبع MKV نباید تغییر کند"
        );
        let styled = PathBuf::from(result.items[0].output_path.clone().unwrap());
        assert!(styled.is_file());
        let streams = crate::media::ffprobe::probe_subtitle_streams(&ffprobe, &styled, &cancel)
            .expect("probe styled");
        assert_eq!(streams.len(), 1);
        assert_eq!(streams[0].codec_name.to_ascii_lowercase(), "ass");
        assert!(streams[0].persian_candidate);
        // استخراج ASS از خروجی واقعی و بررسی حفظ متن/استایل
        let extracted = dir.join("extracted.ass");
        let mut cmd = Command::new(&ffmpeg);
        cmd.args(["-y", "-loglevel", "error", "-i"])
            .arg(&styled)
            .args(["-map", "0:s:0", "-c:s", "copy"])
            .arg(&extracted);
        let out = cmd.output().expect("extract");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let ass_text = fs::read_to_string(&extracted).unwrap();
        assert!(ass_text.contains("سلام دنیا"));
        assert!(ass_text.contains("&H0000FF00"), "{ass_text}");
        assert!(ass_text.contains("Style: Default,Tahoma"), "{ass_text}");

        let mp4 = dir.join("Movie.mp4");
        let mp4_before = fs::read(&mp4).unwrap();
        let mp4_result = apply_to_videos(std::slice::from_ref(&mp4), &appearance, &tools, &cancel);
        assert_eq!(
            mp4_result.items[0].status,
            AppearanceApplyStatus::AssSidecar
        );
        assert_eq!(fs::read(&mp4).unwrap(), mp4_before, "MP4 نباید تغییر کند");
        let sidecar = PathBuf::from(mp4_result.items[0].output_path.clone().unwrap());
        assert_eq!(sidecar.file_name().unwrap(), "Movie.styled.ass");
        assert!(fs::read_to_string(&sidecar).unwrap().contains("سلام دنیا"));
        let _ = fs::remove_dir_all(&dir);
    }
}
