//! دستورات جست‌وجوی سریالی زیرنویس — لایهٔ نازک Tauri + مدیریت نشست‌ها.
//!
//! رویدادها:
//! - `batch-search:item` — نتیجهٔ یک قسمت (`BatchSearchItemEvent`)
//! - `batch-search:done` — نتیجهٔ نهایی (`BatchSearchResult`)
//!
//! فقط یک جست‌وجوی در حال اجرا در هر زمان مجاز است تا درخواست تکراری ساخته نشود.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Instant;

use tauri::{AppHandle, Emitter, State};

use crate::batch_search::{
    self, BatchSearchApplyResult, BatchSearchCandidate, BatchSearchItemEvent,
    BatchSearchItemResult, BatchSearchItemStatus, BatchSearchPlan, BatchSearchResult,
    BatchSearchTarget, GroupSearchPlan, ProviderKeys,
};
use crate::models::VideoEntry;
use crate::providers::{HttpFetchKind, HttpRequest, HttpResponse, ProviderError};
use crate::state::{acquire_batch_op, AppState};

struct SearchSession {
    cancel: Arc<AtomicBool>,
    result: Mutex<BatchSearchResult>,
}

static SEARCH_SESSIONS: LazyLock<Mutex<HashMap<String, Arc<SearchSession>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

static APPLY_IN_FLIGHT: LazyLock<Mutex<HashSet<String>>> =
    LazyLock::new(|| Mutex::new(HashSet::new()));

fn lock_sessions() -> std::sync::MutexGuard<'static, HashMap<String, Arc<SearchSession>>> {
    SEARCH_SESSIONS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

struct ApplyGuard(String);

impl ApplyGuard {
    fn acquire(video_path: &str) -> Result<Self, String> {
        let key = video_path.trim().replace('/', "\\").to_lowercase();
        let mut in_flight = APPLY_IN_FLIGHT
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if !in_flight.insert(key.clone()) {
            return Err(String::from(
                "عملیات اعمال زیرنویس دیگری برای همین ویدیو در حال انجام است؛ منتظر بمانید.",
            ));
        }
        Ok(Self(key))
    }
}

impl Drop for ApplyGuard {
    fn drop(&mut self) {
        APPLY_IN_FLIGHT
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.0);
    }
}

fn valid_search_id(search_id: &str) -> bool {
    let trimmed = search_id.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 128
        && trimmed
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
}

fn provider_keys() -> ProviderKeys {
    let opensubtitles = crate::providers::opensubtitles::retrieve_api_key()
        .map_err(|error| {
            crate::logging::warn(
                "batch-search",
                &format!("خواندن وضعیت کلید OpenSubtitles ناموفق بود: {error}"),
            );
            error
        })
        .ok()
        .flatten()
        .map(|key| key.trim().to_string())
        .filter(|key| !key.is_empty());
    let subdl = crate::providers::subdl::retrieve_api_key()
        .map_err(|error| {
            crate::logging::warn(
                "batch-search",
                &format!("خواندن وضعیت کلید SubDL ناموفق بود: {error}"),
            );
            error
        })
        .ok()
        .flatten()
        .map(|key| key.trim().to_string())
        .filter(|key| !key.is_empty());
    ProviderKeys {
        opensubtitles,
        subdl,
    }
}

