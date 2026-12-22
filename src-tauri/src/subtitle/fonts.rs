//! فونت‌های فارسی همراه برنامه — نصب امن برای کاربر جاری ویندوز.
//!
//! قراردادها:
//! - فایل‌های TTF از بستهٔ برنامه (`resources/fonts`) خوانده می‌شوند و فقط برای
//!   کاربر جاری در `%LOCALAPPDATA%\Microsoft\Windows\Fonts` کپی می‌شوند؛ بدون
//!   نیاز به Administrator و بدون تغییر فونت‌های سیستمی.
//! - هر فونت نصب‌شده در manifest پایدار (`%ProgramData%\SubSync Studio\config`)
//!   با نام فایل، مسیر، نام رجیستری و SHA-256 ثبت می‌شود تا حذف هنگام uninstall
//!   فقط فونت‌هایی را بردارد که واقعاً توسط SubSync نصب شده‌اند و دست‌نخورده‌اند.
//! - فونت موجود کاربر/سیستم هرگز بازنویسی نمی‌شود؛ اگر خانوادهٔ فونت از قبل روی
//!   ویندوز موجود باشد، نصب آن خانواده رد و فونت کاربر حفظ می‌شود.
//! - نصب idempotent است؛ فایل/رجیستری ناقص ترمیم و فونت corrupt نادیده گرفته
//!   می‌شود. همهٔ خطاها در گزارش برگردانده می‌شوند تا UI وضعیت واقعی را نشان دهد.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::appearance::{font_dirs_for_scan, installed_font_families, read_font_family};

pub const FONT_MANIFEST_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BundledFontSpec {
    pub family: &'static str,
    pub display_name_fa: &'static str,
    pub file_name: &'static str,
    pub registry_name: &'static str,
    pub bold: bool,
}

/// شش فایل TTF از سه خانوادهٔ OFL 1.1 — نسخه‌ها در
/// `resources/fonts/FONT_SOURCES.md` ثبت شده‌اند.
pub const BUNDLED_FONTS: [BundledFontSpec; 6] = [
    BundledFontSpec {
        family: "Vazirmatn",
        display_name_fa: "وزیرمتن",
        file_name: "Vazirmatn-Regular.ttf",
        registry_name: "Vazirmatn (TrueType)",
        bold: false,
    },
    BundledFontSpec {
        family: "Vazirmatn",
        display_name_fa: "وزیرمتن",
        file_name: "Vazirmatn-Bold.ttf",
        registry_name: "Vazirmatn Bold (TrueType)",
        bold: true,
    },
    BundledFontSpec {
        family: "Estedad",
        display_name_fa: "استعداد",
        file_name: "Estedad-Regular.ttf",
        registry_name: "Estedad (TrueType)",
        bold: false,
    },
    BundledFontSpec {
        family: "Estedad",
        display_name_fa: "استعداد",
        file_name: "Estedad-Bold.ttf",
        registry_name: "Estedad Bold (TrueType)",
        bold: true,
    },
    BundledFontSpec {
        family: "Sahel",
        display_name_fa: "ساحل",
        file_name: "Sahel.ttf",
        registry_name: "Sahel (TrueType)",
        bold: false,
    },
    BundledFontSpec {
        family: "Sahel",
        display_name_fa: "ساحل",
        file_name: "Sahel-Bold.ttf",
        registry_name: "Sahel Bold (TrueType)",
        bold: true,
    },
];

