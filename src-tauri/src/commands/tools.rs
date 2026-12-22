//! دستور تشخیص ابزارهای خارجی.

use tauri::State;

use crate::models::ToolInfo;
use crate::state::AppState;

/// تشخیص ابزارها در background — هرگز event loop/رابط کاربری را بلاک نمی‌کند.
#[tauri::command]
pub async fn detect_tools(state: State<'_, AppState>) -> Result<Vec<ToolInfo>, String> {
    let overrides = state
        .settings
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .tool_paths
        .clone();
    tauri::async_runtime::spawn_blocking(move || {
        let results = crate::tools::detect_all_cached(&overrides);
        for t in &results {
            let msg = format!(
                "{}: {} {} ({})",
                t.name,
                match t.status {
                    crate::models::ToolStatus::Found => "پیدا شد",
                    crate::models::ToolStatus::Missing => "پیدا نشد",
                    crate::models::ToolStatus::Broken => "خراب/اجرا نمی‌شود",
                },
                t.version.as_deref().unwrap_or(""),
                t.path.as_deref().unwrap_or("-"),
            );
            match t.status {
                crate::models::ToolStatus::Found => crate::logging::info("tools", &msg),
                _ => crate::logging::warn("tools", &msg),
            }
        }
        results
    })
    .await
    .map_err(|error| format!("بررسی ابزارها ناموفق بود: {error}"))
}
