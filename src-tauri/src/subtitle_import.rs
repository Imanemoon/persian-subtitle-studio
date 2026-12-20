//! افزودن زیرنویس ارائه‌شده توسط کاربر — فایل، پوشه یا ZIP.
//!
//! قراردادهای امنیتی:
//! - هیچ فایل اصلی/ZIP بازنویسی نمی‌شود؛ همهٔ ورودی‌ها به یک workspace موقت
//!   کپی/نرمال‌سازی می‌شوند و با Drop پاک می‌شوند.
//! - ZIP هرگز مسیر عضو را روی دیسک بازنمی‌سازد: مسیرها اعتبارسنجی می‌شوند،
//!   سپس بایت‌ها با نام امن تولیدی در workspace نوشته می‌شوند (Zip Slip بی‌اثر).
//! - سقف تعداد/حجم عضو، رد symlink/reparse، رد آرشیو تودرتو و رد فرمت ناشناخته.
//! - تطبیق فقط با هویت قسمت/فیلم انجام می‌شود؛ ابهام = بدون حدس.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::archive::types::{MAX_ARCHIVE_MEMBERS, MAX_ARCHIVE_UNPACKED_BYTES, MAX_SUBTITLE_BYTES};
use crate::models::VideoEntry;
use crate::scanner::naming::{
    clean_show_name, file_extension, is_subtitle_file, parse_episode, parse_episode_identity,
    parse_movie_identity, EpisodeIdentity, SUBTITLE_EXTENSIONS,
};

const WORKSPACE_PREFIX: &str = "subsync-import-";
const MAX_FOLDER_DEPTH: usize = 4;
const MAX_FOLDER_FILES: usize = 2000;

/// پیشوند «شمارهٔ قسمت در ابتدای نام» — برای جدا کردن عنوان واقعی پس از
/// شماره در نام‌هایی مثل `01. Show` یا `[Group] 01 - Show`.
static LEADING_EPISODE_PREFIX_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^\s*(?:\[[^\]]*\]\s*)?\d{1,3}\s*[._\-]\s*").unwrap());

/// بستهٔ چندقسمتی بدون الگوی SxxExx — مثل `Odd Taxi E1-13` یا `Show EP01-13`.
/// این‌ها هرگز به قسمت اول نسبت داده نمی‌شوند؛ فقط به‌عنوان بستهٔ مبهم گزارش
/// می‌شوند تا کاربر بداند چرا خودکار استفاده نشد.
static RANGE_PACK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|[\s._\-])e(?:p|pisode)?\s*(\d{1,3})\s*[-–—]\s*(?:e)?(\d{1,3})\s*$")
        .unwrap()
});

/// یک زیرنویس پذیرفته‌شده — مسیر workspace (UTF-8) + نام اصلی برای تطبیق.
#[derive(Debug, Clone)]
pub struct ImportedSubtitle {
    /// مسیر فایل نرمال‌شده در workspace موقت.
    pub path: PathBuf,
    /// نام اصلی فایل/عضو ZIP — فقط برای استخراج هویت قسمت/فیلم.
    pub original_name: String,
    /// برچسب قابل‌نمایش منبع (مسیر فایل یا «archive.zip:member.srt»).
    pub source_label: String,
}

/// مجموعهٔ واردشده + مالکیت workspace موقت (با Drop پاک می‌شود).
#[derive(Debug)]
pub struct ImportedSet {
    pub items: Vec<ImportedSubtitle>,
    pub warnings: Vec<String>,
    workspace: Option<PathBuf>,
    /// مجموع بایت‌های واقعی نوشته‌شده — سقف ضد decompression bomb.
    total_bytes: u64,
}

impl Drop for ImportedSet {
    fn drop(&mut self) {
        if let Some(root) = self.workspace.take() {
            if let Err(err) = std::fs::remove_dir_all(&root) {
                crate::logging::warn(
                    "pipeline",
                    &format!("پاک‌سازی workspace زیرنویس واردشده ناموفق بود: {err}"),
                );
            }
        }
    }
}

/// نتیجهٔ تطبیق یک ویدیو با زیرنویس‌های واردشده.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportMatch {
    Matched {
        path: PathBuf,
        source_label: String,
    },
    Ambiguous {
        candidates: Vec<String>,
        reason: String,
    },
    NoMatch,
}

/// جمع‌آوری امن فایل/پوشه/ZIP و ساخت کپی UTF-8 در workspace.
pub fn collect_sources(paths: &[String], cancel: &AtomicBool) -> Result<ImportedSet, String> {
    let root = std::env::temp_dir().join(format!(
        "{WORKSPACE_PREFIX}{}",
        crate::subtitle::extraction::unique_probe_token()
    ));
    std::fs::create_dir_all(&root)
        .map_err(|err| format!("ساخت workspace زیرنویس واردشده: {err}"))?;

    let mut set = ImportedSet {
        items: Vec::new(),
        warnings: Vec::new(),
        workspace: Some(root.clone()),
        total_bytes: 0,
    };
    let mut counter = 0usize;

    for raw in paths {
        if cancel.load(Ordering::SeqCst) {
            return Err(String::from("افزودن زیرنویس لغو شد"));
        }
        let path = PathBuf::from(raw.trim());
        if !path.is_absolute() {
            set.warnings
                .push(format!("مسیر «{raw}» مطلق نیست — نادیده گرفته شد"));
            continue;
        }
        let meta = match std::fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(_) => {
                set.warnings
                    .push(format!("مسیر «{raw}» پیدا نشد — نادیده گرفته شد"));
                continue;
            }
        };
        if crate::archive::listing::is_link_or_reparse(&meta) {
            set.warnings.push(format!(
                "«{raw}» پیوند/Reparse است — به دلایل امنیتی نادیده گرفته شد"
            ));
            continue;
        }

        if meta.is_dir() {
            collect_folder(&path, &root, &mut counter, cancel, &mut set)?;
        } else if meta.is_file() {
            let ext = file_extension(&path.to_string_lossy());
            if ext == "zip" {
                collect_zip(&path, &root, &mut counter, cancel, &mut set)?;
            } else if is_subtitle_file(&path.to_string_lossy()) {
                add_bytes_from_file(&path, &root, &mut counter, &mut set)?;
            } else {
                set.warnings.push(format!(
                    "«{raw}» فرمت پشتیبانی‌شده‌ای ندارد (srt/ass/ssa/vtt یا zip)"
                ));
            }
        } else {
            set.warnings.push(format!(
                "«{raw}» فایل یا پوشهٔ معمولی نیست — نادیده گرفته شد"
            ));
        }
    }

    if set.items.is_empty() {
        set.warnings.push(String::from(
            "هیچ زیرنویس فارسی معتبری در منابع انتخاب‌شده پیدا نشد.",
        ));
    }
    Ok(set)
}