/// وضعیت واقعی یک خانوادهٔ همراه — برای نمایش در انتخابگر فونت.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BundledFontStatus {
    pub family: String,
    pub display_name_fa: String,
    pub bundled_ready: bool,
    pub windows_available: bool,
    pub owned: bool,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct FontInstallReport {
    pub fonts: Vec<BundledFontStatus>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct ManifestFont {
    family: String,
    file_name: String,
    registry_name: String,
    installed_path: String,
    sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FontManifest {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    fonts: Vec<ManifestFont>,
}

impl Default for FontManifest {
    fn default() -> Self {
        Self {
            version: FONT_MANIFEST_VERSION,
            fonts: Vec::new(),
        }
    }
}

impl FontManifest {
    fn normalized(mut self) -> Self {
        if self.version == 0 {
            self.version = FONT_MANIFEST_VERSION;
        }
        self.fonts.retain(|entry| {
            !entry.file_name.trim().is_empty()
                && !entry.registry_name.trim().is_empty()
                && !entry.installed_path.trim().is_empty()
                && entry.sha256.len() == 64
        });
        self
    }

    fn find(&self, spec: &BundledFontSpec) -> Option<usize> {
        self.fonts.iter().position(|entry| {
            entry.file_name.eq_ignore_ascii_case(spec.file_name)
                && entry.registry_name == spec.registry_name
        })
    }

    fn remove(&mut self, spec: &BundledFontSpec) {
        self.fonts.retain(|entry| {
            !(entry.file_name.eq_ignore_ascii_case(spec.file_name)
                && entry.registry_name == spec.registry_name)
        });
    }
}

/// انتزاع پلتفرم فونت — تست‌ها بدون لمس رجیستری/فونت واقعی ویندوز اجرا می‌شوند.
pub trait FontPlatform {
    fn user_fonts_dir(&self) -> Result<PathBuf, String>;
    fn windows_fonts_dir(&self) -> Option<PathBuf>;
    fn manifest_path(&self) -> PathBuf;
    fn registry_get(&mut self, name: &str) -> Result<Option<String>, String>;
    fn registry_set(&mut self, name: &str, value: &str) -> Result<(), String>;
    fn registry_delete(&mut self, name: &str) -> Result<(), String>;
    fn add_font_resource(&mut self, path: &Path) -> Result<bool, String>;
    fn remove_font_resource(&mut self, path: &Path) -> Result<bool, String>;
    fn remove_font_file(&mut self, path: &Path) -> Result<(), String>;
    fn notify_font_change(&mut self);
}

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn hash_file(path: &Path) -> Option<String> {
    fs::read(path).ok().map(|bytes| sha256_hex(&bytes))
}

fn normalize_path_key(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}

fn source_file_valid(
    source_dir: &Path,
    spec: &BundledFontSpec,
) -> Result<(PathBuf, Vec<u8>, String), String> {
    let path = source_dir.join(spec.file_name);
    let meta = fs::symlink_metadata(&path).map_err(|error| {
        format!(
            "فایل فونت همراه «{}» در دسترس نیست: {error}",
            spec.file_name
        )
    })?;
    if !meta.is_file() || meta.len() == 0 {
        return Err(format!(
            "فایل فونت همراه «{}» معتبر نیست یا خالی است.",
            spec.file_name
        ));
    }
    let family = read_font_family(&path)
        .ok_or_else(|| format!("خواندن نام خانوادهٔ فونت «{}» ناموفق بود.", spec.file_name))?;
    if !family.eq_ignore_ascii_case(spec.family) {
        return Err(format!(
            "فایل «{}» متعلق به خانوادهٔ «{}» است، نه «{}».",
            spec.file_name, family, spec.family
        ));
    }
    let bytes = fs::read(&path)
        .map_err(|error| format!("خواندن فونت «{}» ناموفق بود: {error}", spec.file_name))?;
    let hash = sha256_hex(&bytes);
    Ok((path, bytes, hash))
}

fn scan_font_paths(platform: &dyn FontPlatform) -> Vec<(String, PathBuf)> {
    let mut dirs = Vec::new();
    if let Some(windows) = platform.windows_fonts_dir() {
        dirs.push(windows);
    }
    if let Ok(user) = platform.user_fonts_dir() {
        dirs.push(user);
    }
    let mut found = Vec::new();
    for dir in dirs {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if !meta.is_file() || crate::archive::listing::is_link_or_reparse(&meta) {
                continue;
            }
            let ext = path
                .extension()
                .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if !matches!(ext.as_str(), "ttf" | "otf" | "ttc" | "otc") {
                continue;
            }
            if let Some(family) = read_font_family(&path) {
                found.push((family, path));
            }
        }
    }
    found
}

fn family_present(paths: &[(String, PathBuf)], family: &str, exclude: &Path) -> bool {
    let exclude_key = normalize_path_key(exclude);
    paths.iter().any(|(found_family, path)| {
        found_family.eq_ignore_ascii_case(family) && normalize_path_key(path) != exclude_key
    })
}

fn registry_value_points_to(
    value: &str,
    target: &Path,
    windows_dir: Option<&Path>,
    user_dir: &Path,
) -> bool {
    let trimmed = value.trim().trim_matches('"');
    if trimmed.is_empty() {
        return false;
    }
    let raw = PathBuf::from(trimmed);
    let target_key = normalize_path_key(target);
    if raw.is_absolute() {
        return normalize_path_key(&raw) == target_key;
    }
    if let Some(windows) = windows_dir {
        if normalize_path_key(&windows.join(&raw)) == target_key {
            return true;
        }
    }
    normalize_path_key(&user_dir.join(&raw)) == target_key
}

fn resolve_registry_path(
    value: &str,
    windows_dir: Option<&Path>,
    user_dir: &Path,
) -> Option<PathBuf> {
    let trimmed = value.trim().trim_matches('"');
    if trimmed.is_empty() {
        return None;
    }
    let raw = PathBuf::from(trimmed);
    if raw.is_absolute() {
        return Some(raw);
    }
    if let Some(windows) = windows_dir {
        let candidate = windows.join(&raw);
        if candidate.exists() {
            return Some(candidate);
        }
    }
    Some(user_dir.join(&raw))
}

fn load_manifest(path: &Path, warnings: &mut Vec<String>) -> FontManifest {
    match fs::read(path) {
        Ok(bytes) => match serde_json::from_slice::<FontManifest>(&bytes) {
            Ok(manifest) => manifest.normalized(),
            Err(error) => {
                let message = format!(
                    "فایل پیگیری فونت‌های SubSync خراب بود و نادیده گرفته شد ({}): {error}",
                    path.display()
                );
                crate::logging::warn("fonts", &message);
                warnings.push(message);
                FontManifest::default()
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => FontManifest::default(),
        Err(error) => {
            let message = format!("خواندن manifest فونت‌ها ناموفق بود: {error}");
            crate::logging::warn("fonts", &message);
            warnings.push(message);
            FontManifest::default()
        }
    }
}

fn save_manifest(path: &Path, manifest: &FontManifest) -> Result<(), String> {
    if manifest.fonts.is_empty() {
        match fs::remove_file(path) {
            Ok(()) => return Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(format!("حذف manifest خالی فونت‌ها ناموفق بود: {error}")),
        }
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("ساخت پوشهٔ manifest فونت‌ها ناموفق بود: {error}"))?;
    }
    let bytes = serde_json::to_vec_pretty(manifest)
        .map_err(|error| format!("سریال‌سازی manifest فونت‌ها ناموفق بود: {error}"))?;
    let temp = path.with_file_name(format!(
        ".installed-fonts-{}.tmp",
        crate::subtitle::extraction::unique_probe_token()
    ));
    fs::write(&temp, bytes)
        .map_err(|error| format!("نوشتن موقت manifest فونت‌ها ناموفق بود: {error}"))?;
    if let Err(error) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(format!("ثبت نهایی manifest فونت‌ها ناموفق بود: {error}"));
    }
    Ok(())
}

fn copy_and_place_font(source_bytes: &[u8], target: &Path) -> Result<bool, String> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("ساخت پوشهٔ فونت‌های کاربر ناموفق بود: {error}"))?;
    }
    let temp = target.with_file_name(format!(
        ".{}.subsync-tmp-{}",
        target
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "font".into()),
        crate::subtitle::extraction::unique_probe_token()
    ));
    fs::write(&temp, source_bytes)
        .map_err(|error| format!("نوشتن موقت فونت ناموفق بود: {error}"))?;
    match fs::hard_link(&temp, target) {
        Ok(()) => {
            let _ = fs::remove_file(&temp);
            Ok(true)
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            let _ = fs::remove_file(&temp);
            Ok(false)
        }
        Err(_) => match fs::rename(&temp, target) {
            Ok(()) => Ok(true),
            Err(error) => {
                let _ = fs::remove_file(&temp);
                Err(format!("جانمایی فونت ناموفق بود: {error}"))
            }
        },
    }
}

fn replace_owned_font(
    source_bytes: &[u8],
    target: &Path,
    platform: &mut dyn FontPlatform,
) -> Result<(), String> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("ساخت پوشهٔ فونت‌های کاربر ناموفق بود: {error}"))?;
    }
    let temp = target.with_file_name(format!(
        ".{}.subsync-upgrade-{}",
        target
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "font".into()),
        crate::subtitle::extraction::unique_probe_token()
    ));
    fs::write(&temp, source_bytes)
        .map_err(|error| format!("نوشتن موقت ارتقای فونت ناموفق بود: {error}"))?;
    let _ = platform.remove_font_resource(target);
    if let Err(error) = fs::rename(&temp, target) {
        let _ = fs::remove_file(&temp);
        return Err(format!(
            "جایگزینی فونت قدیمی SubSync ناموفق بود (فایل ممکن است در حال استفاده باشد): {error}"
        ));
    }
    Ok(())
}

struct SpecResult {
    family: &'static str,
    display_name_fa: &'static str,
    source_valid: bool,
    available: bool,
    owned: bool,
    detail: Option<String>,
}

fn result_detail(current: &mut Option<String>, value: impl Into<String>) {
    let value = value.into();
    if value.trim().is_empty() {
        return;
    }
    match current {
        Some(existing) if !existing.contains(&value) => {
            existing.push_str(" — ");
            existing.push_str(&value);
        }
        Some(_) => {}
        None => *current = Some(value),
    }
}