fn fixture_dir_from_env() -> Option<PathBuf> {
    std::env::var_os("SUBSYNC_PROVIDER_FIXTURE_DIR")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn normalize_path_key(path: &str) -> String {
    path.trim().replace('/', "\\").to_lowercase()
}

fn resolve_entries(state: &AppState, video_paths: &[String]) -> Result<Vec<VideoEntry>, String> {
    let library = state.library.lock().unwrap_or_else(PoisonError::into_inner);
    let mut by_key: HashMap<String, VideoEntry> = HashMap::new();
    for entry in library.iter() {
        by_key.insert(normalize_path_key(&entry.path), entry.clone());
    }
    drop(library);

    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    for raw in video_paths {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = normalize_path_key(trimmed);
        if !seen.insert(key.clone()) {
            continue;
        }
        let Some(entry) = by_key.get(&key).cloned() else {
            return Err(format!(
                "ویدیوی «{trimmed}» در کتابخانه نیست — ابتدا پوشه را اسکن کنید."
            ));
        };
        entries.push(entry);
    }
    if entries.is_empty() {
        return Err(String::from("هیچ ویدیویی برای جست‌وجو انتخاب نشده است."));
    }
    Ok(entries)
}

fn resolve_entry(state: &AppState, video_path: &str) -> Result<VideoEntry, String> {
    let key = normalize_path_key(video_path);
    let library = state.library.lock().unwrap_or_else(PoisonError::into_inner);
    library
        .iter()
        .find(|entry| normalize_path_key(&entry.path) == key)
        .cloned()
        .ok_or_else(|| String::from("این ویدیو در کتابخانه نیست — ابتدا پوشه را اسکن کنید."))
}

/// تشخیص نوع دسته و عبارت یکجای جست‌وجوی گروهی (بدون شبکه/Provider).
#[tauri::command]
pub fn build_group_search_plan(
    state: State<'_, AppState>,
    video_paths: Vec<String>,
) -> Result<GroupSearchPlan, String> {
    let entries = resolve_entries(&state, &video_paths)?;
    Ok(batch_search::build_group_search_plan(&entries))
}

/// باز کردن یک جست‌وجوی گوگل برای کل گروه — دقیقاً یک لانچ مرورگر.
#[tauri::command]
pub fn open_group_subtitle_search(
    state: State<'_, AppState>,
    video_paths: Vec<String>,
    query: String,
) -> Result<crate::internet_search::InternetSearchOutcome, String> {
    let entries = resolve_entries(&state, &video_paths)?;
    let plan = batch_search::build_group_search_plan(&entries);
    let trimmed = query.trim();
    let effective = if trimmed.is_empty() {
        plan.query.as_deref()
    } else {
        Some(trimmed)
    };
    let outcome = crate::internet_search::open_google_search(effective)?;
    crate::logging::info(
        "group-search",
        &format!(
            "جست‌وجوی گروهی در مرورگر باز شد — {} ویدیو — query={}",
            entries.len(),
            outcome.query
        ),
    );
    Ok(outcome)
}

/// تشخیص نوع دسته (سریال/مجموعهٔ فیلم/نامرتبط) و فهرست قسمت‌ها بدون هیچ درخواست شبکه‌ای.
#[tauri::command]
pub fn classify_subtitle_search(
    state: State<'_, AppState>,
    video_paths: Vec<String>,
) -> Result<BatchSearchPlan, String> {
    let entries = resolve_entries(&state, &video_paths)?;
    let keys = provider_keys();
    Ok(batch_search::build_plan(
        &entries,
        keys.available_providers(),
    ))
}

/// شروع جست‌وجوی گروهی — هر قسمت با هویت خودش و هم‌زمانی محدود جست‌وجو می‌شود.
#[tauri::command]
pub fn start_batch_subtitle_search(
    app: AppHandle,
    state: State<'_, AppState>,
    search_id: String,
    video_paths: Vec<String>,
) -> Result<BatchSearchResult, String> {
    if !valid_search_id(&search_id) {
        return Err(String::from("شناسهٔ جست‌وجوی گروهی نامعتبر است."));
    }
    {
        let sessions = lock_sessions();
        if sessions.get(&search_id).is_some() {
            return Err(String::from("این شناسهٔ جست‌وجو تکراری است."));
        }
        if sessions.values().any(|session| {
            session
                .result
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .running
        }) {
            return Err(String::from(
                "یک جست‌وجوی گروهی دیگر در حال اجراست؛ ابتدا آن را تمام یا لغو کنید.",
            ));
        }
    }
    let entries = resolve_entries(&state, &video_paths)?;
    let keys = provider_keys();
    let available_providers = keys.available_providers();
    if available_providers.is_empty() {
        return Err(String::from(
            "هیچ منبع جست‌وجوی آنلاینی فعال نیست — کلید API OpenSubtitles یا SubDL را در تنظیمات ذخیره کنید.",
        ));
    }
    let plan = batch_search::build_plan(&entries, available_providers);
    let guard = acquire_batch_op(&state.ops)?;
    let cancel = guard.cancel.clone();

    let initial_items: Vec<BatchSearchItemResult> = plan
        .targets
        .iter()
        .map(|target| BatchSearchItemResult {
            video_path: target.video_path.clone(),
            video_file_name: target.video_file_name.clone(),
            title: target.title.clone(),
            query: target.query.clone(),
            is_episode: target.is_episode,
            season: target.season,
            episode: target.episode,
            status: BatchSearchItemStatus::Pending,
            candidates: Vec::new(),
            provider_reports: Vec::new(),
            message: None,
        })
        .collect();
    let initial = BatchSearchResult {
        search_id: search_id.clone(),
        kind: plan.kind.clone(),
        title: plan.title.clone(),
        total: plan.targets.len(),
        completed: 0,
        running: true,
        cancelled: false,
        available_providers: plan.available_providers.clone(),
        items: initial_items,
        duration_ms: 0,
    };
    let session = Arc::new(SearchSession {
        cancel,
        result: Mutex::new(initial.clone()),
    });
    {
        let mut sessions = lock_sessions();
        // فقط چند نشست تمام‌شدهٔ قبلی را نگه می‌داریم؛ نشست در حال اجرا حذف نمی‌شود.
        while sessions.len() >= 8 {
            let removable = sessions.iter().find_map(|(id, candidate)| {
                if id == &search_id {
                    None
                } else {
                    let running = candidate
                        .result
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .running;
                    (!running).then(|| id.clone())
                }
            });
            let Some(id) = removable else { break };
            sessions.remove(&id);
        }
        sessions.insert(search_id.clone(), Arc::clone(&session));
    }

    let app_for_worker = app.clone();
    let search_id_worker = search_id.clone();
    let session_worker = Arc::clone(&session);
    let targets: Vec<BatchSearchTarget> = plan.targets.clone();
    let kind = plan.kind;
    let title = plan.title;
    let providers_order = plan.available_providers;
    let keys_worker = keys.clone();
    let cancel_worker = Arc::clone(&session_worker.cancel);

    let spawn_result = std::thread::Builder::new()
        .name("subtitle-batch-search".into())
        .spawn(move || {
            let _guard = guard;
            let started = Instant::now();
            let fixture_dir = fixture_dir_from_env();
            let fetch = move |request: &HttpRequest| -> Result<HttpResponse, ProviderError> {
                match fixture_dir.as_deref() {
                    Some(dir) => batch_search::fixture_response(dir, request),
                    None => crate::providers::ureq_fetch(request),
                }
            };
            let fetch_kind = HttpFetchKind::Injected(&fetch);
            let total = targets.len();
            let session_for_items = Arc::clone(&session_worker);
            let search_id_for_items = search_id_worker.clone();
            let app_for_items = app_for_worker.clone();
            let on_item = move |item: BatchSearchItemResult, completed: usize| {
                {
                    let mut snapshot = session_for_items
                        .result
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner);
                    if let Some(slot) = snapshot
                        .items
                        .iter_mut()
                        .find(|existing| existing.video_path == item.video_path)
                    {
                        *slot = item.clone();
                    }
                    snapshot.completed = completed.min(snapshot.total);
                }
                let _ = app_for_items.emit(
                    "batch-search:item",
                    BatchSearchItemEvent {
                        search_id: search_id_for_items.clone(),
                        item,
                        completed,
                        total,
                    },
                );
            };
            let mut final_result = batch_search::run_batch_search_with_fetch(
                &search_id_worker,
                kind,
                &title,
                &targets,
                &providers_order,
                &keys_worker,
                fetch_kind,
                cancel_worker.as_ref(),
                &on_item,
            );
            final_result.running = false;
            final_result.duration_ms = started.elapsed().as_millis() as u64;
            {
                let mut snapshot = session_worker
                    .result
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                *snapshot = final_result.clone();
            }
            let _ = app_for_worker.emit("batch-search:done", final_result);
            // guard اینجا drop می‌شود و اسلات batch آزاد می‌شود.
        });

    if let Err(error) = spawn_result {
        lock_sessions().remove(&search_id);
        return Err(format!("شروع Thread جست‌وجوی گروهی ناموفق بود: {error}"));
    }
    Ok(initial)
}