fn collect_folder(
    dir: &Path,
    root: &Path,
    counter: &mut usize,
    cancel: &AtomicBool,
    set: &mut ImportedSet,
) -> Result<(), String> {
    let mut seen = 0usize;
    for entry in WalkDir::new(dir)
        .max_depth(MAX_FOLDER_DEPTH)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
    {
        if cancel.load(Ordering::SeqCst) {
            return Err(String::from("افزودن زیرنویس لغو شد"));
        }
        if entry.depth() == 0 {
            continue;
        }
        let meta = match std::fs::symlink_metadata(entry.path()) {
            Ok(meta) => meta,
            Err(_) => continue,
        };
        if crate::archive::listing::is_link_or_reparse(&meta) {
            set.warnings.push(format!(
                "«{}» پیوند/Reparse است — رد شد",
                entry.path().display()
            ));
            continue;
        }
        if meta.is_dir() {
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        seen += 1;
        if seen > MAX_FOLDER_FILES {
            set.warnings.push(format!(
                "پوشهٔ «{}» بیش از {} فایل دارد — بقیه نادیده گرفته شد",
                dir.display(),
                MAX_FOLDER_FILES
            ));
            break;
        }
        if is_subtitle_file(&entry.path().to_string_lossy()) {
            add_bytes_from_file(entry.path(), root, counter, set)?;
        }
    }
    Ok(())
}

fn collect_zip(
    zip_path: &Path,
    root: &Path,
    counter: &mut usize,
    cancel: &AtomicBool,
    set: &mut ImportedSet,
) -> Result<(), String> {
    let file = std::fs::File::open(zip_path)
        .map_err(|err| format!("باز کردن ZIP «{}» ناموفق بود: {err}", zip_path.display()))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|err| format!("ZIP «{}» معتبر نیست: {err}", zip_path.display()))?;
    if archive.len() > MAX_ARCHIVE_MEMBERS {
        return Err(format!(
            "ZIP «{}» بیش از حد عضو دارد ({} عضو)",
            zip_path.display(),
            archive.len()
        ));
    }

    let mut total: u64 = 0;
    let mut accepted = 0usize;
    let mut rejected_paths = 0usize;
    for index in 0..archive.len() {
        if cancel.load(Ordering::SeqCst) {
            return Err(String::from("افزودن زیرنویس لغو شد"));
        }
        let mut member = archive
            .by_index(index)
            .map_err(|err| format!("خواندن عضو ZIP ناموفق بود: {err}"))?;
        if member.is_dir() {
            continue;
        }
        let member_name = member.name().to_string();
        // اعتبارسنجی مسیر — حتی با اینکه مسیر عضو را بازنمی‌سازیم.
        if crate::archive::listing::validate_member_path(&member_name).is_err() {
            rejected_paths += 1;
            continue;
        }
        let ext = file_extension(&member_name);
        if ext == "zip" {
            set.warnings
                .push(format!("آرشیو تودرتو «{member_name}» در ZIP رد شد"));
            continue;
        }
        if !SUBTITLE_EXTENSIONS.contains(&ext.as_str()) {
            continue;
        }
        if member.size() > MAX_SUBTITLE_BYTES {
            set.warnings
                .push(format!("عضو «{member_name}» بیش از حد بزرگ است — رد شد"));
            continue;
        }
        total = total
            .checked_add(member.size())
            .ok_or_else(|| String::from("جمع حجم اعضای ZIP سرریز کرد"))?;
        if total > MAX_ARCHIVE_UNPACKED_BYTES {
            return Err(format!(
                "حجم بازشدهٔ ZIP «{}» از حد مجاز بیشتر است",
                zip_path.display()
            ));
        }
        let mut bytes = Vec::new();
        member
            .by_ref()
            .take(MAX_SUBTITLE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|err| format!("خواندن عضو «{member_name}» ناموفق بود: {err}"))?;
        if bytes.len() as u64 > MAX_SUBTITLE_BYTES {
            set.warnings
                .push(format!("عضو «{member_name}» بیش از حد بزرگ است — رد شد"));
            continue;
        }
        let source_label = format!("{}:{member_name}", zip_path.display());
        if store_subtitle(
            &bytes,
            &ext,
            &member_name,
            &source_label,
            root,
            counter,
            set,
        )? {
            accepted += 1;
        }
    }
    if rejected_paths > 0 {
        set.warnings.push(format!(
            "{} عضو ZIP مسیر ناامن داشت و رد شد",
            rejected_paths
        ));
    }
    if accepted == 0 {
        set.warnings.push(format!(
            "در ZIP «{}» زیرنویس فارسی معتبری پیدا نشد",
            zip_path.display()
        ));
    }
    Ok(())
}

fn add_bytes_from_file(
    path: &Path,
    root: &Path,
    counter: &mut usize,
    set: &mut ImportedSet,
) -> Result<(), String> {
    let meta = std::fs::symlink_metadata(path)
        .map_err(|err| format!("خواندن متادیتای «{}» ناموفق بود: {err}", path.display()))?;
    if !meta.is_file() || crate::archive::listing::is_link_or_reparse(&meta) {
        return Ok(());
    }
    if meta.len() > MAX_SUBTITLE_BYTES {
        set.warnings
            .push(format!("«{}» بیش از حد بزرگ است — رد شد", path.display()));
        return Ok(());
    }
    let bytes = std::fs::read(path)
        .map_err(|err| format!("خواندن «{}» ناموفق بود: {err}", path.display()))?;
    let ext = file_extension(&path.to_string_lossy());
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| String::from("subtitle"));
    let source_label = path.to_string_lossy().into_owned();
    let _ = store_subtitle(&bytes, &ext, &name, &source_label, root, counter, set)?;
    Ok(())
}

/// اعتبارسنجی + نرمال‌سازی cp1256 + نوشتن کپی UTF-8 در workspace.
/// خروجی `true` یعنی زیرنویس فارسی معتبر پذیرفته شد.
fn store_subtitle(
    bytes: &[u8],
    ext: &str,
    original_name: &str,
    source_label: &str,
    root: &Path,
    counter: &mut usize,
    set: &mut ImportedSet,
) -> Result<bool, String> {
    if !SUBTITLE_EXTENSIONS.contains(&ext) {
        return Ok(false);
    }
    let validation = crate::subtitle::validation::validate_bytes_for_extension(bytes, ext);
    if !validation.valid || !validation.has_persian {
        set.warnings.push(format!(
            "«{source_label}» زیرنویس فارسی معتبری نیست — رد شد ({})",
            validation.error.unwrap_or_else(|| String::from("نامشخص"))
        ));
        return Ok(false);
    }
    let normalized = crate::subtitle::encoding::convert_windows1256_if_needed(bytes)
        .map(|text| text.into_bytes())
        .unwrap_or_else(|| bytes.to_vec());
    // سقف مجموع بایت واقعی — حتی اگر ZIP اندازهٔ اعلامی کمتری داده باشد.
    set.total_bytes = set
        .total_bytes
        .checked_add(normalized.len() as u64)
        .ok_or_else(|| String::from("جمع حجم زیرنویس‌های واردشده سرریز کرد"))?;
    if set.total_bytes > MAX_ARCHIVE_UNPACKED_BYTES {
        return Err(format!(
            "حجم کل زیرنویس‌های واردشده از حد مجاز ({} MiB) بیشتر است",
            MAX_ARCHIVE_UNPACKED_BYTES / (1024 * 1024)
        ));
    }

    *counter += 1;
    let safe_name = format!("import-{:05}.{ext}", *counter);
    let dest = root.join(safe_name);
    std::fs::write(&dest, &normalized)
        .map_err(|err| format!("نوشتن زیرنویس واردشده در workspace: {err}"))?;
    set.items.push(ImportedSubtitle {
        path: dest,
        original_name: original_name.to_string(),
        source_label: source_label.to_string(),
    });
    Ok(true)
}

/// یک تطبیق مطمئن از ZIP محلی کنار ویدیو (کشف خودکار پیش از کارهای سنگین).
#[derive(Debug, Clone)]
pub struct LocalZipMatch {
    pub video_path: String,
    pub subtitle: ImportedSubtitle,
}

/// ابهام تطبیق ZIP محلی — هیچ عضوی استخراج/استفاده نمی‌شود.
#[derive(Debug, Clone)]
pub struct LocalZipAmbiguity {
    pub video_path: String,
    pub candidates: Vec<String>,
    pub reason: String,
}

/// نتیجهٔ کشف زیرنویس‌های فارسی داخل ZIPهای محلی پوشهٔ ویدیوها.
///
/// فقط عضوهایی که با یک ویدیو تطبیق مطمئن دارند و اعتبارسنجی فارسی را رد
/// کرده‌اند در workspace موقت نوشته می‌شوند؛ اعضای نامرتبط یا مبهم هرگز
/// استخراج نمی‌شوند. workspace با Drop پاک می‌شود.
#[derive(Debug)]
pub struct LocalZipDiscovery {
    pub matches: Vec<LocalZipMatch>,
    pub ambiguities: Vec<LocalZipAmbiguity>,
    pub warnings: Vec<String>,
    workspace: Option<PathBuf>,
    total_bytes: u64,
}

impl Drop for LocalZipDiscovery {
    fn drop(&mut self) {
        if let Some(root) = self.workspace.take() {
            if let Err(err) = std::fs::remove_dir_all(&root) {
                crate::logging::warn(
                    "pipeline",
                    &format!("پاک‌سازی workspace زیرنویس محلی ناموفق بود: {err}"),
                );
            }
        }
    }
}

#[derive(Debug, Clone)]
struct LocalZipMember {
    archive_path: PathBuf,
    member_path: String,
    ext: String,
    source_label: String,
}

const MAX_LOCAL_ZIPS_PER_DIR: usize = 32;