fn ensure_one_font(
    spec: &BundledFontSpec,
    source_dir: &Path,
    platform: &mut dyn FontPlatform,
    manifest: &mut FontManifest,
    existing_paths: &[(String, PathBuf)],
    changed: &mut bool,
    warnings: &mut Vec<String>,
) -> SpecResult {
    let mut result = SpecResult {
        family: spec.family,
        display_name_fa: spec.display_name_fa,
        source_valid: false,
        available: false,
        owned: false,
        detail: None,
    };
    let (source_path, source_bytes, source_hash) = match source_file_valid(source_dir, spec) {
        Ok(value) => value,
        Err(error) => {
            crate::logging::warn("fonts", &error);
            warnings.push(error.clone());
            result_detail(&mut result.detail, error);
            return result;
        }
    };
    let _ = source_path;
    result.source_valid = true;

    let user_dir = match platform.user_fonts_dir() {
        Ok(dir) => dir,
        Err(error) => {
            result_detail(&mut result.detail, error);
            warnings.push(result.detail.clone().unwrap_or_default());
            return result;
        }
    };
    let target = user_dir.join(spec.file_name);
    let target_key = normalize_path_key(&target);
    let windows_dir = platform.windows_fonts_dir();

    let external_family_exists = family_present(existing_paths, spec.family, &target);
    let target_exists = target.is_file();
    let target_hash = if target_exists {
        hash_file(&target)
    } else {
        None
    };
    let registry_value = match platform.registry_get(spec.registry_name) {
        Ok(value) => value,
        Err(error) => {
            result_detail(
                &mut result.detail,
                format!("خواندن رجیستری فونت ناموفق بود: {error}"),
            );
            warnings.push(error);
            None
        }
    };
    let registry_matches_target = registry_value.as_deref().is_some_and(|value| {
        registry_value_points_to(value, &target, windows_dir.as_deref(), &user_dir)
    });
    let registry_present = registry_value.is_some();

    let manifest_idx = manifest.find(spec);

    if let Some(index) = manifest_idx {
        let entry = manifest.fonts[index].clone();
        let tracked_path_matches =
            normalize_path_key(Path::new(&entry.installed_path)) == target_key;
        if !tracked_path_matches {
            // manifest دستکاری‌شده یا مسیر دیگر — مالکیت را رها کن و فایل دیگری را دست نزن.
            manifest.remove(spec);
            *changed = true;
            result_detail(
                &mut result.detail,
                "مسیر ثبت‌شده در manifest با مسیر فونت جاری هم‌خوان نبود؛ مالکیت حذف شد و فایلی تغییر نکرد.",
            );
            if target_exists {
                result.available = read_font_family(&target)
                    .is_some_and(|family| family.eq_ignore_ascii_case(spec.family));
            }
            return result;
        }

        if target_exists && target_hash.as_deref() == Some(entry.sha256.as_str()) {
            if source_hash == entry.sha256 {
                // نصب سالم قبلی. اگر رجیستری/منبع نشست گم شده باشد ترمیم کن.
                if registry_present && !registry_matches_target {
                    // کاربر مقدار رجیستری را به فونت دیگری تغییر داده — دست نزن و مالکیت را رها کن.
                    manifest.remove(spec);
                    *changed = true;
                    result.available = external_family_exists
                        || read_font_family(&target)
                            .is_some_and(|family| family.eq_ignore_ascii_case(spec.family));
                    result_detail(
                        &mut result.detail,
                        "مقدار رجیستری این فونت توسط کاربر تغییر کرده بود؛ فونت دست‌نخورده ماند.",
                    );
                    return result;
                }
                let mut needs_resource = false;
                if !registry_matches_target {
                    if let Err(error) =
                        platform.registry_set(spec.registry_name, &target.to_string_lossy())
                    {
                        result_detail(
                            &mut result.detail,
                            format!("ثبت رجیستری فونت ناموفق بود: {error}"),
                        );
                        warnings.push(error);
                        return result;
                    }
                    needs_resource = true;
                    *changed = true;
                }
                // نصب سالم قبلی در نشست جاری فعال است و با ثبت کاربری در ورودهای
                // بعدی خودکار بارگذاری می‌شود؛ فراخوانی دوبارهٔ AddFontResource
                // شمارندهٔ منبع GDI را بالا می‌برد و حذف هنگام uninstall را ناقص می‌کند.
                if needs_resource {
                    let added = platform.add_font_resource(&target);
                    match added {
                        Ok(true) => {}
                        Ok(false) => {
                            result_detail(
                                &mut result.detail,
                                "فعال‌سازی فونت در نشست ویندوز ناموفق بود.",
                            );
                            warnings.push(result.detail.clone().unwrap_or_default());
                            return result;
                        }
                        Err(error) => {
                            result_detail(&mut result.detail, error.clone());
                            warnings.push(error);
                            return result;
                        }
                    }
                }
                result.available = true;
                result.owned = true;
                return result;
            }
            // ارتقای فونت متعلق به خودمان — جایگزینی امن.
            if let Err(error) = replace_owned_font(&source_bytes, &target, platform) {
                result_detail(&mut result.detail, error.clone());
                warnings.push(error);
                return result;
            }
            if let Err(error) = platform.registry_set(spec.registry_name, &target.to_string_lossy())
            {
                result_detail(
                    &mut result.detail,
                    format!("ثبت رجیستری در ارتقای فونت ناموفق بود: {error}"),
                );
                warnings.push(error);
                return result;
            }
            match platform.add_font_resource(&target) {
                Ok(true) => {}
                Ok(false) | Err(_) => {
                    result_detail(&mut result.detail, "فعال‌سازی فونت ارتقایافته ناموفق بود.");
                    return result;
                }
            }
            manifest.fonts[index].sha256 = source_hash;
            manifest.fonts[index].installed_path = target.to_string_lossy().into_owned();
            *changed = true;
            platform.notify_font_change();
            result.available = true;
            result.owned = true;
            return result;
        }

        if target_exists && target_hash.as_deref() == Some(source_hash.as_str()) {
            // فایل قبلاً به نسخهٔ جدید ارتقا یافته ولی manifest قدیمی مانده — ثبت را همگام کن.
            manifest.fonts[index].sha256 = source_hash;
            *changed = true;
            if !registry_matches_target {
                if let Err(error) =
                    platform.registry_set(spec.registry_name, &target.to_string_lossy())
                {
                    result_detail(
                        &mut result.detail,
                        format!("همگام‌سازی رجیستری فونت ناموفق بود: {error}"),
                    );
                    warnings.push(error);
                    return result;
                }
            }
            result.available = true;
            result.owned = true;
            return result;
        }

        if target_exists {
            // محتوای فایل با manifest و بستهٔ فعلی فرق دارد = کاربر فایل را عوض کرده.
            manifest.remove(spec);
            *changed = true;
            result.available = read_font_family(&target)
                .is_some_and(|family| family.eq_ignore_ascii_case(spec.family));
            result_detail(
                &mut result.detail,
                "فایل فونت نصب‌شده توسط کاربر تغییر کرده بود؛ دست‌نخورده ماند و از مالکیت SubSync خارج شد.",
            );
            return result;
        }

        // فایل متعلق به ما گم شده — اگر رجیستری به فونت دیگری اشاره نمی‌کند بازسازی کن.
        if registry_present && !registry_matches_target {
            manifest.remove(spec);
            *changed = true;
            result_detail(
                &mut result.detail,
                "فایل فونت SubSync حذف شده و رجیستری به فونت دیگری اشاره می‌کند؛ چیزی بازنویسی نشد.",
            );
            return result;
        }
        match copy_and_place_font(&source_bytes, &target) {
            Ok(true) => {}
            Ok(false) => {
                result.available = external_family_exists;
                result_detail(
                    &mut result.detail,
                    "فایل فونت هم‌زمان توسط کاربر ساخته شد؛ دست‌نخورده ماند.",
                );
                return result;
            }
            Err(error) => {
                result_detail(&mut result.detail, error.clone());
                warnings.push(error);
                return result;
            }
        }
        if let Err(error) = platform.registry_set(spec.registry_name, &target.to_string_lossy()) {
            let _ = platform.remove_font_file(&target);
            result_detail(
                &mut result.detail,
                format!("ثبت رجیستری فونت ناموفق بود: {error}"),
            );
            warnings.push(error);
            return result;
        }
        match platform.add_font_resource(&target) {
            Ok(true) => {}
            Ok(false) | Err(_) => {
                let _ = platform.registry_delete(spec.registry_name);
                let _ = platform.remove_font_file(&target);
                result_detail(
                    &mut result.detail,
                    "فعال‌سازی فونت در نشست ویندوز ناموفق بود.",
                );
                return result;
            }
        }
        manifest.fonts[index].sha256 = source_hash;
        manifest.fonts[index].installed_path = target.to_string_lossy().into_owned();
        manifest.fonts[index].family = spec.family.to_string();
        *changed = true;
        platform.notify_font_change();
        result.available = true;
        result.owned = true;
        return result;
    }

    // خارج از manifest: هرگونه فایل/رجیستری/خانوادهٔ موجود = متعلق به کاربر یا سیستم.
    if external_family_exists || target_exists || registry_present {
        let registry_existing_path = registry_value
            .as_deref()
            .and_then(|value| resolve_registry_path(value, windows_dir.as_deref(), &user_dir));
        let registry_family_available = registry_existing_path
            .as_deref()
            .map(|path| {
                path.is_file()
                    && read_font_family(path)
                        .is_some_and(|family| family.eq_ignore_ascii_case(spec.family))
            })
            .unwrap_or(false);
        let target_family_available = target_exists
            && read_font_family(&target)
                .is_some_and(|family| family.eq_ignore_ascii_case(spec.family));
        result.available =
            external_family_exists || target_family_available || registry_family_available;
        if result.available {
            result_detail(
                &mut result.detail,
                "این فونت از قبل روی ویندوز نصب بود و دست‌نخورده باقی ماند.",
            );
        } else {
            result_detail(
                &mut result.detail,
                "نام/مسیر فونت با یک مورد موجود تداخل داشت؛ برای جلوگیری از بازنویسی، نصب انجام نشد.",
            );
        }
        return result;
    }

    // نصب تازه برای کاربر جاری.
    match copy_and_place_font(&source_bytes, &target) {
        Ok(true) => {}
        Ok(false) => {
            result.available = external_family_exists;
            result_detail(
                &mut result.detail,
                "فونت هم‌زمان توسط فرایند دیگری ساخته شد؛ دست‌نخورده ماند.",
            );
            return result;
        }
        Err(error) => {
            result_detail(&mut result.detail, error.clone());
            warnings.push(error);
            return result;
        }
    }
    if let Err(error) = platform.registry_set(spec.registry_name, &target.to_string_lossy()) {
        let _ = platform.remove_font_file(&target);
        result_detail(
            &mut result.detail,
            format!("ثبت رجیستری فونت ناموفق بود: {error}"),
        );
        warnings.push(error);
        return result;
    }
    match platform.add_font_resource(&target) {
        Ok(true) => {}
        Ok(false) => {
            let _ = platform.registry_delete(spec.registry_name);
            let _ = platform.remove_font_file(&target);
            result_detail(
                &mut result.detail,
                "فعال‌سازی فونت در نشست ویندوز ناموفق بود.",
            );
            return result;
        }
        Err(error) => {
            let _ = platform.registry_delete(spec.registry_name);
            let _ = platform.remove_font_file(&target);
            result_detail(
                &mut result.detail,
                format!("فعال‌سازی فونت ناموفق بود: {error}"),
            );
            warnings.push(error);
            return result;
        }
    }
    manifest.fonts.push(ManifestFont {
        family: spec.family.to_string(),
        file_name: spec.file_name.to_string(),
        registry_name: spec.registry_name.to_string(),
        installed_path: target.to_string_lossy().into_owned(),
        sha256: source_hash,
    });
    *changed = true;
    platform.notify_font_change();
    result.available = true;
    result.owned = true;
    result
}

