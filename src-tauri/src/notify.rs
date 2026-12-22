//! اعلان‌های سیستمی پایان تسک‌های طولانی — pipeline، هاردساب، افزودن زیرنویس.
//!
//! Windows: اعلان مستقیم WinRT با AppUserModelID اختصاصی SubSync Studio
//! (`com.subsync.studio`) و آیکون برنامه. از هیچ host واسط مثل PowerShell
//! استفاده نمی‌شود؛ هویت برنامه در HKCU ثبت می‌شود و uninstaller آن را پاک می‌کند.
//! ارسال از لایهٔ command/worker انجام می‌شود تا حتی با مینیمایز بودن پنجره
//! کاربر متوجه پایان تسک شود.

use std::path::{Path, PathBuf};

use tauri::{AppHandle, Manager};

use crate::state::AppState;

pub const KIND_PIPELINE: &str = "pipeline";
pub const KIND_HARDSUB: &str = "hardsub";
pub const KIND_SOFTSUB: &str = "softsub";

/// AUMID پایدار برنامه — مطابق identifier در tauri.conf.json.
pub const APP_USER_MODEL_ID: &str = "com.subsync.studio";
pub const APP_DISPLAY_NAME: &str = "SubSync Studio";
const ICON_BYTES: &[u8] = include_bytes!("../icons/128x128.png");

/// مسیر آیکون برنامه: ابتدا resource نصب/باندل، در غیر این صورت کپی پایدار
/// در ProgramData (برای اجرای توسعه/E2E خارج از نصب).
pub fn ensure_notification_icon(app: Option<&AppHandle>) -> Result<PathBuf, String> {
    if let Some(app) = app {
        if let Ok(resource_dir) = app.path().resource_dir() {
            for candidate in [
                resource_dir
                    .join("resources")
                    .join("icons")
                    .join("notification.png"),
                resource_dir.join("icons").join("notification.png"),
            ] {
                if candidate.is_file() {
                    return Ok(candidate);
                }
            }
        }
    }
    let dir = crate::persistent_data_root().join("assets");
    std::fs::create_dir_all(&dir)
        .map_err(|error| format!("ساخت پوشهٔ آیکون اعلان ناموفق بود: {error}"))?;
    let target = dir.join("notification.png");
    let needs_write = std::fs::read(&target)
        .map(|existing| existing != ICON_BYTES)
        .unwrap_or(true);
    if needs_write {
        let temp = dir.join(format!(
            ".notification-{}.tmp",
            crate::subtitle::extraction::unique_probe_token()
        ));
        std::fs::write(&temp, ICON_BYTES)
            .map_err(|error| format!("نوشتن آیکون اعلان ناموفق بود: {error}"))?;
        if let Err(error) = std::fs::rename(&temp, &target) {
            let _ = std::fs::remove_file(&temp);
            return Err(format!("ثبت نهایی آیکون اعلان ناموفق بود: {error}"));
        }
    }
    Ok(target)
}

/// ثبت هویت اعلان برنامه در HKCU (idempotent، بدون نیاز به Administrator).
pub fn register_app_identity(app: &AppHandle) {
    let icon = match ensure_notification_icon(Some(app)) {
        Ok(path) => path,
        Err(error) => {
            crate::logging::warn("notify", &error);
            return;
        }
    };
    if let Err(error) = platform_register_aumid(APP_USER_MODEL_ID, APP_DISPLAY_NAME, &icon) {
        crate::logging::warn("notify", &format!("ثبت هویت اعلان ناموفق بود: {error}"));
    }
}

/// حذف هویت اعلان هنگام uninstall — فقط کلید متعلق به SubSync.
pub fn unregister_app_identity() {
    if let Err(error) = platform_unregister_aumid(APP_USER_MODEL_ID) {
        crate::logging::warn("notify", &format!("حذف هویت اعلان ناموفق بود: {error}"));
    }
}

/// اعلان پایان یک تسک — اگر کاربر آن نوع را خاموش کرده باشد سکوت می‌شود.
pub fn notify_task_done(app: &AppHandle, kind: &str, title: &str, body: &str) {
    let allowed = {
        let Some(state) = app.try_state::<AppState>() else {
            return;
        };
        let settings = state
            .settings
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let n = &settings.notifications;
        let per_task = match kind {
            KIND_PIPELINE => n.pipeline_done,
            KIND_HARDSUB => n.hardsub_done,
            KIND_SOFTSUB => n.softsub_done,
            _ => false,
        };
        n.enabled && per_task
    };
    if !allowed {
        return;
    }
    let icon = ensure_notification_icon(Some(app)).ok();
    if let Err(error) = platform_show_toast(icon.as_deref(), title, body) {
        crate::logging::warn("notify", &format!("اعلان سیستمی ارسال نشد: {error}"));
    }
}

#[cfg(windows)]
mod win_notify {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use tauri_winrt_notification::{Duration, IconCrop, Toast};

