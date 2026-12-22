//! جست‌وجوی اینترنتی زیرنویس — تولید پرس‌وجوی هوشمند + آماده‌سازی Chrome.
//!
//! قراردادها:
//! - پرس‌وجو فقط از متادیتای واقعی اسکن ساخته می‌شود؛ فصل/قسمت هرگز حدس زده
//!   نمی‌شود و برای فیلم حذف می‌شود.
//! - جست‌وجو خودکار ارسال نمی‌شود: یک صفحهٔ محلی ساده با فرم قابل‌ویرایش باز
//!   می‌شود؛ پرس‌وجو از قبل پر و فوکوس است و کاربر با Enter یا دکمهٔ «جست‌وجو»
//!   آن را می‌فرستد. هیچ SendKeys/کلیک خودکاری روی Chrome انجام نمی‌شود.
//! - اگر Chrome نصب نباشد، هیچ مرورگر دیگری به‌صورت پنهانی باز نمی‌شود؛
//!   پرس‌وجو در کلیپ‌بورد کپی و پیام روشن برگردانده می‌شود.
//! - هیچ اسکرپینگ/کلیک خودکار/دور زدن محدودیت انجام نمی‌شود.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde::Serialize;

use crate::models::VideoEntry;
use crate::scanner::naming::{
    clean_show_name, parse_episode, parse_episode_identity, parse_movie_identity, EpisodeIdentity,
};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InternetSearchOutcome {
    pub query: String,
    /// آیا صفحهٔ جست‌وجو در Chrome واقعاً باز شد؟
    pub launched: bool,
    /// پیام کوتاه فارسی برای کاربر (موفق یا fallback).
    pub message: String,
}

/// پرس‌وجوی فارسی از متادیتای واقعی ویدیو — بدون هیچ حدس فصل/قسمت.
pub fn build_query(entry: &VideoEntry) -> String {
    let stem = Path::new(&entry.file_name)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| entry.file_name.clone());

    if let Some(identity) = parse_episode_identity(&stem) {
        let season = entry.season.unwrap_or_else(|| identity_season(&identity));
        let episode = entry.episode.unwrap_or_else(|| first_episode(&identity));
        let title = entry
            .show_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| title_from_stem(&stem));
        if title.is_empty() {
            return format!("زیرنویس فارسی قسمت {episode:02}");
        }
        if season > 1 {
            return format!("زیرنویس فارسی {title} فصل {season} قسمت {episode:02}");
        }
        return format!("زیرنویس فارسی {title} قسمت {episode:02}");
    }

    let title = parse_movie_identity(&stem)
        .map(|identity| identity.title)
        .filter(|title| !title.is_empty())
        .unwrap_or_else(|| clean_show_name(&stem));
    if title.is_empty() {
        String::from("زیرنویس فارسی")
    } else {
        format!("زیرنویس فارسی {title}")
    }
}

/// استخراج عنوان از خود نام فایل وقتی `show_name` اسکن در دسترس نیست —
/// شمارهٔ قسمت ابتدایی/انتهایی حذف می‌شود تا پرس‌وجو شماره را تکرار نکند.
fn title_from_stem(stem: &str) -> String {
    if let Some(m) = parse_episode(stem) {
        if m.token_start == 0 {
            let trimmed = stem.trim_start_matches(|ch: char| {
                ch.is_ascii_digit() || matches!(ch, '.' | '_' | '-' | ' ')
            });
            let cleaned = clean_show_name(trimmed);
            if !cleaned.is_empty() {
                return cleaned;
            }
        } else {
            let cleaned = clean_show_name(&stem[..m.token_start.min(stem.len())]);
            if !cleaned.is_empty() {
                return cleaned;
            }
        }
    }
    clean_show_name(stem)
}

fn identity_season(identity: &EpisodeIdentity) -> u32 {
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

/// مسیر Chrome از مکان‌های استاندارد ویندوز — بدون اجرای هیچ فرایندی.
pub fn chrome_path() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    for var in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
        if let Some(base) = std::env::var_os(var) {
            candidates.push(
                PathBuf::from(base)
                    .join("Google")
                    .join("Chrome")
                    .join("Application")
                    .join("chrome.exe"),
            );
        }
    }
    candidates.into_iter().find(|path| path.is_file())
}