fn aggregate_statuses(results: &[SpecResult]) -> Vec<BundledFontStatus> {
    let mut by_family: BTreeMap<&'static str, Vec<&SpecResult>> = BTreeMap::new();
    for result in results {
        by_family.entry(result.family).or_default().push(result);
    }
    let order = ["Vazirmatn", "Estedad", "Sahel"];
    order
        .into_iter()
        .filter_map(|family| {
            let entries = by_family.remove(family)?;
            let bundled_ready = entries.iter().all(|entry| entry.source_valid);
            let windows_available = entries.iter().any(|entry| entry.available);
            let owned = entries.iter().any(|entry| entry.owned);
            let mut detail: Option<String> = None;
            for entry in &entries {
                if let Some(value) = &entry.detail {
                    result_detail(&mut detail, value.clone());
                }
            }
            Some(BundledFontStatus {
                family: entries[0].family.to_string(),
                display_name_fa: entries[0].display_name_fa.to_string(),
                bundled_ready,
                windows_available,
                owned,
                detail,
            })
        })
        .collect()
}

pub fn ensure_fonts_installed_with(
    platform: &mut dyn FontPlatform,
    source_dir: &Path,
) -> FontInstallReport {
    let mut warnings = Vec::new();
    let manifest_path = platform.manifest_path();
    let mut manifest = load_manifest(&manifest_path, &mut warnings);
    let existing_paths = scan_font_paths(platform);
    let mut changed = false;
    let results: Vec<SpecResult> = BUNDLED_FONTS
        .iter()
        .map(|spec| {
            ensure_one_font(
                spec,
                source_dir,
                platform,
                &mut manifest,
                &existing_paths,
                &mut changed,
                &mut warnings,
            )
        })
        .collect();
    let fonts = aggregate_statuses(&results);
    if changed {
        if let Err(error) = save_manifest(&manifest_path, &manifest) {
            crate::logging::error("fonts", &error);
            warnings.push(error);
        }
    }
    FontInstallReport { fonts, warnings }
}

/// وضعیت فعلی بدون هیچ تغییری (برای نمایش در UI).
pub fn bundled_font_status_with(
    platform: &mut dyn FontPlatform,
    source_dir: Option<&Path>,
) -> Vec<BundledFontStatus> {
    let mut warnings = Vec::new();
    let manifest = load_manifest(&platform.manifest_path(), &mut warnings);
    let existing_paths = scan_font_paths(platform);
    let results: Vec<SpecResult> = BUNDLED_FONTS
        .iter()
        .map(|spec| {
            let source_valid = source_dir
                .map(|dir| source_file_valid(dir, spec).is_ok())
                .unwrap_or(false);
            let owned = manifest.find(spec).is_some();
            let family_available = existing_paths
                .iter()
                .any(|(family, _)| family.eq_ignore_ascii_case(spec.family));
            let mut detail = None;
            if !source_valid {
                result_detail(
                    &mut detail,
                    format!("فایل همراه «{}» در دسترس یا معتبر نیست.", spec.file_name),
                );
            }
            if !family_available && !owned {
                result_detail(&mut detail, "روی ویندوز ثبت نشده است.");
            }
            SpecResult {
                family: spec.family,
                display_name_fa: spec.display_name_fa,
                source_valid,
                available: family_available,
                owned,
                detail,
            }
        })
        .collect();
    aggregate_statuses(&results)
}

#[derive(Debug, Clone, Default)]
pub struct FontUninstallReport {
    pub removed: usize,
    pub preserved: usize,
    pub errors: Vec<String>,
}

fn path_is_inside(path: &Path, root: &Path) -> bool {
    let path_key = normalize_path_key(path);
    let root_key = normalize_path_key(root);
    if path_key == root_key {
        return false;
    }
    path_key.starts_with(&format!("{root_key}\\"))
}

pub fn uninstall_owned_fonts_with(platform: &mut dyn FontPlatform) -> FontUninstallReport {
    let mut report = FontUninstallReport::default();
    let manifest_path = platform.manifest_path();
    let mut warnings = Vec::new();
    let mut manifest = load_manifest(&manifest_path, &mut warnings);
    report.errors.extend(warnings);
    let user_dir = match platform.user_fonts_dir() {
        Ok(dir) => dir,
        Err(error) => {
            report.errors.push(error);
            return report;
        }
    };
    let windows_dir = platform.windows_fonts_dir();
    let mut changed = false;
    let mut keep = Vec::new();
    for entry in manifest.fonts.drain(..) {
        let target = PathBuf::from(&entry.installed_path);
        let allowed_file = BUNDLED_FONTS.iter().any(|spec| {
            spec.file_name.eq_ignore_ascii_case(&entry.file_name)
                && spec.registry_name == entry.registry_name
        });
        if !allowed_file || !path_is_inside(&target, &user_dir) {
            report.preserved += 1;
            report.errors.push(format!(
                "ورودی manifest خارج از محدودهٔ فونت‌های SubSync بود و نادیده گرفته شد: {}",
                entry.file_name
            ));
            changed = true;
            continue;
        }
        let exists = target.is_file();
        let file_hash = if exists { hash_file(&target) } else { None };
        let registry_value = match platform.registry_get(&entry.registry_name) {
            Ok(value) => value,
            Err(error) => {
                report.errors.push(error);
                keep.push(entry);
                continue;
            }
        };
        let registry_matches = registry_value.as_deref().is_some_and(|value| {
            registry_value_points_to(value, &target, windows_dir.as_deref(), &user_dir)
        });
        if exists && file_hash.as_deref() != Some(entry.sha256.as_str()) {
            // کاربر فایل را عوض کرده — مالکیت را رها کن و فایل/رجیستری را دست نزن.
            report.preserved += 1;
            changed = true;
            continue;
        }
        if registry_matches {
            let _ = platform.remove_font_resource(&target);
            if let Err(error) = platform.registry_delete(&entry.registry_name) {
                report.errors.push(format!(
                    "حذف رجیستری فونت «{}» ناموفق بود: {error}",
                    entry.file_name
                ));
                keep.push(entry);
                continue;
            }
        }
        if exists {
            match platform.remove_font_file(&target) {
                Ok(()) => {}
                Err(error) => {
                    report.errors.push(format!(
                        "حذف فایل فونت «{}» ناموفق بود (احتمالاً در حال استفاده است): {error}",
                        entry.file_name
                    ));
                    keep.push(entry);
                    continue;
                }
            }
        }
        report.removed += 1;
        changed = true;
        platform.notify_font_change();
    }
    manifest.fonts = keep;
    if changed || manifest.fonts.is_empty() {
        if let Err(error) = save_manifest(&manifest_path, &manifest) {
            report.errors.push(error);
        }
    }
    report
}