/// لغو جست‌وجوی در حال اجرا — کارهای بعدی متوقف و نتایج انجام‌شده حفظ می‌شوند.
#[tauri::command]
pub fn cancel_batch_subtitle_search(search_id: String) -> bool {
    let sessions = lock_sessions();
    let Some(session) = sessions.get(&search_id) else {
        return false;
    };
    let running = session
        .result
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .running;
    if running {
        session.cancel.store(true, Ordering::SeqCst);
        true
    } else {
        false
    }
}

#[tauri::command]
pub fn get_batch_subtitle_search(search_id: String) -> Option<BatchSearchResult> {
    let sessions = lock_sessions();
    sessions.get(&search_id).map(|session| {
        session
            .result
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    })
}

#[tauri::command]
pub fn clear_batch_subtitle_search(search_id: String) -> bool {
    let mut sessions = lock_sessions();
    let is_running = sessions
        .get(&search_id)
        .map(|session| {
            session
                .result
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .running
        })
        .unwrap_or(false);
    if is_running {
        return false;
    }
    if let Some(session) = sessions.remove(&search_id) {
        session.cancel.store(true, Ordering::SeqCst);
        true
    } else {
        false
    }
}

/// اعمال کاندیدای انتخاب‌شده روی قسمت خودش — بدون بازنویسی/اتصال به قسمت اشتباه.
#[tauri::command]
pub async fn apply_batch_search_candidate(
    state: State<'_, AppState>,
    video_path: String,
    candidate: BatchSearchCandidate,
) -> Result<BatchSearchApplyResult, String> {
    let entry = resolve_entry(&state, &video_path)?;
    let keys = provider_keys();
    let guard = ApplyGuard::acquire(&entry.path)?;
    let cancel = AtomicBool::new(false);
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = guard;
        let fixture_dir = fixture_dir_from_env();
        let fetch = move |request: &HttpRequest| -> Result<HttpResponse, ProviderError> {
            match fixture_dir.as_deref() {
                Some(dir) => batch_search::fixture_response(dir, request),
                None => crate::providers::ureq_fetch(request),
            }
        };
        let fetch_kind = HttpFetchKind::Injected(&fetch);
        batch_search::apply_candidate_with_fetch(&entry, &candidate, &keys, fetch_kind, &cancel)
    })
    .await
    .map_err(|error| format!("خطای Thread اعمال زیرنویس گروهی: {error}"))
}