/// کشف امن زیرنویس‌های فارسی از ZIPهای موجود در همان پوشهٔ هر ویدیو.
///
/// - فقط ZIPهای سطح همان پوشه (نه زیرپوشه‌ها) بررسی می‌شوند و لینک/Reparse رد
///   می‌شود؛ آرشیوهای بزرگ/خراب فقط هشدار می‌دهند و مانع بقیه نمی‌شوند.
/// - مسیر اعضای ناامن با همان `validate_member_path` رد می‌شود؛ مسیر عضو
///   هرگز برای نوشتن روی دیسک استفاده نمی‌شود.
/// - فقط عضوِ تطبیق‌یافته و معتبر (UTF-8/cp1256 فارسی) خوانده/اعتبارسنجی و
///   نوشته می‌شود؛ نامرتبط یا مبهم هرگز استخراج نمی‌شود.
pub fn discover_local_zip_subtitles(
    videos: &[VideoEntry],
    cancel: &AtomicBool,
) -> Result<LocalZipDiscovery, String> {
    let mut discovery = LocalZipDiscovery {
        matches: Vec::new(),
        ambiguities: Vec::new(),
        warnings: Vec::new(),
        workspace: None,
        total_bytes: 0,
    };
    if videos.is_empty() {
        return Ok(discovery);
    }

    let mut members_by_dir: std::collections::HashMap<String, Vec<LocalZipMember>> =
        std::collections::HashMap::new();
    let mut inspected_dirs: std::collections::HashSet<String> = std::collections::HashSet::new();
    for video in videos {
        if cancel.load(Ordering::SeqCst) {
            return Err(String::from("عملیات لغو شد"));
        }
        let Some(parent) = Path::new(&video.path).parent() else {
            continue;
        };
        let dir_key = local_dir_key(parent);
        if !inspected_dirs.insert(dir_key.clone()) {
            continue;
        }
        let members = inspect_local_zip_dir(parent, cancel, &mut discovery.warnings)?;
        members_by_dir.insert(dir_key, members);
    }

    let mut extracted_by_label: std::collections::HashMap<String, PathBuf> =
        std::collections::HashMap::new();
    for video in videos {
        if cancel.load(Ordering::SeqCst) {
            return Err(String::from("عملیات لغو شد"));
        }
        let Some(parent) = Path::new(&video.path).parent() else {
            continue;
        };
        let dir_key = local_dir_key(parent);
        let Some(members) = members_by_dir.get(&dir_key) else {
            continue;
        };
        if members.is_empty() {
            continue;
        }
        let proxies: Vec<ImportedSubtitle> = members
            .iter()
            .map(|member| ImportedSubtitle {
                path: PathBuf::new(),
                original_name: member.member_path.clone(),
                source_label: member.source_label.clone(),
            })
            .collect();
        match match_subtitle(video, &proxies) {
            ImportMatch::NoMatch => {}
            ImportMatch::Matched { source_label, .. } => {
                let Some(member) = members.iter().find(|m| m.source_label == source_label) else {
                    continue;
                };
                let Some(bytes) =
                    read_and_validate_member(member, cancel, &mut discovery.warnings)?
                else {
                    continue;
                };
                let dest =
                    extract_local_member(&mut discovery, member, &bytes, &mut extracted_by_label)?;
                discovery.matches.push(LocalZipMatch {
                    video_path: video.path.clone(),
                    subtitle: ImportedSubtitle {
                        path: dest,
                        original_name: member.member_path.clone(),
                        source_label: member.source_label.clone(),
                    },
                });
            }
            ImportMatch::Ambiguous { candidates, .. } => {
                // فقط کاندیداهای نام‌تطبیق‌خورده اعتبارسنجی می‌شوند؛ اگر پس از
                // اعتبارسنجی فارسی دقیقاً یکی بماند، همان یکی مطمئن است.
                let mut valid: Vec<(&LocalZipMember, Vec<u8>)> = Vec::new();
                for label in &candidates {
                    let Some(member) = members.iter().find(|m| &m.source_label == label) else {
                        continue;
                    };
                    if let Some(bytes) =
                        read_and_validate_member(member, cancel, &mut discovery.warnings)?
                    {
                        valid.push((member, bytes));
                    }
                }
                match valid.len() {
                    0 => {}
                    1 => {
                        let (member, bytes) = &valid[0];
                        let dest = extract_local_member(
                            &mut discovery,
                            member,
                            bytes,
                            &mut extracted_by_label,
                        )?;
                        discovery.matches.push(LocalZipMatch {
                            video_path: video.path.clone(),
                            subtitle: ImportedSubtitle {
                                path: dest,
                                original_name: member.member_path.clone(),
                                source_label: member.source_label.clone(),
                            },
                        });
                    }
                    _ => discovery.ambiguities.push(LocalZipAmbiguity {
                        video_path: video.path.clone(),
                        candidates: valid
                            .iter()
                            .map(|(member, _)| member.source_label.clone())
                            .collect(),
                        reason: format!(
                            "{} زیرنویس فارسی معتبر هم‌قسمت در ZIP محلی پیدا شد — برای جلوگیری از انتخاب اشتباه خودکار استفاده نشد",
                            valid.len()
                        ),
                    }),
                }
            }
        }
    }
    Ok(discovery)
}

fn local_dir_key(dir: &Path) -> String {
    let unified = dir.to_string_lossy().replace('/', "\\");
    if cfg!(windows) {
        unified.to_lowercase()
    } else {
        unified
    }
}

fn inspect_local_zip_dir(
    dir: &Path,
    cancel: &AtomicBool,
    warnings: &mut Vec<String>,
) -> Result<Vec<LocalZipMember>, String> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Ok(Vec::new());
    };
    let mut zips: Vec<PathBuf> = Vec::new();
    for entry in read.flatten() {
        if cancel.load(Ordering::SeqCst) {
            return Err(String::from("عملیات لغو شد"));
        }
        let path = entry.path();
        if file_extension(&path.to_string_lossy()) != "zip" {
            continue;
        }
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if crate::archive::listing::is_link_or_reparse(&meta) {
            warnings.push(format!(
                "ZIP محلی «{}» لینک/Reparse است — رد شد",
                path.display()
            ));
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        zips.push(path);
    }
    zips.sort();
    if zips.len() > MAX_LOCAL_ZIPS_PER_DIR {
        warnings.push(format!(
            "بیش از {} فایل ZIP در پوشهٔ «{}» بود؛ بقیه نادیده گرفته شدند",
            MAX_LOCAL_ZIPS_PER_DIR,
            dir.display()
        ));
        zips.truncate(MAX_LOCAL_ZIPS_PER_DIR);
    }

    let mut members = Vec::new();
    for zip_path in zips {
        if cancel.load(Ordering::SeqCst) {
            return Err(String::from("عملیات لغو شد"));
        }
        let file = match std::fs::File::open(&zip_path) {
            Ok(file) => file,
            Err(err) => {
                warnings.push(format!(
                    "باز کردن ZIP محلی «{}» ناموفق بود: {err}",
                    zip_path.display()
                ));
                continue;
            }
        };
        let mut archive = match zip::ZipArchive::new(file) {
            Ok(archive) => archive,
            Err(err) => {
                warnings.push(format!(
                    "ZIP محلی «{}» نامعتبر است: {err}",
                    zip_path.display()
                ));
                continue;
            }
        };
        if archive.len() > MAX_ARCHIVE_MEMBERS {
            warnings.push(format!(
                "ZIP محلی «{}» بیش از حد عضو دارد ({} عضو) — نادیده گرفته شد",
                zip_path.display(),
                archive.len()
            ));
            continue;
        }
        let mut declared_total: u64 = 0;
        let mut rejected_paths = 0usize;
        let mut too_large = false;
        for index in 0..archive.len() {
            if cancel.load(Ordering::SeqCst) {
                return Err(String::from("عملیات لغو شد"));
            }
            let member = match archive.by_index(index) {
                Ok(member) => member,
                Err(err) => {
                    warnings.push(format!(
                        "خواندن فهرست عضو ZIP «{}» ناموفق بود: {err}",
                        zip_path.display()
                    ));
                    continue;
                }
            };
            if member.is_dir() {
                continue;
            }
            let raw_name = member.name().to_string();
            let normalized = match crate::archive::listing::validate_member_path(&raw_name) {
                Ok(normalized) => normalized,
                Err(_) => {
                    rejected_paths += 1;
                    continue;
                }
            };
            let size = member.size();
            declared_total = match declared_total.checked_add(size) {
                Some(total) if total <= MAX_ARCHIVE_UNPACKED_BYTES => total,
                _ => {
                    too_large = true;
                    break;
                }
            };
            let ext = file_extension(&normalized);
            if !SUBTITLE_EXTENSIONS.contains(&ext.as_str()) {
                continue;
            }
            if size > MAX_SUBTITLE_BYTES {
                warnings.push(format!(
                    "عضو ZIP محلی «{}» بیش از حد مجاز بزرگ است — نادیده گرفته شد",
                    normalized
                ));
                continue;
            }
            let source_label = format!("{}:{}", zip_path.display(), normalized);
            members.push(LocalZipMember {
                archive_path: zip_path.clone(),
                member_path: normalized.clone(),
                ext,
                source_label,
            });
        }
        if rejected_paths > 0 {
            warnings.push(format!(
                "{} عضو ناامن در ZIP محلی «{}» رد شد",
                rejected_paths,
                zip_path.display()
            ));
        }
        if too_large {
            warnings.push(format!(
                "حجم بازشدهٔ ZIP محلی «{}» از حد مجاز بیشتر است — نادیده گرفته شد",
                zip_path.display()
            ));
            members.retain(|member| member.archive_path != zip_path);
        }
    }
    Ok(members)
}

