//! دستورهای تشخیص زودهنگام عنوان/پوستر — لایهٔ نازک Tauri.
//! `detect_media_identity` کاملاً محلی و سریع است؛ `resolve_media_poster` در
//! thread جدا شبکهٔ کوتاه‌timeout را امتحان می‌کند و هرگز پردازش را بلاک نمی‌کند.

use std::time::Instant;

use crate::media_metadata::{
    detect_identity, resolve_poster_production, MediaIdentity, MediaPoster,
};

#[tauri::command]
pub fn detect_media_identity(paths: Vec<String>) -> MediaIdentity {
    let started = Instant::now();
    let identity = detect_identity(&paths);
    crate::logging::info(
        "metadata",
        &format!(
            "تشخیص زودهنگام عنوان: «{}» ({:?}، {} مسیر، منبع={}) ({}ms)",
            identity.title,
            identity.kind,
            identity.episode_count,
            identity.title_source,
            started.elapsed().as_millis()
        ),
    );
    identity
}

#[tauri::command]
pub async fn resolve_media_poster(paths: Vec<String>) -> MediaPoster {
    let started = Instant::now();
    let poster = tauri::async_runtime::spawn_blocking(move || resolve_poster_production(&paths))
        .await
        .unwrap_or_else(|_| MediaPoster {
            available: false,
            poster_data_url: None,
            source: "none".into(),
            matched_title: None,
            year: None,
            message: Some("جست‌وجوی پوستر ناموفق بود؛ عنوان از نام فایل نمایش داده شد.".into()),
        });
    crate::logging::info(
        "metadata",
        &format!(
            "نتیجهٔ پوستر: available={} source={} title={} ({}ms)",
            poster.available,
            poster.source,
            poster.matched_title.as_deref().unwrap_or("-"),
            started.elapsed().as_millis()
        ),
    );
    poster
}