/// مسیر پوشهٔ فونت‌های همراه در نصب واقعی یا محیط توسعه.
pub fn find_bundled_fonts_dir(resource_dir: Option<&Path>) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(dir) = resource_dir {
        candidates.push(dir.join("resources").join("fonts"));
        candidates.push(dir.join("fonts"));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            candidates.push(parent.join("resources").join("fonts"));
            candidates.push(parent.join("fonts"));
        }
    }
    candidates.push(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join("fonts"),
    );
    candidates.into_iter().find(|dir| dir.is_dir())
}

/// فهرست خانواده‌هایی که فایل همراه معتبر دارند — برای تکمیل انتخابگر فونت.
pub fn valid_bundled_family_names(source_dir: &Path) -> Vec<String> {
    let mut seen = Vec::new();
    for spec in BUNDLED_FONTS {
        if seen
            .iter()
            .any(|name: &String| name.eq_ignore_ascii_case(spec.family))
        {
            continue;
        }
        if BUNDLED_FONTS
            .iter()
            .filter(|candidate| candidate.family == spec.family)
            .all(|candidate| source_file_valid(source_dir, candidate).is_ok())
        {
            seen.push(spec.family.to_string());
        }
    }
    seen
}

/// یافتن فایل یک خانوادهٔ نصب‌شده روی ویندوز (برای تزریق به JASSUB).
pub fn find_installed_font_path(family: &str) -> Option<PathBuf> {
    let trimmed = family.trim();
    if trimmed.is_empty() {
        return None;
    }
    for dir in font_dirs_for_scan() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if !meta.is_file() || crate::archive::listing::is_link_or_reparse(&meta) {
                continue;
            }
            let ext = path
                .extension()
                .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if !matches!(ext.as_str(), "ttf" | "otf" | "ttc" | "otc") {
                continue;
            }
            if read_font_family(&path).is_some_and(|found| found.eq_ignore_ascii_case(trimmed)) {
                return Some(path);
            }
        }
    }
    None
}

/// فهرست کامل خانواده‌های قابل انتخاب: فونت‌های ویندوز + خانواده‌های همراه معتبر.
pub fn available_font_families_with_bundled(source_dir: Option<&Path>) -> Vec<String> {
    let mut values = installed_font_families();
    if let Some(dir) = source_dir {
        for family in valid_bundled_family_names(dir) {
            if !values
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(&family))
            {
                values.push(family);
            }
        }
    }
    values.sort_by_key(|value| value.to_lowercase());
    values
}

// ---------------------------------------------------------------------------
// پیاده‌سازی واقعی ویندوز
// ---------------------------------------------------------------------------

pub struct WindowsFontPlatform {
    user_fonts_dir: PathBuf,
    windows_fonts_dir: Option<PathBuf>,
    manifest_path: PathBuf,
}

impl WindowsFontPlatform {
    pub fn new(manifest_path: PathBuf) -> Result<Self, String> {
        let local = std::env::var_os("LOCALAPPDATA")
            .filter(|value| !value.is_empty())
            .ok_or_else(|| String::from("مسیر LOCALAPPDATA پیدا نشد."))?;
        let user_fonts_dir = PathBuf::from(local)
            .join("Microsoft")
            .join("Windows")
            .join("Fonts");
        let windows_fonts_dir = std::env::var_os("WINDIR")
            .filter(|value| !value.is_empty())
            .map(|dir| PathBuf::from(dir).join("Fonts"))
            .or_else(|| Some(PathBuf::from(r"C:\Windows\Fonts")));
        Ok(Self {
            user_fonts_dir,
            windows_fonts_dir,
            manifest_path,
        })
    }
}

#[cfg(windows)]
mod win_api {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    pub type Hkey = *mut c_void;

    const HKEY_CURRENT_USER: Hkey = (-2147483647isize) as Hkey;
    const KEY_QUERY_VALUE: u32 = 0x0001;
    const KEY_SET_VALUE: u32 = 0x0002;
    const REG_SZ: u32 = 1;
    const ERROR_FILE_NOT_FOUND: i32 = 2;

    #[link(name = "advapi32")]
    extern "system" {
        fn RegOpenKeyExW(
            hkey: Hkey,
            subkey: *const u16,
            ul_options: u32,
            sam_desired: u32,
            result: *mut Hkey,
        ) -> i32;
        fn RegCreateKeyExW(
            hkey: Hkey,
            subkey: *const u16,
            reserved: u32,
            class: *const u16,
            options: u32,
            sam_desired: u32,
            security_attributes: *const c_void,
            result: *mut Hkey,
            disposition: *mut u32,
        ) -> i32;
        fn RegQueryValueExW(
            hkey: Hkey,
            value_name: *const u16,
            reserved: *mut u32,
            value_type: *mut u32,
            data: *mut u8,
            data_len: *mut u32,
        ) -> i32;
        fn RegSetValueExW(
            hkey: Hkey,
            value_name: *const u16,
            reserved: u32,
            value_type: u32,
            data: *const u8,
            data_len: u32,
        ) -> i32;
        fn RegDeleteValueW(hkey: Hkey, value_name: *const u16) -> i32;
        fn RegCloseKey(hkey: Hkey) -> i32;
    }

    #[link(name = "gdi32")]
    extern "system" {
        fn AddFontResourceW(path: *const u16) -> i32;
        fn RemoveFontResourceW(path: *const u16) -> i32;
    }

    #[link(name = "user32")]
    extern "system" {
        fn SendMessageTimeoutW(
            hwnd: *mut c_void,
            msg: u32,
            wparam: usize,
            lparam: isize,
            flags: u32,
            timeout: u32,
            result: *mut usize,
        ) -> isize;
    }

    struct KeyGuard(Hkey);