/// خواندن محدود و اعتبارسنجی فقط یک عضو ZIP؛ هیچ چیز روی دیسک نوشته نمی‌شود.
fn read_and_validate_member(
    member: &LocalZipMember,
    cancel: &AtomicBool,
    warnings: &mut Vec<String>,
) -> Result<Option<Vec<u8>>, String> {
    if cancel.load(Ordering::SeqCst) {
        return Err(String::from("عملیات لغو شد"));
    }
    let file = match std::fs::File::open(&member.archive_path) {
        Ok(file) => file,
        Err(err) => {
            warnings.push(format!(
                "باز کردن مجدد ZIP محلی «{}» ناموفق بود: {err}",
                member.archive_path.display()
            ));
            return Ok(None);
        }
    };
    let mut archive = match zip::ZipArchive::new(file) {
        Ok(archive) => archive,
        Err(err) => {
            warnings.push(format!(
                "ZIP محلی «{}» دیگر قابل خواندن نیست: {err}",
                member.archive_path.display()
            ));
            return Ok(None);
        }
    };
    if archive.len() > MAX_ARCHIVE_MEMBERS {
        return Ok(None);
    }
    for index in 0..archive.len() {
        if cancel.load(Ordering::SeqCst) {
            return Err(String::from("عملیات لغو شد"));
        }
        let mut entry = match archive.by_index(index) {
            Ok(entry) => entry,
            Err(_) => continue,
        };
        if entry.is_dir() {
            continue;
        }
        let Ok(normalized) = crate::archive::listing::validate_member_path(entry.name()) else {
            continue;
        };
        if normalized != member.member_path {
            continue;
        }
        if entry.size() > MAX_SUBTITLE_BYTES {
            return Ok(None);
        }
        let mut bytes = Vec::new();
        if entry
            .by_ref()
            .take(MAX_SUBTITLE_BYTES + 1)
            .read_to_end(&mut bytes)
            .is_err()
        {
            warnings.push(format!(
                "خواندن عضو «{}» از ZIP محلی «{}» ناموفق بود",
                member.member_path,
                member.archive_path.display()
            ));
            return Ok(None);
        }
        if bytes.len() as u64 > MAX_SUBTITLE_BYTES {
            return Ok(None);
        }
        let validation =
            crate::subtitle::validation::validate_bytes_for_extension(&bytes, &member.ext);
        if !validation.valid || !validation.has_persian {
            return Ok(None);
        }
        let normalized_bytes = crate::subtitle::encoding::convert_windows1256_if_needed(&bytes)
            .map(|text| text.into_bytes())
            .unwrap_or(bytes);
        return Ok(Some(normalized_bytes));
    }
    Ok(None)
}

fn extract_local_member(
    discovery: &mut LocalZipDiscovery,
    member: &LocalZipMember,
    bytes: &[u8],
    extracted: &mut std::collections::HashMap<String, PathBuf>,
) -> Result<PathBuf, String> {
    if let Some(existing) = extracted.get(&member.source_label) {
        return Ok(existing.clone());
    }
    if discovery.workspace.is_none() {
        let root = std::env::temp_dir().join(format!(
            "{WORKSPACE_PREFIX}{}",
            crate::subtitle::extraction::unique_probe_token()
        ));
        std::fs::create_dir_all(&root)
            .map_err(|err| format!("ساخت workspace زیرنویس محلی ناموفق بود: {err}"))?;
        discovery.workspace = Some(root);
    }
    let total = discovery
        .total_bytes
        .checked_add(bytes.len() as u64)
        .ok_or_else(|| String::from("حجم زیرنویس‌های محلی سرریز کرد"))?;
    if total > MAX_ARCHIVE_UNPACKED_BYTES {
        return Err(String::from("حجم زیرنویس‌های محلی از حد مجاز بیشتر است"));
    }
    let root = discovery
        .workspace
        .as_ref()
        .ok_or_else(|| String::from("workspace زیرنویس محلی ساخته نشد"))?;
    let dest = root.join(format!(
        "import-{:05}.{}",
        discovery.matches.len() + extracted.len() + 1,
        member.ext
    ));
    std::fs::write(&dest, bytes)
        .map_err(|err| format!("نوشتن زیرنویس محلی در workspace ناموفق بود: {err}"))?;
    discovery.total_bytes = total;
    extracted.insert(member.source_label.clone(), dest.clone());
    Ok(dest)
}

/// تطبیق یک ویدیو با زیرنویس‌های واردشده — فقط هویت قسمت/فیلم، بدون حدس.
pub fn match_subtitle(video: &VideoEntry, imported: &[ImportedSubtitle]) -> ImportMatch {
    let Some(stem) = Path::new(&video.file_name)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
    else {
        return ImportMatch::NoMatch;
    };

    let episode_identity = parse_episode_identity(&stem);
    if let Some(identity) = episode_identity.as_ref() {
        let video_episode = match identity {
            EpisodeIdentity::Single { episode, .. } => *episode,
            // بستهٔ چندقسمتی/بازه به یک قسمت نسبت داده نمی‌شود.
            EpisodeIdentity::Range { .. } | EpisodeIdentity::Sequence { .. } => {
                return ImportMatch::NoMatch
            }
        };
        let video_season = video.season.unwrap_or_else(|| identity_season(identity));
        let mut video_titles: Vec<String> = Vec::new();
        if let Some(show) = video.show_name.as_deref() {
            let cleaned = clean_show_name(show);
            if !cleaned.is_empty() {
                video_titles.push(cleaned);
            }
        }
        // نام فایل هم مرجع عنوان است — به‌خصوص برای `01. Show` که اسکنر
        // ممکن است به نام پوشهٔ والد (مثلاً «lib») تکیه کند.
        if let Some(episode_match) = parse_episode(&stem) {
            let file_title = imported_title_for(&stem, episode_match.token_start);
            if !file_title.is_empty() && !video_titles.iter().any(|title| title == &file_title) {
                video_titles.push(file_title);
            }
        }

        let mut candidates: Vec<&ImportedSubtitle> = Vec::new();
        let mut range_candidates: Vec<&ImportedSubtitle> = Vec::new();
        for item in imported {
            let Some(raw_stem) = Path::new(&item.original_name)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
            else {
                continue;
            };
            let imported_stem = prepare_imported_stem(&raw_stem);
            // فقط قسمت تکی — بازه/زنجیره برای یک ویدیو مبهم است.
            let single = match parse_episode_identity(&imported_stem) {
                Some(EpisodeIdentity::Single { .. }) => true,
                Some(EpisodeIdentity::Range { .. } | EpisodeIdentity::Sequence { .. }) => false,
                None => {
                    // بستهٔ بدون SxxExx مثل `Odd Taxi E1-13` — یک زیرنویس
                    // برای قسمت اول نیست و باید مبهم بماند.
                    if RANGE_PACK_RE.is_match(&imported_stem) {
                        range_candidates.push(item);
                    }
                    continue;
                }
            };
            if !single {
                range_candidates.push(item);
                continue;
            }
            let Some(m) = parse_episode(&imported_stem) else {
                continue;
            };
            if m.episode != video_episode {
                continue;
            }
            let imported_season = if m.explicit_season {
                m.season
            } else {
                video_season
            };
            if imported_season != video_season {
                continue;
            }
            let imported_title = imported_title_for(&imported_stem, m.token_start);
            if !video_titles.is_empty()
                && !video_titles
                    .iter()
                    .any(|video_title| title_compatible(video_title, &imported_title))
            {
                continue;
            }
            candidates.push(item);
        }

        if candidates.is_empty() && !range_candidates.is_empty() {
            return ImportMatch::Ambiguous {
                candidates: range_candidates
                    .iter()
                    .map(|item| item.source_label.clone())
                    .collect(),
                reason: String::from(
                    "فایل زیرنویس یک بستهٔ چندقسمتی است، نه زیرنویس یک قسمت — برای جلوگیری از تخصیص اشتباه خودکار استفاده نشد",
                ),
            };
        }
        return finish_match(candidates);
    }

    // فیلم — عنوان + جزء؛ سال‌های متناقض رد می‌شوند.
    let Some(video_identity) = parse_movie_identity(&stem) else {
        return ImportMatch::NoMatch;
    };
    let mut candidates: Vec<&ImportedSubtitle> = Vec::new();
    for item in imported {
        let Some(raw_stem) = Path::new(&item.original_name)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
        else {
            continue;
        };
        let imported_stem = prepare_imported_stem(&raw_stem);
        let Some(imported_identity) = parse_movie_identity(&imported_stem) else {
            continue;
        };
        if imported_identity.part != video_identity.part {
            continue;
        }
        if !title_compatible(&video_identity.title, &imported_identity.title) {
            continue;
        }
        candidates.push(item);
    }
    finish_match(candidates)
}