    type Hkey = *mut c_void;
    const HKEY_CURRENT_USER: Hkey = (-2147483647isize) as Hkey;
    const KEY_SET_VALUE: u32 = 0x0002;
    const KEY_WRITE: u32 = 0x20006;
    const REG_SZ: u32 = 1;

    #[link(name = "advapi32")]
    extern "system" {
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
        fn RegSetValueExW(
            hkey: Hkey,
            value_name: *const u16,
            reserved: u32,
            value_type: u32,
            data: *const u8,
            data_len: u32,
        ) -> i32;
        fn RegDeleteTreeW(hkey: Hkey, subkey: *const u16) -> i32;
        fn RegCloseKey(hkey: Hkey) -> i32;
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

    fn set_value(key: Hkey, name: &str, value: &str) -> Result<(), String> {
        let name_w = wide(name);
        let data: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes =
            unsafe { std::slice::from_raw_parts(data.as_ptr() as *const u8, data.len() * 2) };
        let status = unsafe {
            RegSetValueExW(
                key,
                name_w.as_ptr(),
                0,
                REG_SZ,
                bytes.as_ptr(),
                bytes.len() as u32,
            )
        };
        if status != 0 {
            return Err(format!("RegSetValueExW({name}) failed: {status}"));
        }
        Ok(())
    }

    pub fn register_aumid(app_id: &str, display_name: &str, icon: &Path) -> Result<(), String> {
        let subkey = wide(&format!(r"Software\Classes\AppUserModelId\{app_id}"));
        let mut key: Hkey = std::ptr::null_mut();
        let mut disposition = 0u32;
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                std::ptr::null(),
                0,
                KEY_WRITE,
                std::ptr::null(),
                &mut key,
                &mut disposition,
            )
        };
        if status != 0 {
            return Err(format!("RegCreateKeyExW failed: {status}"));
        }
        let _guard = KeyGuard(key);
        // مقدار IconBackgroundColor برای سازگاری با نمونهٔ رسمی unpackaged.
        let _ = KEY_SET_VALUE;
        set_value(key, "DisplayName", display_name)?;
        let icon_text = icon.to_string_lossy();
        // Windows expects a URI for IconUri; plain absolute path works on Win10/11
        // unpackaged apps, but file:/// is accepted broadly.
        let icon_uri = format!("file:///{}", icon_text.replace('\\', "/"));
        set_value(key, "IconUri", &icon_uri)?;
        set_value(key, "IconBackgroundColor", "0")?;
        Ok(())
    }

    pub fn unregister_aumid(app_id: &str) -> Result<(), String> {
        let subkey = wide(&format!(r"Software\Classes\AppUserModelId\{app_id}"));
        let status = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, subkey.as_ptr()) };
        // 2 = ERROR_FILE_NOT_FOUND (already absent)
        if status != 0 && status != 2 {
            return Err(format!("RegDeleteTreeW failed: {status}"));
        }
        Ok(())
    }

    pub fn show_toast(icon: Option<&Path>, title: &str, body: &str) -> Result<(), String> {
        let mut toast = Toast::new(super::APP_USER_MODEL_ID)
            .title(title)
            .text1(body)
            .duration(Duration::Short);
        if let Some(path) = icon {
            toast = toast.icon(path, IconCrop::Square, super::APP_DISPLAY_NAME);
        }
        toast.show().map_err(|error| format!("{error:?}"))
    }
}

#[cfg(windows)]
fn platform_register_aumid(app_id: &str, display_name: &str, icon: &Path) -> Result<(), String> {
    win_notify::register_aumid(app_id, display_name, icon)
}
#[cfg(not(windows))]
fn platform_register_aumid(_app_id: &str, _display_name: &str, _icon: &Path) -> Result<(), String> {
    Ok(())
}

#[cfg(windows)]
fn platform_unregister_aumid(app_id: &str) -> Result<(), String> {
    win_notify::unregister_aumid(app_id)
}
#[cfg(not(windows))]
fn platform_unregister_aumid(_app_id: &str) -> Result<(), String> {
    Ok(())
}

#[cfg(windows)]
fn platform_show_toast(icon: Option<&Path>, title: &str, body: &str) -> Result<(), String> {
    win_notify::show_toast(icon, title, body)
}
#[cfg(not(windows))]
fn platform_show_toast(_icon: Option<&Path>, _title: &str, _body: &str) -> Result<(), String> {
    Err(String::from("اعلان سیستمی فقط روی ویندوز پشتیبانی می‌شود."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notification_identity_and_icon_are_valid() {
        assert_eq!(APP_USER_MODEL_ID, "com.subsync.studio");
        assert_eq!(APP_DISPLAY_NAME, "SubSync Studio");
        assert_eq!(&ICON_BYTES[..8], b"\x89PNG\r\n\x1a\n");
        let icon = ensure_notification_icon(None).expect("icon copy");
        assert!(icon.is_file());
        assert_eq!(std::fs::read(&icon).unwrap(), ICON_BYTES);
    }
}