    impl Drop for KeyGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    RegCloseKey(self.0);
                }
            }
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        std::ffi::OsStr::new(text)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn path_wide(path: &Path) -> Vec<u16> {
        path.as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn open_key(create: bool) -> Result<KeyGuard, String> {
        let subkey = wide(r"Software\Microsoft\Windows NT\CurrentVersion\Fonts");
        let mut key: Hkey = std::ptr::null_mut();
        let sam = KEY_QUERY_VALUE | KEY_SET_VALUE;
        let status = if create {
            let mut disposition = 0u32;
            unsafe {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    subkey.as_ptr(),
                    0,
                    std::ptr::null(),
                    0,
                    sam,
                    std::ptr::null(),
                    &mut key,
                    &mut disposition,
                )
            }
        } else {
            unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, sam, &mut key) }
        };
        if status != 0 {
            return Err(format!(
                "بازکردن کلید رجیستری فونت‌های کاربر ناموفق بود (کد {status})."
            ));
        }
        Ok(KeyGuard(key))
    }

    pub fn registry_get(name: &str) -> Result<Option<String>, String> {
        let key = open_key(false)?;
        let name_w = wide(name);
        let mut value_type = 0u32;
        let mut len = 0u32;
        let status = unsafe {
            RegQueryValueExW(
                key.0,
                name_w.as_ptr(),
                std::ptr::null_mut(),
                &mut value_type,
                std::ptr::null_mut(),
                &mut len,
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if status != 0 {
            return Err(format!(
                "خواندن مقدار رجیستری فونت ناموفق بود (کد {status})."
            ));
        }
        if len == 0 {
            return Ok(Some(String::new()));
        }
        let mut buffer = vec![0u8; len as usize];
        let status = unsafe {
            RegQueryValueExW(
                key.0,
                name_w.as_ptr(),
                std::ptr::null_mut(),
                &mut value_type,
                buffer.as_mut_ptr(),
                &mut len,
            )
        };
        if status != 0 {
            return Err(format!(
                "خواندن مقدار رجیستری فونت ناموفق بود (کد {status})."
            ));
        }
        let units: Vec<u16> = buffer
            .as_chunks::<2>()
            .0
            .iter()
            .map(|chunk| u16::from_le_bytes(*chunk))
            .collect();
        let end = units
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(units.len());
        Ok(Some(String::from_utf16_lossy(&units[..end])))
    }

    pub fn registry_set(name: &str, value: &str) -> Result<(), String> {
        let key = open_key(true)?;
        let name_w = wide(name);
        let data: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
        let data_bytes =
            unsafe { std::slice::from_raw_parts(data.as_ptr() as *const u8, data.len() * 2) };
        let status = unsafe {
            RegSetValueExW(
                key.0,
                name_w.as_ptr(),
                0,
                REG_SZ,
                data_bytes.as_ptr(),
                data_bytes.len() as u32,
            )
        };
        if status != 0 {
            return Err(format!("نوشتن رجیستری فونت ناموفق بود (کد {status})."));
        }
        Ok(())
    }

    pub fn registry_delete(name: &str) -> Result<(), String> {
        let key = match open_key(false) {
            Ok(key) => key,
            Err(_) => return Ok(()),
        };
        let name_w = wide(name);
        let status = unsafe { RegDeleteValueW(key.0, name_w.as_ptr()) };
        if status != 0 && status != ERROR_FILE_NOT_FOUND {
            return Err(format!("حذف رجیستری فونت ناموفق بود (کد {status})."));
        }
        Ok(())
    }

    pub fn add_font_resource(path: &Path) -> Result<bool, String> {
        let path_w = path_wide(path);
        let added = unsafe { AddFontResourceW(path_w.as_ptr()) };
        Ok(added > 0)
    }

    pub fn remove_font_resource(path: &Path) -> Result<bool, String> {
        if !path.exists() {
            return Ok(false);
        }
        let path_w = path_wide(path);
        let removed = unsafe { RemoveFontResourceW(path_w.as_ptr()) };
        Ok(removed > 0)
    }

    pub fn notify_font_change() {
        const HWND_BROADCAST: usize = 0xFFFF;
        const WM_FONTCHANGE: u32 = 0x001D;
        const SMTO_ABORTIFHUNG: u32 = 0x0002;
        let mut result: usize = 0;
        unsafe {
            SendMessageTimeoutW(
                HWND_BROADCAST as *mut c_void,
                WM_FONTCHANGE,
                0,
                0,
                SMTO_ABORTIFHUNG,
                1000,
                &mut result,
            );
        }
    }
}

impl FontPlatform for WindowsFontPlatform {
    fn user_fonts_dir(&self) -> Result<PathBuf, String> {
        Ok(self.user_fonts_dir.clone())
    }

    fn windows_fonts_dir(&self) -> Option<PathBuf> {
        self.windows_fonts_dir.clone()
    }

    fn manifest_path(&self) -> PathBuf {
        self.manifest_path.clone()
    }

    #[cfg(windows)]
    fn registry_get(&mut self, name: &str) -> Result<Option<String>, String> {
        win_api::registry_get(name)
    }

    #[cfg(not(windows))]
    fn registry_get(&mut self, _name: &str) -> Result<Option<String>, String> {
        Err(String::from("نصب فونت فقط روی ویندوز پشتیبانی می‌شود."))
    }

    #[cfg(windows)]
    fn registry_set(&mut self, name: &str, value: &str) -> Result<(), String> {
        win_api::registry_set(name, value)
    }

    #[cfg(not(windows))]
    fn registry_set(&mut self, _name: &str, _value: &str) -> Result<(), String> {
        Err(String::from("نصب فونت فقط روی ویندوز پشتیبانی می‌شود."))
    }

    #[cfg(windows)]
    fn registry_delete(&mut self, name: &str) -> Result<(), String> {
        win_api::registry_delete(name)
    }

    #[cfg(not(windows))]
    fn registry_delete(&mut self, _name: &str) -> Result<(), String> {
        Ok(())
    }

    #[cfg(windows)]
    fn add_font_resource(&mut self, path: &Path) -> Result<bool, String> {
        win_api::add_font_resource(path)
    }

    #[cfg(not(windows))]
    fn add_font_resource(&mut self, _path: &Path) -> Result<bool, String> {
        Ok(false)
    }

    #[cfg(windows)]
    fn remove_font_resource(&mut self, path: &Path) -> Result<bool, String> {
        win_api::remove_font_resource(path)
    }

    #[cfg(not(windows))]
    fn remove_font_resource(&mut self, _path: &Path) -> Result<bool, String> {
        Ok(false)
    }

    fn remove_font_file(&mut self, path: &Path) -> Result<(), String> {
        match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }

    #[cfg(windows)]
    fn notify_font_change(&mut self) {
        win_api::notify_font_change();
    }

    #[cfg(not(windows))]
    fn notify_font_change(&mut self) {}
}

pub fn manifest_path_for_current_user() -> PathBuf {
    crate::persistent_data_root()
        .join("config")
        .join("installed-fonts.json")
}

/// نصب خودکار در شروع برنامه — خطاها فقط لاگ می‌شوند و مانع اجرای برنامه نیستند.
pub fn install_bundled_fonts_startup(app: &tauri::AppHandle) -> FontInstallReport {
    use tauri::Manager;
    let resource_dir = app.path().resource_dir().ok();
    let source_dir = find_bundled_fonts_dir(resource_dir.as_deref());
    let Some(source_dir) = source_dir else {
        let warning = String::from("پوشهٔ فونت‌های همراه برنامه پیدا نشد؛ نصبی انجام نشد.");
        crate::logging::warn("fonts", &warning);
        return FontInstallReport {
            fonts: Vec::new(),
            warnings: vec![warning],
        };
    };
    let mut platform = match WindowsFontPlatform::new(manifest_path_for_current_user()) {
        Ok(platform) => platform,
        Err(error) => {
            crate::logging::warn("fonts", &error);
            return FontInstallReport {
                fonts: Vec::new(),
                warnings: vec![error],
            };
        }
    };
    let report = ensure_fonts_installed_with(&mut platform, &source_dir);
    for warning in &report.warnings {
        crate::logging::warn("fonts", warning);
    }
    crate::logging::info(
        "fonts",
        &format!(
            "فونت‌های همراه بررسی شدند: {} خانواده، {} آماده روی ویندوز، {} هشدار",
            report.fonts.len(),
            report
                .fonts
                .iter()
                .filter(|font| font.windows_available)
                .count(),
            report.warnings.len()
        ),
    );
    report
}

pub fn bundled_font_status_for_app(app: &tauri::AppHandle) -> Vec<BundledFontStatus> {
    use tauri::Manager;
    let resource_dir = app.path().resource_dir().ok();
    let source_dir = find_bundled_fonts_dir(resource_dir.as_deref());
    let mut platform = match WindowsFontPlatform::new(manifest_path_for_current_user()) {
        Ok(platform) => platform,
        Err(_) => return Vec::new(),
    };
    bundled_font_status_with(&mut platform, source_dir.as_deref())
}

/// اجرای CLI حذف فونت‌ها هنگام uninstall — فقط فونت‌هایی که SubSync نصب کرده
/// و دست‌نخورده مانده‌اند حذف می‌شوند.
pub fn run_uninstall_fonts_cli() -> i32 {
    let mut platform = match WindowsFontPlatform::new(manifest_path_for_current_user()) {
        Ok(platform) => platform,
        Err(error) => {
            eprintln!("SubSync font cleanup: {error}");
            return 0;
        }
    };
    let report = uninstall_owned_fonts_with(&mut platform);
    for error in &report.errors {
        eprintln!("SubSync font cleanup: {error}");
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct FakePlatform {
        user_dir: PathBuf,
        system_dir: PathBuf,
        manifest: PathBuf,
        registry: HashMap<String, String>,
        added: Vec<PathBuf>,
        removed_fonts: Vec<PathBuf>,
        notifications: usize,
        fail_remove: Option<PathBuf>,
        fail_registry_set: bool,
        fail_add_resource: bool,
    }

    impl FakePlatform {
        fn new(root: &Path) -> Self {
            let user_dir = root.join("user-fonts");
            let system_dir = root.join("system-fonts");
            fs::create_dir_all(&user_dir).unwrap();
            fs::create_dir_all(&system_dir).unwrap();
            Self {
                user_dir,
                system_dir,
                manifest: root.join("config").join("installed-fonts.json"),
                registry: HashMap::new(),
                added: Vec::new(),
                removed_fonts: Vec::new(),
                notifications: 0,
                fail_remove: None,
                fail_registry_set: false,
                fail_add_resource: false,
            }
        }
    }

    impl FontPlatform for FakePlatform {
        fn user_fonts_dir(&self) -> Result<PathBuf, String> {
            Ok(self.user_dir.clone())
        }

        fn windows_fonts_dir(&self) -> Option<PathBuf> {
            Some(self.system_dir.clone())
        }

        fn manifest_path(&self) -> PathBuf {
            self.manifest.clone()
        }

        fn registry_get(&mut self, name: &str) -> Result<Option<String>, String> {
            Ok(self.registry.get(name).cloned())
        }

        fn registry_set(&mut self, name: &str, value: &str) -> Result<(), String> {
            if self.fail_registry_set {
                return Err(String::from("registry boom"));
            }
            self.registry.insert(name.to_string(), value.to_string());
            Ok(())
        }

        fn registry_delete(&mut self, name: &str) -> Result<(), String> {
            self.registry.remove(name);
            Ok(())
        }

        fn add_font_resource(&mut self, path: &Path) -> Result<bool, String> {
            if self.fail_add_resource {
                return Err(String::from("AddFontResource failed"));
            }
            self.added.push(path.to_path_buf());
            Ok(true)
        }

        fn remove_font_resource(&mut self, path: &Path) -> Result<bool, String> {
            self.removed_fonts.push(path.to_path_buf());
            Ok(true)
        }

        fn remove_font_file(&mut self, path: &Path) -> Result<(), String> {
            if self.fail_remove.as_deref() == Some(path) {
                return Err(String::from("file is locked"));
            }
            fs::remove_file(path).map_err(|error| error.to_string())
        }

        fn notify_font_change(&mut self) {
            self.notifications += 1;
        }
    }

    fn temp_root(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "subsync-fonts-{tag}-{}-{}",
            std::process::id(),
            crate::subtitle::extraction::unique_probe_token()
        ));
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn test_source_dir(root: &Path) -> PathBuf {
        let dir = root.join("bundled");
        fs::create_dir_all(&dir).unwrap();
        for spec in BUNDLED_FONTS {
            let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("resources")
                .join("fonts")
                .join(spec.file_name);
            fs::copy(&source, dir.join(spec.file_name)).unwrap();
        }
        dir
    }

    #[test]
    fn clean_install_is_idempotent_and_manifest_tracks_owned_files() {
        let root = temp_root("clean");
        let source = test_source_dir(&root);
        let mut platform = FakePlatform::new(&root);
        let first = ensure_fonts_installed_with(&mut platform, &source);
        assert!(first.warnings.is_empty(), "{:?}", first.warnings);
        assert_eq!(first.fonts.len(), 3);
        assert!(first
            .fonts
            .iter()
            .all(|font| font.windows_available && font.owned));
        assert_eq!(platform.registry.len(), 6);
        assert_eq!(platform.added.len(), 6);
        let manifest = load_manifest(&platform.manifest, &mut Vec::new());
        assert_eq!(manifest.fonts.len(), 6);
        for entry in &manifest.fonts {
            assert!(Path::new(&entry.installed_path).is_file());
            assert_eq!(
                hash_file(Path::new(&entry.installed_path)).as_deref(),
                Some(entry.sha256.as_str())
            );
        }
        assert!(platform.notifications >= 6);

        let added_after_first = platform.added.len();
        let removed_after_first = platform.removed_fonts.len();
        let second = ensure_fonts_installed_with(&mut platform, &source);
        assert!(second.warnings.is_empty(), "{:?}", second.warnings);
        assert_eq!(platform.registry.len(), 6);
        assert_eq!(
            platform.added.len(),
            6,
            "نصب دوباره نباید فایل/رجیستری/منبع GDI تکراری بسازد"
        );
        assert_eq!(platform.added.len(), added_after_first);
        assert_eq!(platform.removed_fonts.len(), removed_after_first);
        assert_eq!(
            load_manifest(&platform.manifest, &mut Vec::new())
                .fonts
                .len(),
            6
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn existing_user_font_family_is_preserved_and_never_claimed() {
        let root = temp_root("existing");
        let source = test_source_dir(&root);
        let mut platform = FakePlatform::new(&root);
        // کاربر از قبل Estedad را در پوشهٔ فونت‌های خودش دارد (نسخهٔ دیگر).
        let existing = platform.user_dir.join("Estedad-User.ttf");
        fs::copy(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/fonts/Estedad-Regular.ttf"),
            &existing,
        )
        .unwrap();
        // محتوای موجود را متفاوت می‌کنیم تا هرگز بازنویسی نشود.
        let mut bytes = fs::read(&existing).unwrap();
        bytes.extend_from_slice(b"user-owned-tail");
        fs::write(&existing, &bytes).unwrap();
        let original_hash = sha256_hex(&fs::read(&existing).unwrap());

        let report = ensure_fonts_installed_with(&mut platform, &source);
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);
        let estedad = report
            .fonts
            .iter()
            .find(|font| font.family == "Estedad")
            .unwrap();
        assert!(estedad.windows_available);
        assert!(!estedad.owned);
        assert!(estedad
            .detail
            .as_deref()
            .unwrap_or("")
            .contains("دست‌نخورده"));
        assert!(!platform.user_dir.join("Estedad-Regular.ttf").exists());
        assert!(!platform
            .registry
            .keys()
            .any(|key| key.starts_with("Estedad")));
        assert_eq!(sha256_hex(&fs::read(&existing).unwrap()), original_hash);

        // Vazirmatn/Sahel متعلق به برنامه نصب می‌شوند.
        assert_eq!(
            load_manifest(&platform.manifest, &mut Vec::new())
                .fonts
                .len(),
            4
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn uninstall_removes_only_owned_fonts_and_preserves_user_files() {
        let root = temp_root("uninstall");
        let source = test_source_dir(&root);
        let mut platform = FakePlatform::new(&root);
        // فونت قبلی کاربر با نام مشابه ولی محتوای متفاوت ولی معتبر
        let user_font = platform.user_dir.join("Estedad-User.ttf");
        let mut user_font_bytes = fs::read(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/fonts/Estedad-Regular.ttf"),
        )
        .unwrap();
        user_font_bytes.extend_from_slice(b"user-font-tail");
        fs::write(&user_font, &user_font_bytes).unwrap();
        // فونت سیستمی شبیه Sahel برای بررسی preservation
        let system_font = platform.system_dir.join("Sahel-System.ttf");
        fs::copy(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/fonts/Sahel.ttf"),
            &system_font,
        )
        .unwrap();
        ensure_fonts_installed_with(&mut platform, &source);
        let manifest_before = load_manifest(&platform.manifest, &mut Vec::new());
        let owned_paths: Vec<PathBuf> = manifest_before
            .fonts
            .iter()
            .map(|entry| PathBuf::from(&entry.installed_path))
            .collect();
        // Estedad/Sahel از قبل موجودند؛ فقط Vazirmatn باید owned باشد.
        assert!(owned_paths
            .iter()
            .all(|path| path.ends_with("Vazirmatn-Regular.ttf")
                || path.ends_with("Vazirmatn-Bold.ttf")));
        assert_eq!(owned_paths.len(), 2);

        let report = uninstall_owned_fonts_with(&mut platform);
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert_eq!(report.removed, 2);
        assert_eq!(report.preserved, 0);
        for path in owned_paths {
            assert!(!path.exists());
        }
        assert!(user_font.is_file());
        assert!(system_font.is_file());
        assert!(platform.registry.is_empty());
        assert!(!platform.manifest.exists());
        assert!(platform.notifications >= 2);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn corrupted_source_and_partial_failures_are_safe() {
        let root = temp_root("corrupt");
        let source = test_source_dir(&root);
        // خراب‌کردن فایل Sahel
        fs::write(source.join("Sahel.ttf"), b"not a font").unwrap();

        let mut platform = FakePlatform::new(&root);
        platform.fail_registry_set = true;
        let report = ensure_fonts_installed_with(&mut platform, &source);
        assert!(!report.warnings.is_empty());
        assert!(report.fonts.iter().all(|font| !font.owned));
        assert!(!platform.user_dir.join("Vazirmatn-Regular.ttf").exists());
        assert!(platform.registry.is_empty());
        assert!(!platform.manifest.exists());

        // شکست AddFontResource هم باید فایل/رجیستری را برگرداند.
        platform.fail_registry_set = false;
        platform.fail_add_resource = true;
        let report = ensure_fonts_installed_with(&mut platform, &source);
        assert!(!report.warnings.is_empty());
        assert!(platform.registry.is_empty());
        assert!(!platform.user_dir.join("Vazirmatn-Regular.ttf").exists());
        let sahel = report
            .fonts
            .iter()
            .find(|font| font.family == "Sahel")
            .unwrap();
        assert!(!sahel.bundled_ready);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn damaged_manifest_never_causes_foreign_deletion() {
        let root = temp_root("manifest");
        let source = test_source_dir(&root);
        let mut platform = FakePlatform::new(&root);
        fs::create_dir_all(platform.manifest.parent().unwrap()).unwrap();
        fs::write(&platform.manifest, b"{bad json").unwrap();
        let report = ensure_fonts_installed_with(&mut platform, &source);
        assert!(report
            .warnings
            .iter()
            .any(|warning| warning.contains("خراب")));
        // فونت‌ها نصب می‌شوند ولی manifest تازه نوشته می‌شود.
        assert_eq!(
            load_manifest(&platform.manifest, &mut Vec::new())
                .fonts
                .len(),
            6
        );
        // ورودی دستکاری‌شده با مسیر بیرون از پوشهٔ کاربر حذف نمی‌شود.
        let outside = root.join("outside.ttf");
        fs::copy(source.join("Vazirmatn-Regular.ttf"), &outside).unwrap();
        let mut manifest = FontManifest::default();
        manifest.fonts.push(ManifestFont {
            family: "Vazirmatn".into(),
            file_name: "Vazirmatn-Regular.ttf".into(),
            registry_name: "Vazirmatn (TrueType)".into(),
            installed_path: outside.to_string_lossy().into_owned(),
            sha256: hash_file(&outside).unwrap(),
        });
        save_manifest(&platform.manifest, &manifest).unwrap();
        let result = uninstall_owned_fonts_with(&mut platform);
        assert!(outside.is_file());
        assert_eq!(result.preserved, 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn locked_file_during_uninstall_stays_tracked() {
        let root = temp_root("locked");
        let source = test_source_dir(&root);
        let mut platform = FakePlatform::new(&root);
        ensure_fonts_installed_with(&mut platform, &source);
        let target = platform.user_dir.join("Vazirmatn-Regular.ttf");
        platform.fail_remove = Some(target.clone());
        let report = uninstall_owned_fonts_with(&mut platform);
        assert!(report.errors.iter().any(|error| error.contains("رجیستری")
            || error.contains("حذف")
            || error.contains("فونت")));
        assert!(target.exists(), "فایل قفل‌شده نباید ادعای حذف شود");
        // ورودی ناموفق در manifest می‌ماند تا دفعهٔ بعد دوباره تلاش شود.
        let manifest = load_manifest(&platform.manifest, &mut Vec::new());
        assert!(manifest
            .fonts
            .iter()
            .any(|entry| entry.file_name == "Vazirmatn-Regular.ttf"));
        // سایر فونت‌های قابل حذف پاک شده‌اند.
        assert!(!platform.user_dir.join("Vazirmatn-Bold.ttf").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn upgrade_replaces_only_owned_font_and_updates_manifest_hash() {
        let root = temp_root("upgrade");
        let source = test_source_dir(&root);
        let mut platform = FakePlatform::new(&root);
        ensure_fonts_installed_with(&mut platform, &source);
        // نسخهٔ منبع را عوض می‌کنیم (با همان خانواده) و انتظار ارتقای فایل متعلق به خودمان را داریم.
        let original = fs::read(source.join("Vazirmatn-Regular.ttf")).unwrap();
        let mut upgraded = original.clone();
        upgraded.extend_from_slice(b"v2");
        fs::write(source.join("Vazirmatn-Regular.ttf"), &upgraded).unwrap();
        let before = load_manifest(&platform.manifest, &mut Vec::new())
            .fonts
            .into_iter()
            .find(|entry| entry.file_name == "Vazirmatn-Regular.ttf")
            .unwrap();
        assert_ne!(before.sha256, sha256_hex(&upgraded));
        let report = ensure_fonts_installed_with(&mut platform, &source);
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);
        assert_eq!(
            hash_file(&platform.user_dir.join("Vazirmatn-Regular.ttf")).as_deref(),
            Some(sha256_hex(&upgraded).as_str())
        );
        let after = load_manifest(&platform.manifest, &mut Vec::new())
            .fonts
            .into_iter()
            .find(|entry| entry.file_name == "Vazirmatn-Regular.ttf")
            .unwrap();
        assert_eq!(after.sha256, sha256_hex(&upgraded));
        assert_eq!(after.registry_name, before.registry_name);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn bundled_resources_are_valid_and_licensed() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/fonts");
        let families = valid_bundled_family_names(&dir);
        assert_eq!(families, vec!["Vazirmatn", "Estedad", "Sahel"]);
        for spec in BUNDLED_FONTS {
            assert!(source_file_valid(&dir, &spec).is_ok(), "{}", spec.file_name);
        }
        for license in [
            "LICENSES/Vazirmatn-OFL.txt",
            "LICENSES/Estedad-OFL.txt",
            "LICENSES/Sahel-OFL.txt",
        ] {
            let text = fs::read_to_string(dir.join(license)).unwrap_or_default();
            assert!(
                text.contains("SIL OPEN FONT LICENSE Version 1.1"),
                "{license}"
            );
        }
    }
}