/// نرمال‌سازی نام اصلی زیرنویس برای تطبیق:
/// - پسوندهای زبان/کیفیت/فرمت را حذف می‌کند.
/// - تگ‌های گروه را از انتها حذف می‌کند (`[AnimDL.ir]_`، `(Group)`).
/// - جداکننده‌های انتهایی را جمع می‌کند.
///
/// این کار باعث می‌شود `Odd_Taxi_-_01_[AnimDL.ir]_.srt` به `Odd_Taxi_-_01`
/// تبدیل شود و شمارهٔ قسمت واقعی پارس شود. مسیر/محتوای فایل تغییر نمی‌کند.
fn prepare_imported_stem(raw: &str) -> String {
    let mut candidate = strip_subtitle_suffixes(raw);
    loop {
        let trimmed = candidate.trim_end_matches(['.', '_', '-', ' ']);
        if trimmed.len() != candidate.len() {
            candidate = trimmed.to_string();
            continue;
        }
        let Some(last) = candidate.chars().last() else {
            break;
        };
        let open = match last {
            ']' => '[',
            ')' => '(',
            _ => break,
        };
        let Some(index) = candidate.rfind(open) else {
            break;
        };
        candidate.truncate(index);
        candidate = candidate.trim_end_matches(['.', '_', '-', ' ']).to_string();
    }
    candidate
}

/// عنوان زیرنویس واردشده — برای نام‌های شماره‌اول مثل `01. Show` عنوان پس از
/// شماره است، نه پیش از آن. برای نام‌های `Show - 01` عنوان پیش از شماره است.
fn imported_title_for(stem: &str, token_start: usize) -> String {
    let title_source = if token_start == 0 {
        LEADING_EPISODE_PREFIX_RE.replace(stem, "").into_owned()
    } else {
        stem[..token_start.min(stem.len())].to_string()
    };
    clean_show_name(&title_source)
}

fn finish_match(candidates: Vec<&ImportedSubtitle>) -> ImportMatch {
    match candidates.len() {
        0 => ImportMatch::NoMatch,
        1 => ImportMatch::Matched {
            path: candidates[0].path.clone(),
            source_label: candidates[0].source_label.clone(),
        },
        _ => ImportMatch::Ambiguous {
            candidates: candidates
                .iter()
                .map(|item| item.source_label.clone())
                .collect(),
            reason: format!(
                "{} زیرنویس هم‌قسمت برای این ویدیو پیدا شد — برای جلوگیری از انتخاب اشتباه، خودکار استفاده نشد",
                candidates.len()
            ),
        },
    }
}

fn identity_season(identity: &EpisodeIdentity) -> u32 {
    match identity {
        EpisodeIdentity::Single { season, .. }
        | EpisodeIdentity::Range { season, .. }
        | EpisodeIdentity::Sequence { season, .. } => *season,
    }
}

/// حذف پسوندهای رایج نام زیرنویس از انتهای نام — تا شمارهٔ قسمت/عنوان فیلم
/// درست پارس شود (`Odd.Taxi.01.fa` → `Odd.Taxi.01`).
fn strip_subtitle_suffixes(stem: &str) -> String {
    const SUFFIXES: &[&str] = &[
        "fa",
        "fas",
        "per",
        "farsi",
        "persian",
        "فارسی",
        "sub",
        "subs",
        "subtitle",
        "subtitles",
        "synced",
        "sync",
        "srt",
        "ass",
        "ssa",
        "vtt",
        "utf8",
        "utf-8",
        "forced",
        "sdh",
        "hi",
        "hearing",
        "impaired",
        "1080p",
        "720p",
        "480p",
        "576p",
        "2160p",
        "4k",
        "uhd",
        "web",
        "webdl",
        "webrip",
        "bluray",
        "blu",
        "ray",
        "x264",
        "x265",
        "h264",
        "h265",
        "hevc",
        "aac",
        "ac3",
        "eac3",
        "dts",
        "ddp",
        "proper",
        "repack",
        "extended",
        "remastered",
        "imax",
        "dual",
    ];
    let mut candidate = stem.to_string();
    for _ in 0..8 {
        let Some((prefix, last)) = candidate.rsplit_once(['.', '_', ' ', '-']) else {
            break;
        };
        let token = last
            .trim_matches(|ch| matches!(ch, '[' | ']' | '(' | ')'))
            .to_lowercase();
        if !SUFFIXES.contains(&token.as_str()) {
            break;
        }
        candidate = prefix.trim_end_matches(['.', '_', ' ', '-']).to_string();
    }
    candidate
}

/// تطبیق عنوان — پایهٔ عنوان باید دقیقاً یکی باشد؛ فقط اختلاف «سال» مجاز است
/// (یک طرف سال دارد و طرف دیگر ندارد). این کار از تطبیق «Show» با
/// «Other Show» یا دو سریال هم‌نام جلوگیری می‌کند.
fn title_compatible(a: &str, b: &str) -> bool {
    let a = a.trim().to_lowercase();
    let b = b.trim().to_lowercase();
    if a.is_empty() || b.is_empty() {
        return true; // نام بدون عنوان — تطبیق فقط بر اساس قسمت انجام می‌شود
    }
    let (base_a, year_a) = split_trailing_year(&a);
    let (base_b, year_b) = split_trailing_year(&b);
    if base_a != base_b {
        return false;
    }
    match (year_a, year_b) {
        (Some(a), Some(b)) => a == b,
        _ => true,
    }
}

fn split_trailing_year(title: &str) -> (String, Option<u32>) {
    let mut tokens: Vec<&str> = title.split_whitespace().collect();
    if let Some(last) = tokens.last().copied() {
        if last.len() == 4 && last.chars().all(|ch| ch.is_ascii_digit()) {
            if let Ok(year) = last.parse::<u32>() {
                tokens.pop();
                return (tokens.join(" "), Some(year));
            }
        }
    }
    (title.to_string(), None)
}

/// وضعیت اتصال مستقیم زیرنویس واردشده به یک ویدیو.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SubtitleImportStatus {
    Attached,
    Ambiguous,
    NoMatch,
    Conflict,
    Failed,
}

/// نتیجهٔ اتصال مستقیم برای یک ویدیوی هدف.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubtitleImportItem {
    pub video_path: String,
    pub video_file_name: String,
    pub status: SubtitleImportStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placed_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_label: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// نتیجهٔ کامل اتصال مستقیم زیرنویس‌ها (بدون اجرای pipeline).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubtitleImportResult {
    pub items: Vec<SubtitleImportItem>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

