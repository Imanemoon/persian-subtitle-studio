//! دستورات دریافت و ذخیره تنظیمات + بازکردن صفحهٔ رسمی کلیدهای API.

use tauri::{AppHandle, Manager, State};

use crate::settings::Settings;
use crate::state::{AppPaths, AppState};

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Settings {
    state
        .settings
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
}

#[tauri::command]
pub fn save_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: Settings,
) -> Result<Settings, String> {
    // بخش‌های server-owned از وضعیت ذخیره‌شده حفظ می‌شوند — draft فرانت ممکن
    // است کهنه باشد و نباید cooldown/وضعیت بک‌اند را بازنویسی کند
    let mut clean = settings.sanitized();
    clean.update_check = state
        .settings
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .update_check
        .clone();

    clean.validate_hardsub_typographies()?;
    let paths = app.state::<AppPaths>();
    crate::settings::save(&paths.config_dir, &clean)?;
    *state.settings.lock().unwrap() = clean.clone();
    crate::logging::info("settings", "تنظیمات ذخیره شد");
    Ok(clean)
}

/// URLهای رسمی دریافت کلید API — فقط همین دو آدرس مجازند؛ ورودی فرانت هرگز
/// URL نیست (فقط شناسهٔ provider) تا هیچ لینک غیررسمی یا تزریقی باز نشود.
/// - SubSource: کلید از صفحهٔ پروفایل حساب کاربری در سایت رسمی ساخته می‌شود.
/// - OpenSubtitles: صفحهٔ رسمی API keys در opensubtitles.com.
fn provider_api_page_url(provider: &str) -> Option<&'static str> {
    match provider {
        "subsource" => Some("https://subsource.net/"),
        "opensubtitles" => Some("https://www.opensubtitles.com/en/apikeys"),
        "subdl" => Some("https://subdl.com/api"),
        _ => None,
    }
}

/// بازکردن صفحهٔ رسمی دریافت کلید API در مرورگر — بدون shell؛ همان الگوی
/// امن `open_release_page` (مسیر مستقیم explorer.exe، URL از allowlist ثابت
/// بک‌اند می‌آید نه از ورودی کاربر).
#[tauri::command]
pub fn open_provider_api_page(provider: String) -> Result<(), String> {
    let url = provider_api_page_url(&provider).ok_or_else(|| {
        format!("شناسهٔ provider ناشناخته است: {provider} — فقط subsource، opensubtitles و subdl مجازند.")
    })?;
    crate::logging::info(
        "settings",
        &format!("بازکردن صفحهٔ رسمی کلید API برای {provider}"),
    );
    std::process::Command::new("explorer")
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("بازکردن مرورگر ناموفق بود: {e}"))
}

#[cfg(test)]
mod tests {
    use super::provider_api_page_url;

    #[test]
    fn provider_urls_are_official_and_https() {
        assert_eq!(
            provider_api_page_url("subsource"),
            Some("https://subsource.net/")
        );
        assert_eq!(
            provider_api_page_url("opensubtitles"),
            Some("https://www.opensubtitles.com/en/apikeys")
        );
        assert_eq!(
            provider_api_page_url("subdl"),
            Some("https://subdl.com/api")
        );
        assert_eq!(provider_api_page_url("unknown"), None);
        assert_eq!(provider_api_page_url(""), None);
    }
}
