//! جست‌وجوی اینترنتی زیرنویس — تولید پرس‌وجوی هوشمند + آماده‌سازی Chrome.
//!
//! قراردادها:
//! - پرس‌وجو فقط از متادیتای واقعی اسکن ساخته می‌شود؛ فصل/قسمت هرگز حدس زده
//!   نمی‌شود و برای فیلم حذف می‌شود.
//! - جست‌وجو خودکار ارسال نمی‌شود: فقط یک پنجرهٔ تازهٔ Chrome باز می‌شود، متن
//!   در نوار آدرس قرار می‌گیرد و کاربر با Enter تأیید می‌کند.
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
    /// آیا Chrome واقعاً باز شد و متن در نوار آدرس قرار گرفت؟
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

/// آماده‌سازی جست‌وجو در Chrome — پنجرهٔ تازه، متن در نوار آدرس، بدون Enter.
///
/// برای Unicode (فارسی) از کلیپ‌بورد استفاده می‌شود؛ SendKeys فقط Ctrl+L/Ctrl+V
/// می‌فرستد. کلیپ‌بورد قبلی تلاش می‌شود بازگردانده شود.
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

    // یک پنجرهٔ تازه با صفحهٔ محلیِ عنوان‌دار باز می‌شود تا پنجرهٔ هدف دقیقاً
    // همان باشد و به پنجره‌های موجود کاربر دست نزنیم.
    let token = format!(
        "SubSyncSearch-{}",
        crate::subtitle::extraction::unique_probe_token()
    );
    let temp_html = std::env::temp_dir().join(format!("{token}.html"));
    let html = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{token}</title></head>\
         <body style=\"background:#111;color:#eee;font-family:sans-serif;padding:2rem\">\
         پرس‌وجو در نوار آدرس آماده است؛ برای جست‌وجو Enter را بزنید.</body></html>"
    );
    let _ = std::fs::write(&temp_html, html);
    let file_url = format!("file:///{}", temp_html.to_string_lossy().replace('\\', "/"));

    let mut command = Command::new(&chrome);
    command.args(["--new-window", &file_url]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
        .spawn()
        .map_err(|e| format!("باز کردن Google Chrome ناموفق بود: {e}"))?;

    // فرصت کوتاه برای ساخته‌شدن پنجره — سپس فقط نوار آدرس و paste.
    std::thread::sleep(Duration::from_millis(500));
    let prepared = prepare_address_bar(query, &token);
    let _ = std::fs::remove_file(&temp_html);
    if prepared {
        Ok(InternetSearchOutcome {
            query: query.to_string(),
            launched: true,
            message: "پرس‌وجو در نوار آدرس Chrome آماده است؛ برای جست‌وجو Enter را بزنید.".into(),
        })
    } else {
        let copied = copy_to_clipboard(query);
        Ok(InternetSearchOutcome {
            query: query.to_string(),
            launched: false,
            message: if copied {
                "Chrome باز شد اما آماده‌سازی نوار آدرس ممکن نشد؛ پرس‌وجو در کلیپ‌بورد کپی شد.".into()
            } else {
                "Chrome باز شد اما آماده‌سازی نوار آدرس ممکن نشد؛ پرس‌وجو را دستی وارد کنید.".into()
            },
        })
    }
}

/// فقط Ctrl+L و Ctrl+V روی پنجرهٔ Chrome — هیچ Enter/کلیکی ارسال نمی‌شود.
fn prepare_address_bar(query: &str, token: &str) -> bool {
    let script = r#"
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class SubSyncWin32 {
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);
}
"@
$old = $null
try { $old = Get-Clipboard -Raw -ErrorAction SilentlyContinue } catch { }
Set-Clipboard -Value $env:SUBSYNC_SEARCH_QUERY
$p = $null
for ($i = 0; $i -lt 24 -and -not $p; $i++) {
  $p = Get-Process chrome -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 -and $_.MainWindowTitle -like "*$env:SUBSYNC_SEARCH_TOKEN*" } | Select-Object -First 1
  if (-not $p) { Start-Sleep -Milliseconds 250 }
}
if (-not $p) { throw 'target chrome window not found' }
[SubSyncWin32]::ShowWindow($p.MainWindowHandle, 9) | Out-Null
[SubSyncWin32]::SetForegroundWindow($p.MainWindowHandle) | Out-Null
Start-Sleep -Milliseconds 350
[System.Windows.Forms.SendKeys]::SendWait('^l')
Start-Sleep -Milliseconds 200
[System.Windows.Forms.SendKeys]::SendWait('^v')
Start-Sleep -Milliseconds 250
if ($old -ne $null) { Set-Clipboard -Value $old } else { Set-Clipboard -Value '' }
"#;
    run_powershell(script, Some(query), Some(token))
}

fn copy_to_clipboard(text: &str) -> bool {
    let script = "Set-Clipboard -Value $env:SUBSYNC_SEARCH_QUERY";
    run_powershell(script, Some(text), None)
}

fn run_powershell(script: &str, query: Option<&str>, token: Option<&str>) -> bool {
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
    if let Some(token) = token {
        command.env("SUBSYNC_SEARCH_TOKEN", token);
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
}