/// استخراج امن منبع‌ها (فایل/پوشه/ZIP)، تطبیق نام‌محور و جانمایی مستقیم
/// به‌عنوان `<stem>.srt` نهایی — بدون هیچ probe/OCR/سینک/مرحلهٔ pipeline.
///
/// - فایل‌های نامعتبر/غیرفارسی/ناامن در `collect_sources` رد می‌شوند.
/// - در ابهام، هیچ فایلی جانمایی نمی‌شود و فهرست کاندیداها برمی‌گردد؛
///   کاربر باید با `selected_source` انتخاب خود را تأیید کند.
/// - مقصد موجود هرگز بازنویسی نمی‌شود (`Conflict`).
pub fn attach_imported_subtitles(
    videos: &[VideoEntry],
    sources: &[String],
    selected_source: Option<&str>,
    cancel: &AtomicBool,
) -> Result<SubtitleImportResult, String> {
    let set = collect_sources(sources, cancel)?;
    let mut items = Vec::with_capacity(videos.len());
    let selected = selected_source
        .map(str::trim)
        .filter(|value| !value.is_empty());

    for video in videos {
        let mut matched = match_subtitle(video, &set.items);

        if let Some(chosen_label) = selected {
            let candidate_allowed = match &matched {
                ImportMatch::Matched { source_label, .. } => source_label == chosen_label,
                ImportMatch::Ambiguous { candidates, .. } => {
                    candidates.iter().any(|candidate| candidate == chosen_label)
                }
                ImportMatch::NoMatch => false,
            };
            if candidate_allowed {
                if let Some(found) = set.items.iter().find(|item| {
                    item.source_label == chosen_label || item.original_name == chosen_label
                }) {
                    matched = ImportMatch::Matched {
                        path: found.path.clone(),
                        source_label: found.source_label.clone(),
                    };
                }
            } else if selected.is_some() && videos.len() == 1 {
                // انتخاب صریح کاربر با هیچ کاندیدای معتبر این ویدیو تطبیق نداشت.
                items.push(SubtitleImportItem {
                    video_path: video.path.clone(),
                    video_file_name: video.file_name.clone(),
                    status: SubtitleImportStatus::Failed,
                    placed_path: None,
                    source_label: Some(chosen_label.to_string()),
                    candidates: Vec::new(),
                    reason: Some("زیرنویس انتخاب‌شده برای این ویدیو معتبر نیست".into()),
                });
                continue;
            }
        }
        match matched {
            ImportMatch::Matched { path, source_label } => {
                let video_path = Path::new(&video.path);
                let target = crate::output_naming::synced_sidecar_target(video_path);
                match crate::archive::placement::place_subtitle(&path, &target) {
                    Ok(_) => {
                        crate::logging::info(
                            "subtitle-import",
                            &format!(
                                "زیرنویس «{}» مستقیماً کنار ویدیو جانمایی شد: {}",
                                source_label,
                                target.display()
                            ),
                        );
                        items.push(SubtitleImportItem {
                            video_path: video.path.clone(),
                            video_file_name: video.file_name.clone(),
                            status: SubtitleImportStatus::Attached,
                            placed_path: Some(target.to_string_lossy().into_owned()),
                            source_label: Some(source_label),
                            candidates: Vec::new(),
                            reason: None,
                        });
                    }
                    Err(crate::archive::placement::PlacementError::TargetExists(preserved)) => {
                        items.push(SubtitleImportItem {
                            video_path: video.path.clone(),
                            video_file_name: video.file_name.clone(),
                            status: SubtitleImportStatus::Conflict,
                            placed_path: Some(preserved.to_string_lossy().into_owned()),
                            source_label: Some(source_label),
                            candidates: Vec::new(),
                            reason: Some(format!(
                                "فایل زیرنویس «{}» از قبل کنار ویدیو وجود دارد؛ بازنویسی نشد",
                                preserved
                                    .file_name()
                                    .map(|name| name.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| "خروجی".into())
                            )),
                        });
                    }
                    Err(err) => {
                        items.push(SubtitleImportItem {
                            video_path: video.path.clone(),
                            video_file_name: video.file_name.clone(),
                            status: SubtitleImportStatus::Failed,
                            placed_path: None,
                            source_label: Some(source_label),
                            candidates: Vec::new(),
                            reason: Some(format!("جانمایی زیرنویس ناموفق بود: {err}")),
                        });
                    }
                }
            }
            ImportMatch::Ambiguous { candidates, reason } => {
                items.push(SubtitleImportItem {
                    video_path: video.path.clone(),
                    video_file_name: video.file_name.clone(),
                    status: SubtitleImportStatus::Ambiguous,
                    placed_path: None,
                    source_label: None,
                    candidates,
                    reason: Some(reason),
                });
            }
            ImportMatch::NoMatch => {
                items.push(SubtitleImportItem {
                    video_path: video.path.clone(),
                    video_file_name: video.file_name.clone(),
                    status: SubtitleImportStatus::NoMatch,
                    placed_path: None,
                    source_label: None,
                    candidates: Vec::new(),
                    reason: Some("هیچ زیرنویس فارسی معتبری با این قسمت/فیلم تطبیق نداشت".into()),
                });
            }
        }
    }

    Ok(SubtitleImportResult {
        items,
        warnings: set.warnings.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::VideoEntry;

    fn video(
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

    fn imported(name: &str) -> ImportedSubtitle {
        ImportedSubtitle {
            path: PathBuf::from(format!(r"C:\temp\{name}")),
            original_name: name.into(),
            source_label: name.into(),
        }
    }

    #[test]
    fn matches_odd_taxi_episode_by_number_and_title() {
        let v = video(
            "01. Odd Taxi [@Anime_Hub_Network].mkv",
            Some("Odd Taxi"),
            Some(1),
            Some(1),
        );
        let items = vec![
            imported("Odd.Taxi.01.fa.srt"),
            imported("Odd.Taxi.02.fa.srt"),
        ];
        // پسوند زبان/کیفیت نباید پارس شمارهٔ قسمت را بشکند.
        match match_subtitle(&v, &items) {
            ImportMatch::Matched { path, .. } => {
                assert!(path.to_string_lossy().contains("Odd.Taxi.01.fa.srt"));
            }
            other => panic!("انتظار Matched، دریافت {other:?}"),
        }
    }

    #[test]
    fn never_assigns_another_episode() {
        let v = video("Show.S01E01.mkv", Some("Show"), Some(1), Some(1));
        let items = vec![imported("Show.S01E02.fa.srt")];
        assert_eq!(match_subtitle(&v, &items), ImportMatch::NoMatch);
    }

    #[test]
    fn different_show_is_not_matched() {
        let v = video("Show.S01E01.mkv", Some("Show"), Some(1), Some(1));
        let items = vec![imported("Other.Show.S01E01.fa.srt")];
        assert_eq!(match_subtitle(&v, &items), ImportMatch::NoMatch);
    }

    #[test]
    fn multiple_candidates_are_ambiguous_not_guessed() {
        let v = video("Show.S01E01.mkv", Some("Show"), Some(1), Some(1));
        let items = vec![
            imported("Show.S01E01.1080p.fa.srt"),
            imported("Show.S01E01.720p.fa.srt"),
        ];
        assert!(matches!(
            match_subtitle(&v, &items),
            ImportMatch::Ambiguous { .. }
        ));
    }

    #[test]
    fn movie_matches_title_and_rejects_other_year() {
        let v = video("Movie.A.2023.1080p.mkv", Some("Movies"), None, None);
        let items = vec![imported("Movie.A.2023.fa.srt")];
        assert!(matches!(
            match_subtitle(&v, &items),
            ImportMatch::Matched { .. }
        ));
        let other = vec![imported("Movie.A.2019.fa.srt")];
        assert_eq!(match_subtitle(&v, &other), ImportMatch::NoMatch);
    }

    #[test]
    fn zip_traversal_member_is_rejected() {
        // مسیر ناامن نباید به دیسک برسد؛ اعتبارسنجی مستقل هم آن را رد می‌کند.
        assert!(crate::archive::listing::validate_member_path("../evil.srt").is_err());
        assert!(crate::archive::listing::validate_member_path("C:\\evil.srt").is_err());
    }

    // ---------------------------------------------------------------------
    // جمع‌آوری امن فایل/پوشه/ZIP
    // ---------------------------------------------------------------------

    const FA_SRT: &str = "1\n00:00:01,000 --> 00:00:02,000\nسلام دنیا\n";

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "subsync-import-test-{tag}-{}-{}",
            std::process::id(),
            crate::subsource::staging::new_uid()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn collects_valid_zip_and_matches_episode() {
        use std::io::Write;
        let dir = temp_dir("zip");
        let zip_path = dir.join("subs.zip");
        {
            let file = std::fs::File::create(&zip_path).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            writer.start_file("Odd.Taxi.01.fa.srt", options).unwrap();
            writer.write_all(FA_SRT.as_bytes()).unwrap();
            writer.finish().unwrap();
        }
        let cancel = AtomicBool::new(false);
        let set = collect_sources(&[zip_path.to_string_lossy().into_owned()], &cancel).unwrap();
        assert_eq!(set.items.len(), 1, "warnings: {:?}", set.warnings);
        let v = video(
            "01. Odd Taxi [@Anime_Hub_Network].mkv",
            Some("Odd Taxi"),
            Some(1),
            Some(1),
        );
        assert!(matches!(
            match_subtitle(&v, &set.items),
            ImportMatch::Matched { .. }
        ));
        drop(set);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_zip_slip_members_without_writing_them() {
        use std::io::Write;
        let dir = temp_dir("zip-slip");
        let zip_path = dir.join("evil.zip");
        {
            let file = std::fs::File::create(&zip_path).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            writer.start_file("../evil.fa.srt", options).unwrap();
            writer.write_all(FA_SRT.as_bytes()).unwrap();
            writer.finish().unwrap();
        }
        let cancel = AtomicBool::new(false);
        let set = collect_sources(&[zip_path.to_string_lossy().into_owned()], &cancel).unwrap();
        assert!(set.items.is_empty());
        assert!(set.warnings.iter().any(|w| w.contains("ناامن")));
        // هیچ فایل خارج از workspace نوشته نشده است.
        assert!(!dir.join("..").join("evil.fa.srt").exists());
        drop(set);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn collects_folder_and_file_sources() {
        let dir = temp_dir("folder");
        std::fs::write(dir.join("Show.S01E01.fa.srt"), FA_SRT).unwrap();
        std::fs::write(dir.join("notes.txt"), "not a subtitle").unwrap();
        let cancel = AtomicBool::new(false);
        let set = collect_sources(&[dir.to_string_lossy().into_owned()], &cancel).unwrap();
        assert_eq!(set.items.len(), 1);
        assert!(set.items[0].original_name.contains("Show.S01E01.fa.srt"));
        drop(set);

        let single = dir.join("Show.S01E02.fa.srt");
        std::fs::write(&single, FA_SRT).unwrap();
        let set = collect_sources(&[single.to_string_lossy().into_owned()], &cancel).unwrap();
        assert_eq!(set.items.len(), 1);
        drop(set);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn non_persian_subtitle_is_rejected() {
        let dir = temp_dir("non-fa");
        let path = dir.join("Show.S01E01.srt");
        std::fs::write(&path, "1\n00:00:01,000 --> 00:00:02,000\nHello world\n").unwrap();
        let cancel = AtomicBool::new(false);
        let set = collect_sources(&[path.to_string_lossy().into_owned()], &cancel).unwrap();
        assert!(set.items.is_empty());
        assert!(set.warnings.iter().any(|w| w.contains("فارسی معتبر")));
        drop(set);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_zip_is_rejected_honestly() {
        let dir = temp_dir("corrupt-zip");
        let zip_path = dir.join("broken.zip");
        std::fs::write(&zip_path, b"this is not a zip").unwrap();
        let cancel = AtomicBool::new(false);
        let err = collect_sources(&[zip_path.to_string_lossy().into_owned()], &cancel)
            .expect_err("ZIP خراب باید خطا بدهد");
        assert!(err.contains("ZIP"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn matches_real_odd_taxi_pack_names_for_all_13_episodes() {
        let items: Vec<ImportedSubtitle> = (1..=13)
            .map(|episode| imported(&format!("Odd_Taxi_-_{episode:02}_[AnimDL.ir]_.srt")))
            .collect();
        for episode in 1..=13u32 {
            let v = video(
                &format!("{episode:02}. Odd Taxi [@Anime_Hub_Network].mkv"),
                Some("Odd Taxi"),
                Some(1),
                Some(episode),
            );
            match match_subtitle(&v, &items) {
                ImportMatch::Matched { path, .. } => assert!(
                    path.to_string_lossy()
                        .contains(&format!("Odd_Taxi_-_{episode:02}_")),
                    "قسمت {episode} به فایل اشتباه وصل شد: {path:?}"
                ),
                other => panic!("قسمت {episode}: انتظار Matched، دریافت {other:?}"),
            }
        }
    }

    #[test]
    fn leading_episode_name_still_requires_matching_show_title() {
        let v = video(
            "01. Odd Taxi [@Anime_Hub_Network].mkv",
            Some("Odd Taxi"),
            Some(1),
            Some(1),
        );
        let items = vec![imported("01. Other Show [@Group].fa.srt")];
        assert_eq!(match_subtitle(&v, &items), ImportMatch::NoMatch);
    }

    #[test]
    fn range_pack_is_ambiguous_not_assigned_to_episode_one() {
        let v = video("01. Odd Taxi.mkv", Some("Odd Taxi"), Some(1), Some(1));
        let items = vec![imported("Odd.Taxi.E1-13.fa.srt")];
        assert!(matches!(
            match_subtitle(&v, &items),
            ImportMatch::Ambiguous { .. }
        ));
    }

    #[test]
    fn collects_real_13_member_zip_and_matches_every_episode() {
        use std::io::Write;
        let dir = temp_dir("odd-taxi-pack");
        let zip_path = dir.join("Odd Taxi E1-13.zip");
        {
            let file = std::fs::File::create(&zip_path).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            for episode in 1..=13 {
                writer
                    .start_file(format!("Odd_Taxi_-_{episode:02}_[AnimDL.ir]_.srt"), options)
                    .unwrap();
                writer.write_all(FA_SRT.as_bytes()).unwrap();
            }
            writer.finish().unwrap();
        }
        let cancel = AtomicBool::new(false);
        let set = collect_sources(&[zip_path.to_string_lossy().into_owned()], &cancel).unwrap();
        assert_eq!(set.items.len(), 13, "warnings: {:?}", set.warnings);
        for episode in 1..=13u32 {
            let v = video(
                &format!("{episode:02}. Odd Taxi [@Anime_Hub_Network].mkv"),
                Some("Odd Taxi"),
                Some(1),
                Some(episode),
            );
            assert!(matches!(
                match_subtitle(&v, &set.items),
                ImportMatch::Matched { .. }
            ));
        }
        drop(set);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn entry_in(
        dir: &Path,
        name: &str,
        show: Option<&str>,
        season: Option<u32>,
        episode: Option<u32>,
    ) -> VideoEntry {
        let path = dir.join(name);
        std::fs::write(&path, b"VIDEO-ORIGINAL").unwrap();
        VideoEntry {
            id: path.to_string_lossy().into_owned(),
            path: path.to_string_lossy().into_owned(),
            file_name: name.into(),
            size_bytes: 14,
            modified_ms: None,
            parent_dir: dir.to_string_lossy().into_owned(),
            show_name: show.map(Into::into),
            season,
            episode,
            sibling_subtitles: Vec::new(),
            analysis: None,
        }
    }

    #[test]
    fn attaches_zip_episode_directly_with_exact_video_stem_and_no_sync_files() {
        use std::io::Write;
        let dir = temp_dir("attach-zip");
        let zip_path = dir.join("subs.zip");
        {
            let file = std::fs::File::create(&zip_path).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            writer.start_file("Show.S01E01.fa.srt", options).unwrap();
            writer.write_all(FA_SRT.as_bytes()).unwrap();
            writer.finish().unwrap();
        }
        let video = entry_in(
            &dir,
            "Show.S01E01.1080p.mkv",
            Some("Show"),
            Some(1),
            Some(1),
        );
        let cancel = AtomicBool::new(false);
        let result = attach_imported_subtitles(
            std::slice::from_ref(&video),
            &[zip_path.to_string_lossy().into_owned()],
            None,
            &cancel,
        )
        .unwrap();
        assert_eq!(result.items.len(), 1, "{result:?}");
        assert_eq!(result.items[0].status, SubtitleImportStatus::Attached);
        let placed = dir.join("Show.S01E01.1080p.srt");
        assert_eq!(
            result.items[0].placed_path.as_deref(),
            Some(placed.to_string_lossy().as_ref())
        );
        assert_eq!(std::fs::read_to_string(&placed).unwrap(), FA_SRT);
        assert_eq!(std::fs::read(&video.path).unwrap(), b"VIDEO-ORIGINAL");
        assert!(!dir.join("Show.S01E01.1080p.fa.srt").exists());
        assert!(!dir.join("Show.S01E01.1080p.fa.synced.srt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn attach_conflict_never_overwrites_existing_subtitle() {
        use std::io::Write;
        let dir = temp_dir("attach-conflict");
        let zip_path = dir.join("subs.zip");
        {
            let file = std::fs::File::create(&zip_path).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            writer.start_file("Show.S01E01.fa.srt", options).unwrap();
            writer.write_all(FA_SRT.as_bytes()).unwrap();
            writer.finish().unwrap();
        }
        let video = entry_in(&dir, "Show.S01E01.mkv", Some("Show"), Some(1), Some(1));
        let existing = dir.join("Show.S01E01.srt");
        std::fs::write(&existing, "USER-KEEP").unwrap();
        let cancel = AtomicBool::new(false);
        let result = attach_imported_subtitles(
            &[video],
            &[zip_path.to_string_lossy().into_owned()],
            None,
            &cancel,
        )
        .unwrap();
        assert_eq!(result.items[0].status, SubtitleImportStatus::Conflict);
        assert_eq!(std::fs::read_to_string(&existing).unwrap(), "USER-KEEP");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ambiguous_attach_requires_explicit_confirmation_before_placing() {
        use std::io::Write;
        let dir = temp_dir("attach-ambiguous");
        let zip_path = dir.join("subs.zip");
        let second = "1\n00:00:01,000 --> 00:00:02,000\nزیرنویس دوم\n";
        {
            let file = std::fs::File::create(&zip_path).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            writer
                .start_file("Show.S01E01.1080p.fa.srt", options)
                .unwrap();
            writer.write_all(FA_SRT.as_bytes()).unwrap();
            writer
                .start_file("Show.S01E01.720p.fa.srt", options)
                .unwrap();
            writer.write_all(second.as_bytes()).unwrap();
            writer.finish().unwrap();
        }
        let video = entry_in(&dir, "Show.S01E01.mkv", Some("Show"), Some(1), Some(1));
        let sources = vec![zip_path.to_string_lossy().into_owned()];
        let cancel = AtomicBool::new(false);
        let first =
            attach_imported_subtitles(std::slice::from_ref(&video), &sources, None, &cancel)
                .unwrap();
        assert_eq!(first.items[0].status, SubtitleImportStatus::Ambiguous);
        assert_eq!(first.items[0].candidates.len(), 2);
        assert!(!dir.join("Show.S01E01.srt").exists());

        let chosen = first.items[0]
            .candidates
            .iter()
            .find(|label| label.contains("720p"))
            .expect("720p candidate")
            .clone();
        let confirmed =
            attach_imported_subtitles(&[video], &sources, Some(&chosen), &cancel).unwrap();
        assert_eq!(confirmed.items[0].status, SubtitleImportStatus::Attached);
        assert_eq!(
            std::fs::read_to_string(dir.join("Show.S01E01.srt")).unwrap(),
            second
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn local_zip_discovery_matches_confident_episodes_and_extracts_only_them() {
        use std::io::Write;
        let dir = temp_dir("local-zip");
        let zip_path = dir.join("Pack.zip");
        let second = "1\n00:00:01,000 --> 00:00:02,000\nزیرنویس دوم\n";
        {
            let file = std::fs::File::create(&zip_path).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            writer.start_file("Show.S01E01.fa.srt", options).unwrap();
            writer.write_all(FA_SRT.as_bytes()).unwrap();
            // قسمت دوم: یک عضو فارسی معتبر + یک عضو غیرفارسی — فقط معتبر خودکار استفاده می‌شود.
            writer.start_file("Show.S01E02.fa.srt", options).unwrap();
            writer.write_all(FA_SRT.as_bytes()).unwrap();
            writer
                .start_file("Show.S01E02.720p.fa.srt", options)
                .unwrap();
            writer
                .write_all("1\n00:00:01,000 --> 00:00:02,000\nEnglish only\n".as_bytes())
                .unwrap();
            // قسمت سوم: دو عضو فارسی معتبر هم‌قسمت → مبهم، هیچ‌کدام استخراج نمی‌شود.
            writer.start_file("Show.S01E03.fa.srt", options).unwrap();
            writer.write_all(FA_SRT.as_bytes()).unwrap();
            writer
                .start_file("Show.S01E03.1080p.fa.srt", options)
                .unwrap();
            writer.write_all(second.as_bytes()).unwrap();
            // عضو نامرتبط و عضو ناامن — هیچ‌کدام نباید استخراج شوند.
            writer.start_file("Other.S01E99.fa.srt", options).unwrap();
            writer.write_all(FA_SRT.as_bytes()).unwrap();
            writer.start_file("../evil.fa.srt", options).unwrap();
            writer.write_all(FA_SRT.as_bytes()).unwrap();
            writer.finish().unwrap();
        }
        let e1 = entry_in(&dir, "Show.S01E01.mkv", Some("Show"), Some(1), Some(1));
        let e2 = entry_in(&dir, "Show.S01E02.mkv", Some("Show"), Some(1), Some(2));
        let e3 = entry_in(&dir, "Show.S01E03.mkv", Some("Show"), Some(1), Some(3));
        let cancel = AtomicBool::new(false);
        let discovery =
            discover_local_zip_subtitles(&[e1.clone(), e2.clone(), e3.clone()], &cancel).unwrap();
        assert_eq!(discovery.matches.len(), 2, "{:?}", discovery.warnings);
        let matched_paths: Vec<&str> = discovery
            .matches
            .iter()
            .map(|item| item.video_path.as_str())
            .collect();
        assert!(matched_paths.contains(&e1.path.as_str()));
        assert!(matched_paths.contains(&e2.path.as_str()));
        assert_eq!(discovery.ambiguities.len(), 1);
        assert_eq!(discovery.ambiguities[0].video_path, e3.path);
        assert_eq!(discovery.ambiguities[0].candidates.len(), 2);
        assert!(discovery
            .warnings
            .iter()
            .any(|warning| warning.contains("ناامن")));
        // فقط دو عضو مطمئن در workspace نوشته شده‌اند؛ عضو نامرتبط/مبهم/ناامن نه.
        let workspace = discovery
            .workspace
            .clone()
            .expect("workspace باید ساخته شود");
        let files: Vec<_> = std::fs::read_dir(&workspace)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.path().is_file())
            .collect();
        assert_eq!(files.len(), 2);
        for matched in &discovery.matches {
            assert!(matched.subtitle.path.is_file());
            assert!(matched.subtitle.path.starts_with(&workspace));
            assert!(matched.subtitle.source_label.contains("Pack.zip"));
        }
        assert_eq!(std::fs::read(&e1.path).unwrap(), b"VIDEO-ORIGINAL");
        assert_eq!(std::fs::read(&e3.path).unwrap(), b"VIDEO-ORIGINAL");
        assert!(!dir.join("Show.S01E01.srt").exists());
        assert!(!dir.join("Show.S01E03.srt").exists());
        drop(discovery);
        assert!(!workspace.exists(), "workspace موقت باید پاک شود");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn local_zip_discovery_rejects_wrong_show_and_wrong_season() {
        use std::io::Write;
        let dir = temp_dir("local-zip-mismatch");
        let zip_path = dir.join("OtherPack.zip");
        {
            let file = std::fs::File::create(&zip_path).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            writer.start_file("Show.S01E01.fa.srt", options).unwrap();
            writer.write_all(FA_SRT.as_bytes()).unwrap();
            writer
                .start_file("Other.Show.S02E01.fa.srt", options)
                .unwrap();
            writer.write_all(FA_SRT.as_bytes()).unwrap();
            writer.finish().unwrap();
        }
        let video = entry_in(&dir, "Show.S02E01.mkv", Some("Show"), Some(2), Some(1));
        let cancel = AtomicBool::new(false);
        let discovery = discover_local_zip_subtitles(&[video], &cancel).unwrap();
        assert!(discovery.matches.is_empty());
        assert!(discovery.ambiguities.is_empty());
        assert!(discovery.workspace.is_none(), "هیچ عضوی نباید استخراج شود");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn batch_attach_handles_each_episode_without_overwrite_or_unrelated_placement() {
        use std::io::Write;
        let dir = temp_dir("batch-attach");
        let zip_path = dir.join("pack.zip");
        {
            let file = std::fs::File::create(&zip_path).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            writer.start_file("Show.S01E01.fa.srt", options).unwrap();
            writer.write_all(FA_SRT.as_bytes()).unwrap();
            writer
                .start_file("Show.S01E02.720p.fa.srt", options)
                .unwrap();
            writer.write_all(FA_SRT.as_bytes()).unwrap();
            writer
                .start_file("Show.S01E02.1080p.fa.srt", options)
                .unwrap();
            writer.write_all(FA_SRT.as_bytes()).unwrap();
            writer.start_file("Show.S01E03.fa.srt", options).unwrap();
            writer.write_all(FA_SRT.as_bytes()).unwrap();
            writer.start_file("Other.S01E99.fa.srt", options).unwrap();
            writer.write_all(FA_SRT.as_bytes()).unwrap();
            writer.finish().unwrap();
        }
        let e1 = entry_in(&dir, "Show.S01E01.mkv", Some("Show"), Some(1), Some(1));
        let e2 = entry_in(&dir, "Show.S01E02.mkv", Some("Show"), Some(1), Some(2));
        let e3 = entry_in(&dir, "Show.S01E03.mkv", Some("Show"), Some(1), Some(3));
        let existing = dir.join("Show.S01E03.srt");
        std::fs::write(&existing, "USER-KEEP").unwrap();
        let sources = vec![zip_path.to_string_lossy().into_owned()];
        let cancel = AtomicBool::new(false);
        let result = attach_imported_subtitles(
            &[e1.clone(), e2.clone(), e3.clone()],
            &sources,
            None,
            &cancel,
        )
        .unwrap();
        assert_eq!(result.items.len(), 3);
        assert_eq!(result.items[0].status, SubtitleImportStatus::Attached);
        assert!(dir.join("Show.S01E01.srt").is_file());
        assert_eq!(result.items[1].status, SubtitleImportStatus::Ambiguous);
        assert_eq!(result.items[1].candidates.len(), 2);
        assert!(!dir.join("Show.S01E02.srt").exists());
        assert_eq!(result.items[2].status, SubtitleImportStatus::Conflict);
        assert_eq!(std::fs::read_to_string(&existing).unwrap(), "USER-KEEP");
        assert!(!dir.join("Other.S01E99.srt").exists());
        assert_eq!(std::fs::read(&e1.path).unwrap(), b"VIDEO-ORIGINAL");
        assert_eq!(std::fs::read(&e3.path).unwrap(), b"VIDEO-ORIGINAL");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