/// باز کردن صفحهٔ محلی جست‌وجو در Chrome — فرم قابل‌ویرایش، بدون ارسال خودکار.
///
/// صفحه هیچ JavaScript و هیچ ارسال خودکاری ندارد؛ پرس‌وجو از قبل پر و
/// فوکوس است و فقط با Enter یا دکمهٔ «جست‌وجو» به موتور جست‌وجو می‌رود.
pub fn launch_chrome_with_query(query: &str) -> Result<InternetSearchOutcome, String> {
    let Some(chrome) = chrome_path() else {
        let copied = copy_to_clipboard(query);
        return Ok(InternetSearchOutcome {
            query: query.to_string(),
            launched: false,
            message: if copied {
                "Google Chrome پیدا نشد؛ پرس‌وجو در کلیپ‌بورد کپی شد. آن را در مرورگر دلخواه بچسبانید."
                    .into()
            } else {
                "Google Chrome پیدا نشد؛ پرس‌وجو آماده است اما کپی خودکار ممکن نشد.".into()
            },
        });
    };

    // فایل تا زمانی که تب جست‌وجو باز است باید بماند (reload/back)؛ صفحه‌های
    // قدیمی‌تر از یک روز در شروع جست‌وجوی بعدی پاک می‌شوند و هیچ فایلی در
    // پوشهٔ ویدیوها ساخته نمی‌شود.
    let temp_dir = std::env::temp_dir();
    cleanup_stale_search_pages(&temp_dir);
    let token = format!(
        "SubSyncSearch-{}",
        crate::subtitle::extraction::unique_probe_token()
    );
    let temp_html = temp_dir.join(format!("{token}.html"));
    std::fs::write(&temp_html, render_search_page(query))
        .map_err(|error| format!("ساخت صفحهٔ محلی جست‌وجو ناموفق بود: {error}"))?;
    let file_url = format!("file:///{}", temp_html.to_string_lossy().replace('\\', "/"));

    let mut command = Command::new(&chrome);
    command.args(["--new-window", &file_url]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    match command.spawn() {
        Ok(_) => Ok(InternetSearchOutcome {
            query: query.to_string(),
            launched: true,
            message: "صفحهٔ جست‌وجو در Chrome باز شد؛ پرس‌وجو را بررسی یا ویرایش کنید و با Enter یا دکمهٔ «جست‌وجو» بفرستید.".into(),
        }),
        Err(error) => {
            let _ = std::fs::remove_file(&temp_html);
            let copied = copy_to_clipboard(query);
            Ok(InternetSearchOutcome {
                query: query.to_string(),
                launched: false,
                message: if copied {
                    format!("باز کردن Chrome ناموفق بود ({error})؛ پرس‌وجو در کلیپ‌بورد کپی شد.")
                } else {
                    format!("باز کردن Chrome ناموفق بود ({error})؛ پرس‌وجو را دستی وارد کنید.")
                },
            })
        }
    }
}

/// پاک‌سازی صفحه‌های جست‌وجوی قدیمی‌تر از یک روز — فقط فایل‌های همین قابلیت.
/// باز کردن یک جست‌وجوی گوگل در مرورگر پیش‌فرض — یک لانچ، بدون scrape.
///
/// برای E2E قطعی، اگر `SUBSYNC_BROWSER_CAPTURE_FILE` تنظیم شده باشد URL
/// درخواستی در آن ثبت می‌شود و مرورگر واقعی باز نمی‌شود (همان الگوی fixture).
pub fn open_google_search(query: Option<&str>) -> Result<InternetSearchOutcome, String> {
    let query = query.map(str::trim).unwrap_or("");
    if query.chars().count() > 300 {
        return Err("عبارت جست‌وجو بیش از حد طولانی است.".into());
    }
    if query.chars().any(|c| c.is_control()) {
        return Err("عبارت جست‌وجو کاراکتر نامعتبر دارد.".into());
    }
    let url = if query.is_empty() {
        "https://www.google.com/".to_string()
    } else {
        format!(
            "https://www.google.com/search?q={}",
            percent_encode_query(query)
        )
    };
    if let Some(capture) = std::env::var_os("SUBSYNC_BROWSER_CAPTURE_FILE") {
        let path = PathBuf::from(capture);
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|error| format!("ثبت لانچ مرورگر ناموفق بود: {error}"))?;
        use std::io::Write;
        writeln!(file, "{url}").map_err(|error| format!("نوشتن لانچ مرورگر ناموفق بود: {error}"))?;
        return Ok(InternetSearchOutcome {
            query: query.to_string(),
            launched: true,
            message: "جست‌وجو در مرورگر باز شد.".into(),
        });
    }
    let mut command = Command::new("cmd");
    command.args(["/C", "start", "", &url]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    match command.spawn() {
        Ok(_) => Ok(InternetSearchOutcome {
            query: query.to_string(),
            launched: true,
            message: "جست‌وجو در مرورگر باز شد.".into(),
        }),
        Err(error) => {
            let copied = copy_to_clipboard(if query.is_empty() {
                "زیرنویس فارسی"
            } else {
                query
            });
            Ok(InternetSearchOutcome {
                query: query.to_string(),
                launched: false,
                message: if copied {
                    "مرورگر باز نشد؛ عبارت جست‌وجو کپی شد.".into()
                } else {
                    format!("مرورگر باز نشد ({error})؛ عبارت را دستی جست‌وجو کنید.")
                },
            })
        }
    }
}

fn percent_encode_query(value: &str) -> String {
    let mut out = String::with_capacity(value.len() * 3);
    for byte in value.as_bytes() {
        let ch = *byte as char;
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '.' | '_' | '~') {
            out.push(ch);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn cleanup_stale_search_pages(dir: &Path) {
    const STALE_AFTER: Duration = Duration::from_secs(24 * 60 * 60);
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with("SubSyncSearch-") || !name.ends_with(".html") {
            continue;
        }
        let stale = entry
            .metadata()
            .ok()
            .and_then(|metadata| metadata.modified().ok())
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|age| age > STALE_AFTER);
        if stale {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// صفحهٔ محلی جست‌وجو — پیش‌فرض‌های امن: بدون JS، بدون auto-submit، RTL.
fn render_search_page(query: &str) -> String {
    let template = r#"<!doctype html>
<html lang="fa" dir="rtl">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>جست‌وجوی زیرنویس — SubSync Studio</title>
<style>
:root { color-scheme: dark; }
* { box-sizing: border-box; }
body { margin: 0; min-height: 100vh; display: grid; place-items: center; background: #111318; color: #e7e9ee; font-family: Tahoma, "Segoe UI", sans-serif; }
main { width: min(720px, calc(100% - 2rem)); }
h1 { margin: 0 0 .5rem; font-size: 1.15rem; font-weight: 700; }
p { margin: 0 0 1rem; color: #a7adba; font-size: .85rem; line-height: 1.9; }
form { display: flex; gap: .5rem; }
input { flex: 1; min-width: 0; padding: .8rem .9rem; border: 1px solid #333845; border-radius: .65rem; background: #191c23; color: #f3f4f6; font: inherit; }
input:focus { outline: 2px solid #60a5fa; outline-offset: 1px; }
button { padding: .8rem 1.2rem; border: 0; border-radius: .65rem; background: #3b82f6; color: #fff; font: inherit; font-weight: 700; cursor: pointer; }
button:hover { background: #2563eb; }
.hint { margin-top: .85rem; margin-bottom: 0; color: #7d8492; font-size: .75rem; }
</style>
</head>
<body>
<main>
<h1>جست‌وجوی زیرنویس</h1>
<p>پرس‌وجو را بررسی یا ویرایش کنید؛ سپس با Enter یا دکمهٔ «جست‌وجو» بفرستید. جست‌وجو به‌صورت خودکار ارسال نمی‌شود.</p>
<form action="https://www.google.com/search" method="get">
<input id="query" name="q" type="search" value="__QUERY__" autofocus autocomplete="off" spellcheck="false" dir="auto" aria-label="پرس‌وجوی زیرنویس">
<button type="submit">جست‌وجو</button>
</form>
<p class="hint">این صفحه محلی است و فقط پرس‌وجوی تأییدشدهٔ شما را به موتور جست‌وجو می‌فرستد.</p>
</main>
</body>
</html>"#;
    template.replace("__QUERY__", &escape_html(query))
}

fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn copy_to_clipboard(text: &str) -> bool {
    let script = "Set-Clipboard -Value $env:SUBSYNC_SEARCH_QUERY";
    run_powershell(script, Some(text))
}

fn run_powershell(script: &str, query: Option<&str>) -> bool {
    let mut command = Command::new("powershell");
    command.args([
        "-NoProfile",
        "-NonInteractive",
        "-WindowStyle",
        "Hidden",
        "-Command",
        script,
    ]);
    if let Some(query) = query {
        command.env("SUBSYNC_SEARCH_QUERY", query);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::VideoEntry;

    fn entry(
        name: &str,
        show: Option<&str>,
        season: Option<u32>,
        episode: Option<u32>,
    ) -> VideoEntry {
        VideoEntry {
            id: name.into(),
            path: format!(r"D:\Media\{name}"),
            file_name: name.into(),
            size_bytes: 0,
            modified_ms: None,
            parent_dir: r"D:\Media".into(),
            show_name: show.map(Into::into),
            season,
            episode,
            sibling_subtitles: Vec::new(),
            analysis: None,
        }
    }

    #[test]
    fn odd_taxi_query_uses_clean_title_and_episode() {
        let e = entry(
            "01. Odd Taxi [@Anime_Hub_Network].mkv",
            Some("Odd Taxi"),
            Some(1),
            Some(1),
        );
        assert_eq!(build_query(&e), "زیرنویس فارسی Odd Taxi قسمت 01");
    }

    #[test]
    fn fallback_title_removes_leading_episode_number() {
        let e = entry(
            "01. Odd Taxi [@Anime_Hub_Network].mkv",
            None,
            Some(1),
            Some(1),
        );
        assert_eq!(build_query(&e), "زیرنویس فارسی Odd Taxi قسمت 01");
    }

    #[test]
    fn season_two_includes_season() {
        let e = entry(
            "The.Lord.of.the.Rings.S02E03.1080p.mkv",
            Some("The Lord of the Rings"),
            Some(2),
            Some(3),
        );
        assert_eq!(
            build_query(&e),
            "زیرنویس فارسی The Lord of the Rings فصل 2 قسمت 03"
        );
    }

    #[test]
    fn movie_query_omits_season_and_episode() {
        let e = entry(
            "Movie.A.2023.1080p.BluRay.x264-SPARKS.mkv",
            Some("Movies"),
            None,
            None,
        );
        assert_eq!(build_query(&e), "زیرنویس فارسی movie a 2023");
        // فیلم بدون شمارهٔ فصل/قسمت هرگز «قسمت» نمی‌گیرد.
        assert!(!build_query(&e).contains("قسمت"));
        assert!(!build_query(&e).contains("فصل"));
    }

    #[test]
    fn no_invented_episode_when_metadata_is_missing() {
        let e = entry("Some.Movie.2021.mkv", None, None, None);
        let query = build_query(&e);
        assert!(query.starts_with("زیرنویس فارسی "));
        assert!(!query.contains("قسمت"));
    }

    #[test]
    fn persian_title_is_preserved() {
        let e = entry("فیلم.جدید.2024.mkv", None, None, None);
        let query = build_query(&e);
        assert!(query.contains("فیلم"), "{query}");
    }

    #[test]
    fn search_page_is_an_editable_prefilled_form_without_auto_submit() {
        let html = render_search_page("زیرنویس فارسی Odd Taxi قسمت 01");
        assert!(html.contains(r#"action="https://www.google.com/search""#));
        assert!(html.contains(r#"method="get""#));
        assert!(html.contains(r#"name="q""#));
        assert!(html.contains(r#"type="search""#));
        assert!(html.contains(r#"value="زیرنویس فارسی Odd Taxi قسمت 01""#));
        assert!(html.contains("autofocus"), "input باید فوکوس خودکار بگیرد");
        assert!(html.contains(r#"<button type="submit">"#));
        assert!(!html.contains("__QUERY__"));
        // هیچ اسکریپت/ارسال خودکاری وجود ندارد — فقط فرم و تأیید کاربر.
        assert!(!html.to_lowercase().contains("onload"));
        assert!(!html.contains("submit()"));
    }

    #[test]
    fn search_page_escapes_metadata_instead_of_injecting_html() {
        let html = render_search_page("\"><script>alert('x')</script>&");
        assert!(!html.contains("<script>"), "پرس‌وجو نباید HTML تزریق کند");
        assert!(html.contains("&quot;&gt;&lt;script&gt;"));
        assert!(html.contains("&amp;"));
        assert!(!html.contains("__QUERY__"));
    }

    #[test]
    fn cleanup_never_removes_fresh_or_unrelated_temp_files() {
        let dir = std::env::temp_dir().join(format!(
            "subsync-search-cleanup-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let fresh = dir.join("SubSyncSearch-fresh.html");
        let unrelated = dir.join("user-file.html");
        std::fs::write(&fresh, "fresh").unwrap();
        std::fs::write(&unrelated, "keep").unwrap();

        cleanup_stale_search_pages(&dir);

        assert!(fresh.exists(), "صفحهٔ تازه نباید پاک شود");
        assert!(unrelated.exists(), "فایل نامرتبط نباید پاک شود");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
