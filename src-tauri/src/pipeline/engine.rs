//! موتور اجرای pipeline — هر مرحله فقط هسته‌های موجود را صدا می‌زند؛
//! هیچ منطق استخراج/دانلود/آرشیو/سینک تکرار نمی‌شود و هیچ تصمیمی
//! خودکار گرفته نمی‌شود.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::history::HistoryStatus;
use crate::models::{AnalysisStatus, SubtitleKind, VideoEntry};
use crate::settings::SubtitleOutputMode;
use crate::state::AppState;
use crate::subsource::plan::{
    create_download_plan, inspect_persian_sidecars, SkipReasonCode, SkippedDownload,
};

use super::types::{
    AutoDecisionRecord, DecisionKind, DecisionOptionPayload, ItemArtifacts, ItemOutcome,
    ItemRuntime, PipelineCounts, PipelineEvent, PipelineInput, PipelineItemSnapshot, PipelineStage,
    PipelineStatus, PipelineSummary, PreSelectionArtifact, RecoveryActions, StageStatus,
};
use super::{PipelineControl, WaitExit};

/// خطای سطح run — پس از هر Err، آیتم‌های باز mark می‌شوند و run_worker
/// خلاصهٔ نهایی را از snapshot می‌سازد (nested result — panic جدا از Err).
#[derive(Debug)]
pub(crate) enum PipelineError {
    Cancelled,
    Fatal(String),
}

/// پایان lifecycle worker — خلاصهٔ نهایی داخل boundary؛ پاک‌سازی بیرون آن.
/// وابستگی‌های بیرونی pipeline — در تولید مقدار واقعی، در تست تزریق‌شدنی.
/// هیچ رفتار شاخه‌ای جدیدی به تولید اضافه نمی‌کند؛ فقط جای درز برای آزمون.
pub(crate) struct PipelineIo<'a> {
    /// بازیابی API key از مخزن کلید (همان `retrieve_api_key` در تولید).
    pub key_provider: &'a (dyn Fn() -> Result<Option<String>, String> + Send + Sync),
    /// ریشهٔ staging دانلود — `None` = فضای موقت واحد برنامه (رفتار تولید).
    pub staging_base: Option<&'a std::path::Path>,
    /// پوشهٔ مقصد گزارش batch — `None` = گزارش غیرفعال (تست‌ها بدون نیاز).
    pub report_dir: Option<&'a std::path::Path>,
    /// آیا این run در حالت خودکار است — برای گزارش batch.
    pub auto_mode: bool,
    /// جست‌وجوی چندمنبعهٔ جایگزین — `None` = غیرفعال (تست‌های قدیمی)؛
    /// production همیشه Some با کلید Credential Manager.
    pub provider_search: Option<ProviderSearchIo<'a>>,
    /// تاریخچهٔ ماندگار — `None` = غیرفعال (تست‌ها بدون نیاز).
    pub history: Option<HistoryIo<'a>>,
}

/// پیکربندی ثبت تاریخچه — مقصد فایل + لینک retry (فقط برای اجرای تلاش دوباره).
#[derive(Debug, Clone)]
pub struct HistoryIo<'a> {
    pub dir: &'a std::path::Path,
    pub retry_of: Option<String>,
}

/// پیکربندی runtime جست‌وجوی Provider — کلید + seam شبکه.
#[derive(Clone)]
pub struct ProviderSearchIo<'a> {
    /// کلید OpenSubtitles از Credential Manager — خالی = منبع غیرفعال
    pub os_api_key: String,
    /// کلید SubDL از Credential Manager — None/خالی = منبع غیرفعال
    pub subdl_api_key: Option<String>,
    pub fetch: crate::providers::HttpFetchKind<'a>,
    /// آمار رتبه‌بندی — None = غیرفعال (تست‌های قدیمی)؛ RefCell چون worker
    /// تک‌نخ است و تغییر امضای run_worker به‌سرِ یک آمار بی‌ارزش است
    pub stats: Option<&'a std::cell::RefCell<crate::providers::ranking::ProviderStats>>,
    /// مقصد ذخیرهٔ آمار پس از هر نتیجه — None = بدون persist
    pub stats_dir: Option<&'a std::path::Path>,
}

impl ProviderSearchIo<'_> {
    /// ثبت نتیجهٔ یک منبع + ذخیرهٔ اتمیک؛ آمار حیاتی نیست — شکست فقط لاگ.
    fn record_stat(
        &self,
        provider: &str,
        outcome: crate::providers::ranking::ProviderOutcome,
        elapsed_ms: u128,
    ) {
        if let Some(stats) = self.stats {
            stats
                .borrow_mut()
                .record(provider, outcome, elapsed_ms as u64);
            if let Some(dir) = self.stats_dir {
                crate::providers::ranking::save_stats(dir, &stats.borrow());
            }
        }
    }
}

pub(crate) fn run_worker(
    state: &AppState,
    control: &Arc<PipelineControl>,
    cleanup: super::WorkerCleanup<'_>,
    input: PipelineInput,
    sink: &super::SinkStore,
    io: &PipelineIo<'_>,
) {
    let lifecycle = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // گزارش batch — برای هر وضعیت پایانی (موفق/لغو/شکست) یک‌بار؛ شکست
        // نوشتن گزارش هرگز نتیجهٔ پردازش را خراب یا منکر نمی‌شود
        let write_report = |summary: &PipelineSummary| -> Option<String> {
            let dir = io.report_dir?;
            match super::report::write_batch_report(dir, summary, io.auto_mode) {
                Ok(path) => {
                    crate::logging::info(
                        "pipeline",
                        &format!("گزارش batch ذخیره شد: {}", path.display()),
                    );
                    None
                }
                Err(err) => {
                    crate::logging::warn(
                        "pipeline",
                        &format!("ذخیرهٔ گزارش batch ناموفق بود: {err}"),
                    );
                    Some(format!("ذخیرهٔ گزارش batch ناموفق بود: {err}"))
                }
            }
        };
        // تاریخچهٔ ماندگار — هم‌مسیر با گزارش، برای هر وضعیت پایانی یک‌بار؛
        // شکست ثبت فقط هشدار است و هرگز نتیجهٔ پردازش را خراب یا منکر نمی‌کند
        let write_history = |summary: &PipelineSummary| {
            let Some(history) = &io.history else { return };
            let record = history_input_from_summary(summary, history, io.auto_mode);
            match crate::history::record_run(history.dir, &record) {
                Ok(()) => crate::logging::info(
                    "history",
                    &format!(
                        "{} رکورد تاریخچه ثبت شد (run {})",
                        record.items.len(),
                        summary.run_id
                    ),
                ),
                Err(err) => {
                    crate::logging::warn("history", &format!("ثبت تاریخچه ناموفق بود: {err}"))
                }
            }
        };
        match run_pipeline_body(state, control, input, sink, io) {
            Ok(mut summary) => {
                // ۱) موفق
                if let Some(warning) = write_report(&summary) {
                    summary.warnings.push(warning);
                }
                write_history(&summary);
                summary
            }
            Err(PipelineError::Cancelled) => {
                // ۲) لغو
                let mut summary = summary_from_control(
                    control,
                    true,
                    PipelineStatus::Cancelled,
                    "pipeline لغو شد.",
                );
                for item in &mut summary.items {
                    if item.outcome.is_none() {
                        item.outcome = Some(ItemOutcome::Cancelled);
                    }
                }
                summary.counts.decisions_pending = 0;
                if let Some(warning) = write_report(&summary) {
                    summary.warnings.push(warning);
                }
                write_history(&summary);
                summary
            }
            Err(PipelineError::Fatal(reason)) => {
                // ۳) خطای عادی → Failed
                let mut summary =
                    summary_from_control(control, false, PipelineStatus::Failed, reason.clone());
                summary.warnings.push(reason);
                if let Some(warning) = write_report(&summary) {
                    summary.warnings.push(warning);
                }
                write_history(&summary);
                summary
            }
        }
    }));
    // وضعیت پایانی همیشه با خلاصه هم‌راستا می‌شود — حتی در مسیر panic/fail.
    if let Ok(summary) = &lifecycle {
        control.set_status(summary.status);
        control.set_active(0);
        control.set_current_file(None);
        control.set_cancelling(false);
    }
    match lifecycle {
        Ok(summary) => super::emit_to(sink, PipelineEvent::Done { summary }),
        // ۴) panic — خلاصهٔ Failed + fallback emit داخل boundary خودش
        Err(panic_payload) => {
            control.set_status(PipelineStatus::Failed);
            control.set_active(0);
            control.set_current_file(None);
            control.set_cancelling(false);
            let mut summary = summary_from_control(
                control,
                false,
                PipelineStatus::Failed,
                "panic در اجرای pipeline — خلاصهٔ ناقص",
            );
            // تاریخچه در مسیر panic هم ثبت می‌شود — آیتم‌های بدون نتیجهٔ نهایی
            // صادقانه Failed با همان دلیل ثبت می‌شوند (شکست ثبت هرگز panic نمی‌کند)
            if let Some(history) = io.history.as_ref() {
                let record = history_input_from_summary(&summary, history, io.auto_mode);
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    if let Err(err) = crate::history::record_run(history.dir, &record) {
                        crate::logging::warn("history", &format!("ثبت تاریخچه ناموفق بود: {err}"));
                    }
                }));
            }
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                super::emit_to(
                    sink,
                    PipelineEvent::Done {
                        summary: summary.clone(),
                    },
                );
            }));
            summary.warnings.push("panic در اجرای pipeline".into());
            super::emit_to(sink, PipelineEvent::Done { summary });
            drop(panic_payload);
        }
    }
    drop(cleanup); // ترتیب قطعی: حذف control (چک run_id) → رهایی اسلات — داخل Drop
}

fn summary_from_control(
    control: &PipelineControl,
    cancelled: bool,
    status: PipelineStatus,
    message: impl Into<String>,
) -> PipelineSummary {
    let g = control.lock_inner();
    PipelineSummary {
        run_id: control.run_id().to_string(),
        status,
        cancelled,
        counts: g.counts,
        items: g.items.clone(),
        invalid_selections: g.invalid_selections.clone(),
        staged_paths: g.staged_paths.clone(),
        warnings: g.warnings.clone(),
        key_store_error: g.key_store_error.clone(),
        search_hint: g.search_hint.clone(),
        duration_ms: control.started.elapsed().as_millis() as u64,
        ephemeral: true,
    }
    .with_message(message.into())
}

trait WithMessage {
    fn with_message(self, message: String) -> Self;
}
impl WithMessage for PipelineSummary {
    fn with_message(mut self, message: String) -> Self {
        self.warnings.push(message);
        self
    }
}

/// نگاشت خلاصهٔ run به ورودی ثبت تاریخچه — ۱:۱ از outcome واقعی هر آیتم؛
/// هیچ طبقه‌بندی یا موفقیتی ساختگی نمی‌شود. آیتم بدون نتیجهٔ نهایی (فقط در
/// مسیر panic رخ می‌دهد) صادقانه Failed با همان پیام run ثبت می‌شود.
fn history_input_from_summary(
    summary: &PipelineSummary,
    history: &HistoryIo<'_>,
    auto_mode: bool,
) -> crate::history::RecordRunInput {
    let items = summary
        .items
        .iter()
        .map(|item| {
            let (status, reason, output_path) = match &item.outcome {
                Some(ItemOutcome::AlreadySynced) => (HistoryStatus::Success, None, None),
                Some(ItemOutcome::Synced { output_path }) => {
                    (HistoryStatus::Success, None, Some(output_path.clone()))
                }
                Some(ItemOutcome::SoftSubbed { video_path }) => (
                    HistoryStatus::Success,
                    None,
                    Some(video_path.clone()),
                ),
                Some(ItemOutcome::Hardsubbed) => (HistoryStatus::Success, None, None),
                Some(ItemOutcome::OutputConflict { preserved_path }) => (
                    HistoryStatus::Conflict,
                    Some(format!("فایل تعارض حفظ شد: {preserved_path}")),
                    None,
                ),
                Some(ItemOutcome::UnchangedLowQuality { reason }) => {
                    (HistoryStatus::Unchanged, reason.clone(), None)
                }
                Some(ItemOutcome::NeedsReview { reason }) => {
                    (HistoryStatus::NeedsReview, Some(reason.clone()), None)
                }
                Some(ItemOutcome::NeedsApiKey) => (
                    HistoryStatus::Failed,
                    Some("برای دانلود به API key نیاز است — کلید را در تنظیمات وارد کنید.".into()),
                    None,
                ),
                Some(ItemOutcome::KeyStoreUnavailable { reason }) => (
                    HistoryStatus::Failed,
                    Some(format!("مخزن کلید در دسترس نیست: {reason}")),
                    None,
                ),
                Some(ItemOutcome::Skipped { reason }) => {
                    (HistoryStatus::Skipped, Some(reason.clone()), None)
                }
                Some(ItemOutcome::Failed { reason }) => {
                    (HistoryStatus::Failed, Some(reason.clone()), None)
                }
                Some(ItemOutcome::Cancelled) => (HistoryStatus::Cancelled, None, None),
                None => (
                    HistoryStatus::Failed,
                    Some("run بدون نتیجهٔ نهایی برای این آیتم پایان یافت (panic) — پردازش ناتمام ماند.".into()),
                    None,
                ),
            };
            crate::history::RecordItemInput {
                video_path: item.video_path.clone(),
                video_file_name: item.video_file_name.clone(),
                status,
                reason,
                output_path,
                offset_seconds: item.artifacts.offset_seconds,
                hardsub_provenance: item.artifacts.hardsub_provenance.clone(),
                sync_strategy: item.artifacts.sync_strategy.clone(),
                failure_stage: Some(serde_plain_stage(item.stage)),
            }
        })
        .collect();
    crate::history::RecordRunInput {
        run_id: summary.run_id.clone(),
        auto_mode,
        retry_of: history.retry_of.clone(),
        completed_at_ms: now_epoch_ms(),
        duration_ms: summary.duration_ms,
        items,
    }
}

/// برچسب مرحله به‌صورت variant name (مثل "syncing") — خوانا با نقشهٔ برچسب فرانت.
fn serde_plain_stage(stage: PipelineStage) -> String {
    match stage {
        PipelineStage::Validating => "validating",
        PipelineStage::Scanning => "scanning",
        PipelineStage::EvaluatingExisting => "evaluatingExisting",
        PipelineStage::Analyzing => "analyzing",
        PipelineStage::Extracting => "extracting",
        PipelineStage::DetectingHardsub => "detectingHardsub",
        PipelineStage::Downloading => "downloading",
        PipelineStage::PlanningArchives => "planningArchives",
        PipelineStage::ExtractingArchives => "extractingArchives",
        PipelineStage::ProviderSearch => "providerSearch",
        PipelineStage::SelectingSyncInput => "selectingSyncInput",
        PipelineStage::Syncing => "syncing",
        PipelineStage::Finalizing => "finalizing",
        PipelineStage::Done => "done",
    }
    .into()
}

fn now_epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

// ---------------------------------------------------------------------
// بدنهٔ pipeline — stage barriers با per-video snapshots
// ---------------------------------------------------------------------

pub(crate) fn run_pipeline_body(
    state: &AppState,
    control: &Arc<PipelineControl>,
    input: PipelineInput,
    sink: &super::SinkStore,
    io: &PipelineIo<'_>,
) -> Result<PipelineSummary, PipelineError> {
    let started = Instant::now();
    let cancel = control.cancel_flag().clone();
    let ensure_running = || -> Result<(), PipelineError> {
        if control.is_cancelled() || cancel.load(Ordering::SeqCst) {
            Err(PipelineError::Cancelled)
        } else {
            Ok(())
        }
    };
    let mut counts = PipelineCounts::default();
    let mut warnings: Vec<String> = Vec::new();
    let mut staged_paths: Vec<String> = Vec::new();
    // ریشه‌های staging این اجرا تا پایان فاز آرشیو زنده می‌مانند و در هر
    // خروجی (موفق/ناموفق/لغو) توسط Drop پاک می‌شوند.
    let mut staging_guard = crate::subsource::staging::StagingCleanupGuard::new();
    let mut items: Vec<ItemRuntime> = Vec::new();

    macro_rules! push_state {
        ($msg:expr) => {{
            control.set_message($msg);
            control.set_counts(counts);
            super::emit_to(
                sink,
                PipelineEvent::State {
                    snapshot: control.snapshot(),
                },
            );
        }};
    }

    // ---- S0: Validating ----
    control.set_stage(PipelineStage::Validating);
    push_state!("اعتبارسنجی ورودی و ابزارها…");
    let (paths, context_paths, user_subtitles) = match &input {
        PipelineInput::Files {
            paths,
            context_paths,
            user_subtitles,
        } if !paths.is_empty() => (paths.clone(), context_paths.clone(), user_subtitles.clone()),
        _ => return Err(PipelineError::Fatal("هیچ ویدیویی انتخاب نشده است.".into())),
    };
    let settings = state.settings.lock().unwrap().clone();
    let preset = settings.processing_preset;
    let sync_workers = settings.processing.sync_workers.max(1) as usize;
    let softsub_mode = settings.processing.subtitle_output_mode == SubtitleOutputMode::SoftSub;
    // میان‌بر نام فایل/گروه فقط وقتی فعال است که کاربر «Force Hardsub» را
    // روشن نکرده باشد؛ در حالت اجبار، مسیر عادی تشخیص کامل اجرا می‌شود.
    let force_hardsub = settings.hardsub.force_hardsub;
    // سیاست پردازش یکتا: خودکار — تصمیم‌های امنِ بااطمینان بک‌اند خودش می‌گیرد
    // (با ثبت دلیل در autoDecision) و موارد نامطمئن به NeedsReview می‌رود؛
    // هرگز حدس نامطمئن نمی‌زند و هیچ مانع تصمیم وسط پردازش بالا نمی‌آید.
    // preset فقط بین سقف‌های داخلی و محدود انتخاب می‌کند؛ مقدار آزاد از کاربر نیست.
    let auto_mode = true;
    let max_sync_attempts = preset.max_sync_strategies();
    let _tools = resolve_all_tools(state);
    ensure_running()?;

    // ---- S1: Scanning ----
    control.set_stage(PipelineStage::Scanning);
    push_state!("اسکن دقیق فایل‌های انتخاب‌شده…");
    let scan_out = crate::scanner::scan_selected_files(&paths, &cancel, &mut |p| {
        control.set_current_file(Some(p.current_path.clone()));
        control.set_message(format!("اسکن: {}", p.current_path));
        super::emit_to(
            sink,
            PipelineEvent::State {
                snapshot: control.snapshot(),
            },
        );
    });
    if scan_out.summary.cancelled {
        mark_all_cancelled(control);
        return Err(PipelineError::Cancelled);
    }
    control.set_invalid_selections(scan_out.issues.clone());
    warnings.extend(scan_out.warnings.iter().cloned());
    for entry in &scan_out.entries {
        items.push(ItemRuntime {
            video_path: entry.path.clone(),
            video_file_name: entry.file_name.clone(),
            show_name: entry.show_name.clone(),
            season: entry.season,
            episode: entry.episode,
            stage: PipelineStage::Scanning,
            stage_status: StageStatus::Done,
            outcome: None,
            artifacts: ItemArtifacts::default(),
            sidecar_valid: Vec::new(),
            sidecar_conflicts: Vec::new(),
            inspection_failed: false,
            has_sidecar: false,
            embedded_stream_index: None,
            generated_sync_input: false,
            archive_sources: Vec::new(),
        });
    }
    // جایگزینی کامل کتابخانه (قرارداد اسکن) + رویداد
    // کتابخانه = آیتم‌های انتخاب‌شده + زمینهٔ هم‌پوشه (Watch Folder). زمینه
    // فقط برای کشف بین‌فایلی است و هیچ آیتم پردازشی نمی‌سازد.
    let mut library_entries = scan_out.entries.clone();
    if !context_paths.is_empty() {
        let context_out = crate::scanner::scan_selected_files(&context_paths, &cancel, &mut |_| {});
        if context_out.summary.cancelled {
            mark_all_cancelled(control);
            return Err(PipelineError::Cancelled);
        }
        for entry in context_out.entries {
            if !library_entries
                .iter()
                .any(|existing| existing.path.eq_ignore_ascii_case(&entry.path))
            {
                library_entries.push(entry);
            }
        }
    }
    {
        let mut lib = state.library.lock().unwrap();
        *lib = library_entries.clone();
    }
    super::emit_to(
        sink,
        PipelineEvent::LibraryReplaced {
            entries: library_entries,
        },
    );
    sync_all(control, sink, &items);
    ensure_running()?;

    // ---- S2: EvaluatingExisting ----
    control.set_stage(PipelineStage::EvaluatingExisting);
    push_state!("بررسی زیرنویس‌های موجود (بازبینی تازهٔ فایل‌سیستم)…");
    for rt in items.iter_mut() {
        if cancel.load(Ordering::SeqCst) {
            mark_all_cancelled(control);
            return Err(PipelineError::Cancelled);
        }
        rt.stage = PipelineStage::EvaluatingExisting;
        let video = PathBuf::from(&rt.video_path);
        match inspect_persian_sidecars(&video) {
            Ok(inspection) => {
                let synced = inspection
                    .valid
                    .iter()
                    .any(|p| crate::output_naming::is_synced_sidecar_path(&video, p));
                rt.sidecar_valid = inspection.valid.clone();
                rt.sidecar_conflicts = inspection.conflicts.clone();
                rt.artifacts.sidecar_conflicts = inspection.conflicts.clone();
                rt.artifacts.valid_sidecar_paths = inspection
                    .valid
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect();
                if synced && !softsub_mode {
                    rt.outcome = Some(ItemOutcome::AlreadySynced);
                    counts.already_synced += 1;
                    rt.stage_status = StageStatus::Done;
                } else {
                    rt.stage_status = StageStatus::Done;
                }
            }
            Err(_) => {
                rt.inspection_failed = true;
                rt.stage_status = StageStatus::Skipped {
                    reason: "بازبینی sidecarها ناموفق بود — fail-closed".into(),
                };
            }
        }
        emit_item(control, sink, rt);
    }
    set_counts_snapshot(control, &mut counts);
    ensure_running()?;

    // ---- S2.5: زیرنویس‌های ارائه‌شده توسط کاربر ----
    // فایل/پوشه/ZIP در workspace موقت کپی و نرمال می‌شوند؛ تطبیق فقط با هویت
    // قسمت/فیلم انجام می‌شود. ابهام = هیچ انتخاب خودکاری، ادامهٔ مسیر عادی.
    let mut _import_set: Option<crate::subtitle_import::ImportedSet> = None;
    if !user_subtitles.is_empty() {
        control.set_message("بررسی فایل‌های زیرنویس انتخاب‌شده…");
        match crate::subtitle_import::collect_sources(&user_subtitles, &cancel) {
            Ok(set) => {
                for warning in &set.warnings {
                    control.push_warning(warning.clone());
                }
                control.set_message("تطبیق زیرنویس‌ها با قسمت‌ها…");
                let mut matched = 0usize;
                for rt in items.iter_mut() {
                    if rt.outcome.is_some() || !rt.sidecar_valid.is_empty() {
                        continue; // زیرنویس موجود کاربر مقدم است
                    }
                    let Some(entry) = crate::commands::media::get_entry(state, &rt.video_path)
                    else {
                        continue;
                    };
                    match crate::subtitle_import::match_subtitle(&entry, &set.items) {
                        crate::subtitle_import::ImportMatch::Matched { path, source_label } => {
                            rt.artifacts.sync_input_path =
                                Some(path.to_string_lossy().into_owned());
                            rt.artifacts.imported_subtitle =
                                Some(crate::pipeline::types::ImportedSubtitleArtifact {
                                    status: crate::pipeline::types::ImportedSubtitleStatus::Matched,
                                    source: source_label,
                                    reason: None,
                                });
                            rt.has_sidecar = true;
                            rt.stage_status = StageStatus::Done;
                            matched += 1;
                        }
                        crate::subtitle_import::ImportMatch::Ambiguous { candidates, reason } => {
                            rt.artifacts.imported_subtitle =
                                Some(crate::pipeline::types::ImportedSubtitleArtifact {
                                    status:
                                        crate::pipeline::types::ImportedSubtitleStatus::Ambiguous,
                                    source: candidates.join("، "),
                                    reason: Some(reason.clone()),
                                });
                            control.push_warning(format!(
                                "زیرنویس واردشده برای {} مبهم است — {}",
                                rt.video_file_name, reason
                            ));
                        }
                        crate::subtitle_import::ImportMatch::NoMatch => {}
                    }
                }
                crate::logging::info(
                    "pipeline",
                    &format!(
                        "زیرنویس‌های واردشده: {} فایل معتبر، {} تطبیق خودکار",
                        set.items.len(),
                        matched
                    ),
                );
                // workspace تا پایان run زنده می‌ماند — ورودی سینک از همین‌جاست.
                _import_set = Some(set);
            }
            Err(err) => {
                if cancel.load(Ordering::SeqCst) {
                    mark_all_cancelled(control);
                    return Err(PipelineError::Cancelled);
                }
                control.push_warning(format!(
                    "افزودن زیرنویس ارائه‌شده توسط کاربر ناموفق بود: {err}"
                ));
            }
        }
        sync_all(control, sink, &items);
        ensure_running()?;
    }

    // ---- S2.6: کشف زیرنویس از ZIPهای محلی پوشهٔ ویدیوها ----
    // پیش از تحلیل/استخراج/OCR/دانلود/جست‌وجوی Provider؛ فقط ZIPهای همان
    // پوشهٔ ویدیو به‌صورت امن بررسی می‌شوند و تطبیق مطمئن فارسی خودکار استفاده
    // می‌شود. اعضای نامرتبط، مبهم یا نامعتبر هرگز استخراج/استفاده نمی‌شوند.
    let mut _local_zip_set: Option<crate::subtitle_import::LocalZipDiscovery> = None;
    let local_zip_entries: Vec<VideoEntry> = items
        .iter()
        .filter(|rt| {
            rt.outcome.is_none()
                && rt.sidecar_valid.is_empty()
                && rt.artifacts.sync_input_path.is_none()
                && rt.artifacts.imported_subtitle.is_none()
                && !rt.inspection_failed
        })
        .filter_map(|rt| crate::commands::media::get_entry(state, &rt.video_path))
        .collect();
    if !local_zip_entries.is_empty() {
        let started_zip = Instant::now();
        control.set_message("بررسی ZIPهای زیرنویس در پوشهٔ ویدیوها…");
        emit_state(control, sink);
        match crate::subtitle_import::discover_local_zip_subtitles(&local_zip_entries, &cancel) {
            Ok(discovery) => {
                for warning in &discovery.warnings {
                    crate::logging::warn("pipeline", &format!("کشف ZIP محلی: {warning}"));
                }
                let mut matched = 0usize;
                for matched_zip in &discovery.matches {
                    let Some(rt) = items
                        .iter_mut()
                        .find(|rt| rt.video_path == matched_zip.video_path)
                    else {
                        continue;
                    };
                    if rt.outcome.is_some()
                        || !rt.sidecar_valid.is_empty()
                        || rt.artifacts.sync_input_path.is_some()
                    {
                        continue;
                    }
                    rt.artifacts.sync_input_path =
                        Some(matched_zip.subtitle.path.to_string_lossy().into_owned());
                    rt.artifacts.imported_subtitle =
                        Some(crate::pipeline::types::ImportedSubtitleArtifact {
                            status: crate::pipeline::types::ImportedSubtitleStatus::Matched,
                            source: matched_zip.subtitle.source_label.clone(),
                            reason: None,
                        });
                    rt.has_sidecar = true;
                    rt.stage_status = StageStatus::Done;
                    matched += 1;
                    crate::logging::info(
                        "pipeline",
                        &format!(
                            "زیرنویس فارسی از ZIP محلی پوشه انتخاب شد — {}: {}",
                            rt.video_file_name, matched_zip.subtitle.source_label
                        ),
                    );
                    emit_item(control, sink, rt);
                }
                for ambiguity in &discovery.ambiguities {
                    let file_name = Path::new(&ambiguity.video_path)
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| ambiguity.video_path.clone());
                    crate::logging::info(
                        "pipeline",
                        &format!(
                            "ZIP محلی برای {} مبهم بود — خودکار استفاده نشد: {}",
                            file_name, ambiguity.reason
                        ),
                    );
                    control.push_warning(format!(
                        "ZIP محلی برای {file_name} مبهم بود — {} (هیچ عضوی خودکار استفاده نشد)",
                        ambiguity.reason
                    ));
                }
                if matched > 0 || !discovery.matches.is_empty() || !discovery.ambiguities.is_empty()
                {
                    control.set_message(format!(
                        "کشف ZIP محلی: {} تطبیق مطمئن، {} مبهم ({:.1} ثانیه)",
                        matched,
                        discovery.ambiguities.len(),
                        started_zip.elapsed().as_secs_f64()
                    ));
                    crate::logging::info(
                        "pipeline",
                        &format!(
                            "کشف ZIP محلی تمام شد: {} تطبیق مطمئن، {} مبهم، {} هشدار ({}ms)",
                            matched,
                            discovery.ambiguities.len(),
                            discovery.warnings.len(),
                            started_zip.elapsed().as_millis()
                        ),
                    );
                    sync_all(control, sink, &items);
                    emit_state(control, sink);
                }
                if !discovery.matches.is_empty() {
                    _local_zip_set = Some(discovery);
                }
            }
            Err(err) => {
                if cancel.load(Ordering::SeqCst) {
                    mark_all_cancelled(control);
                    return Err(PipelineError::Cancelled);
                }
                crate::logging::warn(
                    "pipeline",
                    &format!("کشف ZIP محلی ناموفق بود؛ مسیر عادی ادامه می‌یابد: {err}"),
                );
                control.push_warning(format!(
                    "کشف ZIP محلی ناموفق بود؛ مسیر عادی ادامه یافت: {err}"
                ));
            }
        }
        ensure_running()?;
    }

    // ---- S3: Analyzing ----
    // ارزیابی سری‌سطح: برای سریال‌های چندقسمتی ابتدا یک نمونهٔ کوچک تحلیل و
    // (در صورت نیاز) probe می‌شود. اگر همهٔ نمونه‌ها قطعاً بدون زیرنویس داخلی
    // فارسی باشند، تحلیل بقیهٔ قسمت‌ها رد می‌شود و جست‌وجوی آنلاین ادامه می‌یابد.
    // فیلم‌ها و گروه‌های کوچک همیشه با رفتار قبلی تحلیل می‌شوند.
    control.set_stage(PipelineStage::Analyzing);
    push_state!("تحلیل زیرنویس‌های داخلی…");
    let eligible_idxs: Vec<usize> = items
        .iter()
        .enumerate()
        .filter(|(_, rt)| {
            rt.outcome.is_none()
                && !rt.inspection_failed
                && (softsub_mode || rt.sidecar_valid.is_empty())
                && !has_matched_import(rt)
        })
        .map(|(i, _)| i)
        .collect();
    let analyze_total = eligible_idxs.len() as u32;
    let mut analyze_done = 0u32;
    control.set_stage_progress(0, analyze_total);
    emit_state(control, sink);

    let eligible_entries: Vec<VideoEntry> = eligible_idxs
        .iter()
        .filter_map(|&i| crate::commands::media::get_entry(state, &items[i].video_path))
        .collect();
    let cohort_plans = super::series_assessment::plan_cohorts(&eligible_entries);
    // مسیرهایی که ارزیابی سریال برایشان «بدون زیرنویس داخلی» را قطعی کرد —
    // مرحلهٔ کشف بین‌فایلی هم نباید دوباره آن‌ها را probe کند.
    let mut series_no_embedded: std::collections::HashSet<String> =
        std::collections::HashSet::new();
    let mut handled: std::collections::HashSet<String> = std::collections::HashSet::new();

    for plan in &cohort_plans {
        for sample in &plan.sample {
            if cancel.load(Ordering::SeqCst) {
                mark_all_cancelled(control);
                return Err(PipelineError::Cancelled);
            }
            let Some(idx) = items.iter().position(|rt| rt.video_path == sample.path) else {
                continue;
            };
            if analyze_item(state, control, sink, &mut items[idx], &cancel)? {
                counts.analyzed += 1;
            }
            handled.insert(sample.path.clone());
            analyze_done += 1;
            control.set_stage_progress(analyze_done, analyze_total);
            emit_state(control, sink);
        }

        let mut verdicts = Vec::with_capacity(plan.sample.len());
        for sample in &plan.sample {
            if cancel.load(Ordering::SeqCst) {
                mark_all_cancelled(control);
                return Err(PipelineError::Cancelled);
            }
            let entry = crate::commands::media::get_entry(state, &sample.path)
                .unwrap_or_else(|| sample.clone());
            let mut verdict = super::series_assessment::metadata_verdict(&entry);
            if verdict == super::series_assessment::SampleVerdict::NeedsContentProbe {
                verdict = probe_series_sample(state, &entry, &cancel)?;
            }
            verdicts.push(verdict);
        }

        if let super::series_assessment::SeriesSampleDecision::NoUsableEmbedded { sampled } =
            super::series_assessment::decide(&verdicts)
        {
            crate::logging::info(
                "pipeline",
                &format!(
                    "ارزیابی سریال «{}» فصل {}: هیچ‌یک از {} قسمت نمونه زیرنویس داخلی فارسی قابل‌استفاده نداشت — probe/استخراج محتوایی بقیهٔ قسمت‌ها رد شد",
                    plan.key.show,
                    plan.key.season,
                    sampled
                ),
            );
            control.set_message("نمونهٔ سریال زیرنویس داخلی فارسی نداشت — رفتن به جست‌وجوی آنلاین…");
            // نمونه‌ها هم دوباره probe نمی‌شوند؛ نتیجهٔ probe همین‌جا قطعی شد.
            for sample in &plan.sample {
                series_no_embedded.insert(sample.path.clone());
            }
            let sample_signatures: Vec<Vec<String>> = plan
                .sample
                .iter()
                .map(|sample| {
                    crate::commands::media::get_entry(state, &sample.path)
                        .map(|entry| super::series_assessment::layout_signature(&entry))
                        .unwrap_or_default()
                })
                .collect();
            let mut skipped_rest = 0usize;
            for rest in &plan.rest {
                let Some(idx) = items.iter().position(|rt| rt.video_path == rest.path) else {
                    continue;
                };
                // تحلیل متادیتا (FFprobe) ارزان است و برای اطمینان از نبود
                // Track فارسی در قسمت‌های بعدی انجام می‌شود؛ فقط probe محتوایی
                // و استخراج تکراری رد می‌شود.
                if analyze_item(state, control, sink, &mut items[idx], &cancel)? {
                    counts.analyzed += 1;
                }
                handled.insert(rest.path.clone());
                analyze_done += 1;
                let entry = crate::commands::media::get_entry(state, &rest.path)
                    .unwrap_or_else(|| rest.clone());
                // Track متنی بدون tag فقط وقتی بر اساس نمونه رد می‌شود که
                // چیدمان زیرنویسش با نمونه یکی باشد؛ چیدمان متفاوت = probe
                // محافظه‌کارانه (ممکن است قسمت بعدی Track فارسی داشته باشد).
                let skip_content_probe = match super::series_assessment::metadata_verdict(&entry) {
                    super::series_assessment::SampleVerdict::NoUsable => true,
                    super::series_assessment::SampleVerdict::NeedsContentProbe => sample_signatures
                        .contains(&super::series_assessment::layout_signature(&entry)),
                    _ => false,
                };
                if skip_content_probe {
                    series_no_embedded.insert(rest.path.clone());
                    skipped_rest += 1;
                    let rt = &mut items[idx];
                    rt.stage = PipelineStage::Analyzing;
                    rt.stage_status = StageStatus::Skipped {
                        reason: "نمونهٔ سریال زیرنویس داخلی فارسی نداشت — probe محتوایی/استخراج تکراری رد شد و جست‌وجوی آنلاین ادامه می‌یابد"
                            .into(),
                    };
                    emit_item(control, sink, rt);
                }
                control.set_stage_progress(analyze_done, analyze_total);
                emit_state(control, sink);
            }
            if skipped_rest > 0 {
                control.push_warning(format!(
                    "ارزیابی نمونهٔ سریال «{}» فصل {} هیچ زیرنویس داخلی فارسی قابل‌استفاده‌ای نیافت — probe/استخراج محتوایی تکراری برای {} قسمت باقی‌مانده رد شد و جست‌وجوی آنلاین ادامه یافت.",
                    plan.key.show, plan.key.season, skipped_rest
                ));
            }
            // پیام نهایی این مرحله باید گذار به جست‌وجوی آنلاین را نشان دهد
            // (حلقهٔ تحلیل پیام هر فایل را overwrite کرده است).
            control.set_message("نمونهٔ سریال زیرنویس داخلی فارسی نداشت — جست‌وجوی آنلاین…");
            super::emit_to(
                sink,
                PipelineEvent::State {
                    snapshot: control.snapshot(),
                },
            );
        }
    }

    // بقیهٔ واجدین: فیلم‌ها، گروه‌های کوچک، و قسمت‌هایی که نمونه شواهد کافی
    // برای ردکردن نداشت (محافظه‌کارانه تحلیل می‌شوند).
    for &idx in &eligible_idxs {
        let path = items[idx].video_path.clone();
        if handled.contains(&path) {
            continue;
        }
        if cancel.load(Ordering::SeqCst) {
            mark_all_cancelled(control);
            return Err(PipelineError::Cancelled);
        }
        if analyze_item(state, control, sink, &mut items[idx], &cancel)? {
            counts.analyzed += 1;
        }
        analyze_done += 1;
        control.set_stage_progress(analyze_done, analyze_total);
        emit_state(control, sink);
    }
    set_counts_snapshot(control, &mut counts);
    ensure_running()?;

    // ---- S4: DetectingHardsub (پیش از استخراج/دانلود) ----
    // وجود sidecar، خروجی قبلی یا Track داخلی به‌تنهایی نبود هاردساب را ثابت
    // نمی‌کند؛ همهٔ آیتم‌های آزاد یا AlreadySynced برای تشخیص تصویری بررسی
    // می‌شوند. اگر تصویر تأیید شود، هیچ استخراج/دانلود/سینک/خروجی تازه‌ای
    // ساخته نمی‌شود و همهٔ SRTهای موجود دست‌نخورده می‌مانند. فقط زیرنویس
    // صریحاً واردشده/کشف‌شده از ZIP کاربر (has_sidecar) مقدم می‌ماند.
    let mut needer_idxs: Vec<usize> = items
        .iter()
        .enumerate()
        .filter(|(_, rt)| {
            (rt.outcome.is_none() || matches!(rt.outcome, Some(ItemOutcome::AlreadySynced)))
                && !rt.has_sidecar
                && !rt.inspection_failed
                && !has_matched_import(rt)
        })
        .map(|(i, _)| i)
        .collect();

    let already_synced_idxs: Vec<usize> = items
        .iter()
        .enumerate()
        .filter(|(_, rt)| matches!(rt.outcome, Some(ItemOutcome::AlreadySynced)))
        .map(|(i, _)| i)
        .collect();

    if !needer_idxs.is_empty() || !already_synced_idxs.is_empty() {
        if !needer_idxs.is_empty() {
            control.set_stage(PipelineStage::DetectingHardsub);
            control.set_stage_progress(0, needer_idxs.len() as u32);
            push_state!("بررسی هاردساب فارسی در تصویر…");
        }
        let ffprobe = crate::commands::media::resolve_tool(state, "ffprobe").ok();
        let detector = if needer_idxs.is_empty() {
            None
        } else {
            match (
                crate::commands::media::resolve_tool(state, "ffmpeg"),
                ffprobe.clone(),
                crate::commands::media::resolve_tool(state, "tesseract"),
            ) {
                (Ok(ffmpeg), Some(ffprobe), Ok(tesseract)) => {
                    crate::hardsub::detect::Detector::new(ffmpeg, ffprobe, tesseract).ok()
                }
                _ => None,
            }
        };
        if !needer_idxs.is_empty() && detector.is_none() {
            crate::logging::warn(
                "pipeline",
                "تشخیص خودکار HardSub در دسترس نیست؛ مسیر عادی ادامه می‌یابد",
            );
            warnings.push("تشخیص خودکار هاردساب در دسترس نیست؛ پردازش عادی ادامه یافت.".into());
        }

        // هویت گروه فقط با شواهد چندگانه: نام سریال/فصل + امضای فنی نام فایل
        // (حداقل سه دسته و برچسب گروه) + اثر انگشت واقعی FFprobe. اگر هر بخش
        // مبهم باشد، آیتم به‌صورت مستقل OCR می‌شود.
        let mut group_keys: HashMap<usize, Option<crate::hardsub::grouping::GroupKey>> =
            HashMap::new();
        let mut hardsub_probes: HashMap<usize, (f64, Instant)> = HashMap::new();
        let mut probe_idxs = if detector.is_some() {
            needer_idxs.clone()
        } else {
            Vec::new()
        };
        for &i in &already_synced_idxs {
            if !probe_idxs.contains(&i) {
                probe_idxs.push(i);
            }
        }
        for &i in &probe_idxs {
            if let Some(ffprobe) = ffprobe.as_ref() {
                let video = PathBuf::from(&items[i].video_path);
                let probe_started = Instant::now();
                match crate::media::ffprobe::probe_video_hardsub_metadata(ffprobe, &video, &cancel)
                {
                    Ok(metadata) => {
                        let duration = metadata.duration_seconds;
                        if needer_idxs.contains(&i) {
                            let key = metadata.fingerprint.and_then(|fingerprint| {
                                crate::hardsub::grouping::group_key(
                                    items[i].show_name.as_deref(),
                                    items[i].season,
                                    &items[i].video_file_name,
                                    &fingerprint,
                                )
                            });
                            group_keys.insert(i, key);
                        }
                        if let Some(duration) = duration {
                            hardsub_probes.insert(i, (duration, probe_started));
                        }
                    }
                    Err(crate::media::ffprobe::ProbeError::Cancelled) => {
                        mark_all_cancelled(control);
                        return Err(PipelineError::Cancelled);
                    }
                    Err(_) => {
                        if needer_idxs.contains(&i) {
                            group_keys.insert(i, None);
                        }
                    }
                }
            } else if needer_idxs.contains(&i) {
                group_keys.insert(i, None);
            }
        }
        // ترتیب نمونه‌گیری: اعضای هر گروه به‌ترتیب شمارهٔ قسمت پردازش می‌شوند
        // تا «سه نمونهٔ اول» معرف اولین قسمت‌های همان گروه باشند، حتی اگر
        // ورودی‌ها نامرتب باشند. ترتیب خود گروه‌ها بر اساس اولین ظهور حفظ می‌شود.
        let ordered_needer_idxs: Vec<usize> = {
            let mut order = Vec::with_capacity(needer_idxs.len());
            let mut added: std::collections::HashSet<usize> = std::collections::HashSet::new();
            for &i in &needer_idxs {
                if added.contains(&i) {
                    continue;
                }
                if let Some(Some(key)) = group_keys.get(&i) {
                    let mut members: Vec<usize> = needer_idxs
                        .iter()
                        .copied()
                        .filter(
                            |&j| matches!(group_keys.get(&j), Some(Some(other)) if other == key),
                        )
                        .collect();
                    members.sort_by(|&a, &b| {
                        episode_order_key(&items[a])
                            .cmp(&episode_order_key(&items[b]))
                            .then_with(|| {
                                items[a]
                                    .video_file_name
                                    .to_lowercase()
                                    .cmp(&items[b].video_file_name.to_lowercase())
                            })
                            .then_with(|| items[a].video_path.cmp(&items[b].video_path))
                    });
                    for member in members {
                        if added.insert(member) {
                            order.push(member);
                        }
                    }
                } else {
                    added.insert(i);
                    order.push(i);
                }
            }
            order
        };
        let mut group_tracker = crate::hardsub::grouping::GroupDecisionTracker::new();
        let total = needer_idxs.len() as u32;
        let mut done = 0u32;
        for &i in &ordered_needer_idxs {
            ensure_running()?;
            if !matches!(items[i].outcome, None | Some(ItemOutcome::AlreadySynced)) {
                continue;
            }
            items[i].stage = PipelineStage::DetectingHardsub;
            items[i].stage_status = StageStatus::InProgress;
            let stage_started = std::time::Instant::now();
            control.set_current_file(Some(items[i].video_file_name.clone()));
            control.set_message(format!("تشخیص هاردساب: {}", items[i].video_file_name));
            emit_state(control, sink);
            emit_item(control, sink, &items[i]);
            let group_key = group_keys.get(&i).and_then(|key| key.clone());
            let video = PathBuf::from(&items[i].video_path);
            // نام فایل‌های قابل‌اعتماد مانند HardSub/Hardsubbed می‌توانند
            // بدون OCR هاردساب را تشخیص دهند؛ مگر کاربر Force Hardsub را
            // روشن کرده باشد که در آن صورت مسیر عادی تشخیص اجرا می‌شود.
            if !force_hardsub
                && crate::hardsub::detect::filename_indicates_hardsub(&items[i].video_file_name)
            {
                crate::logging::info(
                    "pipeline",
                    &format!(
                        "هاردساب از روی نام فایل تأیید شد ({}ms، 0 فراخوانی OCR) و OCR رد شد — {}",
                        stage_started.elapsed().as_millis(),
                        items[i].video_file_name
                    ),
                );
                mark_hardsub_outcome(&mut items[i], "filename", &mut counts);
                emit_item(control, sink, &items[i]);
                done += 1;
                control.set_stage_progress(done, total);
                emit_state(control, sink);
                continue;
            }
            let Some(detector) = detector.as_ref() else {
                items[i].stage_status = StageStatus::Done;
                emit_item(control, sink, &items[i]);
                done += 1;
                control.set_stage_progress(done, total);
                emit_state(control, sink);
                continue;
            };

            // سیاست گروهی مثبت: فقط پس از سه تشخیص مستقلِ تأییدشده در همین
            // گروه (بدون هیچ شاهد غیرمثبت/نامطمئن/خطا)، قسمت‌های بعدی همان
            // گروه بدون OCR مجدد با provenance گروهی هاردساب می‌شوند. اگر سه
            // نمونهٔ مثبت به دست نیاید، بقیهٔ قسمت‌ها مسیر عادی تشخیص را طی
            // می‌کنند (هیچ میان‌بر منفی/مثبت زودهنگامی وجود ندارد).
            if !force_hardsub {
                if let Some(key) = group_key.as_ref() {
                    if group_tracker.can_use_group(key) {
                        crate::logging::info(
                            "pipeline",
                            &format!(
                                "هاردساب از تصمیم گروهیِ سه‌نمونه‌ای تأییدشده استفاده کرد ({}ms، 0 فراخوانی OCR) — {}: {}",
                                stage_started.elapsed().as_millis(),
                                items[i].video_file_name,
                                key.as_str()
                            ),
                        );
                        mark_hardsub_outcome(&mut items[i], "group", &mut counts);
                        emit_item(control, sink, &items[i]);
                        done += 1;
                        control.set_stage_progress(done, total);
                        emit_state(control, sink);
                        continue;
                    }
                }
            }

            let detection = match hardsub_probes.get(&i) {
                Some((duration, probe_started)) => detector.detect_with_preprobed_duration(
                    &video,
                    *duration,
                    &cancel,
                    *probe_started,
                ),
                None => detector.detect(&video, &cancel),
            };
            match detection {
                Ok(evidence) if evidence.confirmed => {
                    crate::logging::info(
                        "pipeline",
                        &format!(
                            "هاردساب فارسی تأیید شد — {}: {} ({}ms، {} فراخوانی OCR، {} خوشه، {} فریم)",
                            items[i].video_file_name,
                            evidence.reason,
                            evidence.duration_ms,
                            evidence.ocr_invocations,
                            evidence.clusters_sampled,
                            evidence.frames_sampled
                        ),
                    );
                    mark_hardsub_outcome(&mut items[i], "ocr", &mut counts);
                    if let Some(key) = group_key.as_ref() {
                        group_tracker.record_confirmed(key);
                    }
                }
                Ok(evidence) => {
                    let confident_negative = evidence.is_confident_negative();
                    if evidence.frames_with_persian == 0
                        && evidence.samples.iter().any(|sample| sample.error.is_some())
                    {
                        crate::logging::warn(
                            "pipeline",
                            &format!(
                                "تشخیص HardSub برای {} ناتمام ماند؛ ادامهٔ مسیر عادی: {} ({}ms، {} فراخوانی OCR)",
                                items[i].video_file_name,
                                evidence.reason,
                                evidence.duration_ms,
                                evidence.ocr_invocations
                            ),
                        );
                    } else {
                        crate::logging::info(
                            "pipeline",
                            &format!(
                                "HardSub تأیید نشد — {}: {} ({}ms، {} فراخوانی OCR، {} خوشه)",
                                items[i].video_file_name,
                                evidence.reason,
                                evidence.duration_ms,
                                evidence.ocr_invocations,
                                evidence.clusters_sampled
                            ),
                        );
                    }
                    if let Some(key) = group_key.as_ref() {
                        if confident_negative {
                            group_tracker.record_non_confirmed(key);
                        } else {
                            group_tracker.record_uncertain(key);
                        }
                    }
                    items[i].stage_status = StageStatus::Done;
                }
                Err(crate::hardsub::detect::DetectError::Cancelled) => {
                    mark_all_cancelled(control);
                    return Err(PipelineError::Cancelled);
                }
                Err(err) => {
                    crate::logging::warn(
                        "pipeline",
                        &format!(
                            "تشخیص HardSub برای {} ناموفق بود؛ ادامهٔ مسیر عادی: {err:?}",
                            items[i].video_file_name
                        ),
                    );
                    if let Some(key) = group_key.as_ref() {
                        group_tracker.record_uncertain(key);
                    }
                    items[i].stage_status = StageStatus::Done;
                }
            }
            emit_item(control, sink, &items[i]);
            done += 1;
            control.set_stage_progress(done, total);
            emit_state(control, sink);
        }
        for &i in &already_synced_idxs {
            let duration = hardsub_probes.get(&i).map(|(duration, _)| *duration);
            if mark_suspicious_existing_sidecar_for_review(&mut items[i], duration, &mut counts) {
                emit_item(control, sink, &items[i]);
            }
        }
        if !needer_idxs.is_empty() {
            control.clear_stage_progress();
        }
        needer_idxs.retain(|&i| items[i].outcome.is_none());
        set_counts_snapshot(control, &mut counts);
        sync_all(control, sink, &items);
        ensure_running()?;
    }

    // ---- S5: Extracting ----
    control.set_stage(PipelineStage::Extracting);
    push_state!("استخراج زیرنویس‌های داخلی…");
    let library: Vec<VideoEntry> = state.library.lock().unwrap().clone();
    let extraction_library: Vec<VideoEntry> = library
        .iter()
        .filter(|entry| {
            let runtime = items.iter().find(|rt| rt.video_path == entry.path);
            // آیتمی که نتیجهٔ نهایی‌اش (مثلاً Hardsubbed یا AlreadySynced) ثبت
            // شده هرگز نباید وارد استخراج شوند.
            if runtime.map(|rt| rt.outcome.is_some()).unwrap_or(false) {
                return false;
            }
            // زیرنویس ارائه‌شده توسط کاربر مقدم است — استخراج داخلی آن را
            // بازنویسی نمی‌کند.
            if runtime
                .map(|rt| rt.artifacts.imported_subtitle.is_some())
                .unwrap_or(false)
            {
                return false;
            }
            !softsub_mode
                || runtime
                    .map(|rt| rt.sidecar_valid.is_empty())
                    .unwrap_or(true)
        })
        .cloned()
        .collect();
    let extraction_plan =
        crate::commands::subtitle::plan_extraction_from_library(&extraction_library);
    // آماده‌ها (دقیقاً یک Track فارسی) — هستهٔ موجود execute_plan_items
    if !extraction_plan.items.is_empty() {
        let total = extraction_plan.items.len() as u64;
        control.set_stage_progress(0, total as u32);
        emit_state(control, sink);
        // snapshot پایه هر آیتم از قبل گرفته می‌شود تا closure «شروع» به items
        // دسترسی نداشته باشد و closure «پایان» بتواند items را mut کند —
        // دو closure هم‌زمان نمی‌توانند items را هم read و هم mut بگیرند.
        let base_snapshots: std::collections::HashMap<String, PipelineItemSnapshot> = items
            .iter()
            .map(|rt| (rt.video_path.clone(), rt.snapshot()))
            .collect();
        let (success, _failed) = crate::commands::subtitle::execute_plan_items(
            state,
            total,
            &extraction_plan.items,
            &cancel,
            |p| {
                // بازخورد آیتم‌محور: ردیف همان فایل «در حال پردازش» می‌شود
                if let Some(mut snap) = base_snapshots.get(&p.video_path).cloned() {
                    snap.stage = PipelineStage::Extracting;
                    snap.stage_status = StageStatus::InProgress;
                    control.put_item_snapshot(snap.clone());
                    super::emit_to(sink, PipelineEvent::Item { item: snap });
                }
                control.set_current_file(Some(p.video_path.clone()));
                // ارقام فارسی + جداکنندهٔ صریح — ترکیب ارقام لاتین با مسیر،
                // متن را در RTL به‌هم می‌ریزد
                control.set_message(format!(
                    "استخراج فایل {} از {} — {}",
                    display_num(p.current),
                    display_num(p.total),
                    p.video_path
                ));
                // callback در شروع مورد n-اُم می‌آید؛ n-1 مورد تمام شده است
                control.set_stage_progress(p.current.saturating_sub(1) as u32, p.total as u32);
                super::emit_to(
                    sink,
                    PipelineEvent::State {
                        snapshot: control.snapshot(),
                    },
                );
            },
            |updated| {
                // پایان استخراج همان فایل — نتیجهٔ واقعی روی ردیف می‌نشیند
                if let Some(rt) = items.iter_mut().find(|rt| rt.video_path == updated.path) {
                    if let Some(extraction) = updated
                        .analysis
                        .as_ref()
                        .and_then(|analysis| analysis.last_extraction.as_ref())
                    {
                        rt.has_sidecar = true;
                        rt.generated_sync_input = true;
                        rt.embedded_stream_index = Some(extraction.stream_index);
                        rt.artifacts.sync_input_path = Some(extraction.target_path.clone());
                    }
                    let mut snap = rt.snapshot();
                    snap.stage = PipelineStage::Extracting;
                    snap.stage_status = if updated
                        .analysis
                        .as_ref()
                        .and_then(|a| a.last_extraction.as_ref())
                        .is_some()
                    {
                        StageStatus::Done
                    } else {
                        StageStatus::Failed {
                            reason: "استخراج موفق نشد — جزئیات در پیام مرحله".into(),
                        }
                    };
                    control.put_item_snapshot(snap.clone());
                    super::emit_to(sink, PipelineEvent::Item { item: snap });
                }
                super::emit_to(sink, PipelineEvent::LibraryEntry { entry: updated });
            },
        );
        counts.extracted += success;
        control.set_stage_progress(total as u32, total as u32);
        emit_state(control, sink);
        if cancel.load(Ordering::SeqCst) {
            mark_all_cancelled(control);
            return Err(PipelineError::Cancelled);
        }
    }
    // وضعیت‌های باقی بر اساس AnalysisStatus تایپ‌شده — تصمیم‌های صریح کاربر
    // (شمارندهٔ خطی دستهٔ پلن اینجا معنا ندارد — پاک می‌شود)
    control.clear_stage_progress();
    for rt in items.iter_mut() {
        if rt.outcome.is_some() || rt.has_sidecar {
            continue;
        }
        if cancel.load(Ordering::SeqCst) {
            mark_all_cancelled(control);
            return Err(PipelineError::Cancelled);
        }
        rt.stage = PipelineStage::Extracting;
        // ارزیابی سریال این قسمت را قطعاً «بدون زیرنویس داخلی» دانسته —
        // هیچ probe/استخراج تکراری‌ای انجام نمی‌شود.
        if series_no_embedded.contains(&rt.video_path) {
            rt.stage_status = StageStatus::Skipped {
                reason: "نمونهٔ سریال زیرنویس داخلی فارسی نداشت — جست‌وجوی آنلاین ادامه می‌یابد".into(),
            };
            emit_item(control, sink, rt);
            continue;
        }
        let Some(entry) = crate::commands::media::get_entry(state, &rt.video_path) else {
            continue;
        };
        let Some(analysis) = entry.analysis.as_ref() else {
            rt.stage_status = StageStatus::Skipped {
                reason: "تحلیل در دسترس نیست".into(),
            };
            emit_item(control, sink, rt);
            continue;
        };
        // در SoftSub، اگر sidecar معتبر از قبل موجود باشد، آن را مبنای سینک نگه می‌داریم
        // اما برای جلوگیری از دو Track فارسی، Track داخلیِ یکتای فارسی را هم شناسایی می‌کنیم.
        if softsub_mode && !rt.sidecar_valid.is_empty() {
            match analysis.status {
                AnalysisStatus::PersianTextTrackFound => {
                    let candidates: Vec<u32> = analysis
                        .streams
                        .iter()
                        .filter(|stream| {
                            stream.kind == SubtitleKind::Text
                                && (stream.persian_candidate || stream.persian_confirmed)
                        })
                        .map(|stream| stream.stream_index)
                        .collect();
                    if candidates.len() == 1 {
                        rt.embedded_stream_index = candidates.first().copied();
                        rt.stage_status = StageStatus::Done;
                    } else {
                        rt.stage_status = StageStatus::Skipped {
                            reason: "Track داخلی فارسی یکتا برای جایگزینی پیدا نشد؛ Trackهای موجود حفظ می‌شوند".into(),
                        };
                    }
                    emit_item(control, sink, rt);
                    continue;
                }
                AnalysisStatus::Extracted => {
                    rt.embedded_stream_index = analysis
                        .last_extraction
                        .as_ref()
                        .map(|extraction| extraction.stream_index);
                    rt.stage_status = StageStatus::Done;
                    emit_item(control, sink, rt);
                    continue;
                }
                _ => {}
            }
        }

        match analysis.status {
            AnalysisStatus::NeedsTrackSelection => {
                // D1: چند Track متنی فارسی — حالت خودکار: امتیازدهی محتوا با
                // workspace موقت؛ حالت تعاملی: انتخاب صریح کاربر (رفتار فعلی)
                if text_track_options(&entry, true).is_empty() {
                    rt.stage_status = StageStatus::Skipped {
                        reason: "Track متنی کاندیدا یافت نشد".into(),
                    };
                    emit_item(control, sink, rt);
                    continue;
                }
                let mut auto_record: Option<AutoDecisionRecord> = None;
                let mut auto_stream: Option<u32> = None;
                if auto_mode {
                    rt.stage_status = StageStatus::InProgress;
                    emit_item(control, sink, rt);
                    let fa_indexes = fa_text_stream_indexes(&entry, true);
                    match super::policy::probe_and_score_tracks(
                        state,
                        Path::new(&rt.video_path),
                        &fa_indexes,
                        &cancel,
                    ) {
                        Ok(scores) => {
                            match super::policy::decide_track(true, &scores, false) {
                                super::policy::TrackDecision::Auto(pick) => {
                                    auto_record = Some(AutoDecisionRecord {
                                        kind: DecisionKind::EmbeddedTrack,
                                        chosen: track_label(&entry, pick.stream_index),
                                        reasons: pick.reasons,
                                    });
                                    auto_stream = Some(pick.stream_index);
                                }
                                super::policy::TrackDecision::NeedsReview { reason } => {
                                    rt.outcome = Some(ItemOutcome::NeedsReview { reason });
                                    counts.needs_review += 1;
                                    rt.stage_status = StageStatus::Done;
                                    emit_item(control, sink, rt);
                                    continue;
                                }
                                // D1 با no_persian_is_skip=false هرگز این‌جا نمی‌رسد
                                super::policy::TrackDecision::NoPersianEvidence { .. }
                                | super::policy::TrackDecision::Ask => {}
                            }
                        }
                        Err(super::policy::ProbeError::Cancelled) => {
                            mark_all_cancelled(control);
                            return Err(PipelineError::Cancelled);
                        }
                        Err(super::policy::ProbeError::Failed(err)) => {
                            // fail-closed: امتیازدهی ناموفق = شکست صادقانه، نه حدس
                            rt.stage_status = StageStatus::Failed {
                                reason: format!("امتیازدهی Trackهای کاندیدا ناموفق بود: {err}"),
                            };
                            emit_item(control, sink, rt);
                            continue;
                        }
                    }
                }
                let stream_index = match auto_stream {
                    Some(index) => index,
                    None => {
                        let payloads = text_track_options(&entry, true);
                        let (vpath, vname) = (rt.video_path.clone(), rt.video_file_name.clone());
                        let payload = register_and_wait(
                            control,
                            sink,
                            rt,
                            DecisionKind::EmbeddedTrack,
                            &vpath,
                            &vname,
                            payloads,
                        )?;
                        match &payload {
                            DecisionOptionPayload::EmbeddedTrack { stream_index, .. } => {
                                *stream_index
                            }
                            _ => unreachable!("نوع تصمیم ثابت است"),
                        }
                    }
                };
                rt.artifacts.auto_decision = auto_record;
                // revalidation تازه — انتخاب فقط اگر Track هنوز معتبر و فارسی‌مانند است
                let stream_ok = crate::commands::media::get_entry(state, &rt.video_path)
                    .and_then(|e| e.analysis)
                    .map(|a| {
                        a.streams.iter().any(|s| {
                            s.stream_index == stream_index
                                && s.kind == SubtitleKind::Text
                                && (s.persian_candidate || s.persian_confirmed)
                        })
                    })
                    .unwrap_or(false);
                if !stream_ok {
                    rt.stage_status = StageStatus::Failed {
                        reason: "Track انتخاب‌شده دیگر معتبر نیست".into(),
                    };
                    emit_item(control, sink, rt);
                    continue;
                }
                if softsub_mode && !rt.sidecar_valid.is_empty() {
                    rt.embedded_stream_index = Some(stream_index);
                    rt.stage_status = StageStatus::Done;
                    emit_item(control, sink, rt);
                    continue;
                }
                match crate::commands::subtitle::run_extract_blocking(
                    state,
                    &rt.video_path,
                    stream_index,
                    &cancel,
                ) {
                    Ok(extracted) => {
                        rt.has_sidecar = true;
                        rt.generated_sync_input = true;
                        rt.embedded_stream_index = Some(stream_index);
                        rt.artifacts.sync_input_path = Some(extracted.target_path.clone());
                        rt.stage_status = StageStatus::Done;
                        counts.extracted += 1;
                    }
                    Err(err) => {
                        rt.stage_status = StageStatus::Failed {
                            reason: err.clone(),
                        };
                    }
                }
                emit_item(control, sink, rt);
            }
            AnalysisStatus::NoPersianTrack => {
                // مسیر review — حالت خودکار: امتیازدهی همهٔ Trackهای متنی و
                // ارتقای بهترین؛ حالت تعاملی: انتخاب کاربر (رفتار فعلی)
                if text_track_options(&entry, false).is_empty() {
                    rt.stage_status = StageStatus::Skipped {
                        reason: "Track متنی برای بررسی نیست".into(),
                    };
                    emit_item(control, sink, rt);
                    continue;
                }
                let mut auto_record: Option<AutoDecisionRecord> = None;
                let mut auto_stream: Option<u32> = None;
                if auto_mode {
                    rt.stage_status = StageStatus::InProgress;
                    emit_item(control, sink, rt);
                    let text_indexes = fa_text_stream_indexes(&entry, false);
                    match super::policy::probe_and_score_tracks(
                        state,
                        Path::new(&rt.video_path),
                        &text_indexes,
                        &cancel,
                    ) {
                        Ok(scores) => {
                            match super::policy::decide_track(true, &scores, true) {
                                super::policy::TrackDecision::Auto(pick) => {
                                    auto_record = Some(AutoDecisionRecord {
                                        kind: DecisionKind::ReviewTrack,
                                        chosen: track_label(&entry, pick.stream_index),
                                        reasons: pick.reasons,
                                    });
                                    auto_stream = Some(pick.stream_index);
                                }
                                super::policy::TrackDecision::NeedsReview { reason } => {
                                    rt.outcome = Some(ItemOutcome::NeedsReview { reason });
                                    counts.needs_review += 1;
                                    rt.stage_status = StageStatus::Done;
                                    emit_item(control, sink, rt);
                                    continue;
                                }
                                super::policy::TrackDecision::NoPersianEvidence { reason } => {
                                    // معادل صادقانهٔ «بررسی محتوا فارسی تأیید نکرد»
                                    rt.stage_status = StageStatus::Skipped {
                                        reason: format!("بررسی خودکار محتوا: {reason}"),
                                    };
                                    emit_item(control, sink, rt);
                                    continue;
                                }
                                super::policy::TrackDecision::Ask => {}
                            }
                        }
                        Err(super::policy::ProbeError::Cancelled) => {
                            mark_all_cancelled(control);
                            return Err(PipelineError::Cancelled);
                        }
                        Err(super::policy::ProbeError::Failed(err)) => {
                            rt.stage_status = StageStatus::Failed {
                                reason: format!("امتیازدهی Trackهای کاندیدا ناموفق بود: {err}"),
                            };
                            emit_item(control, sink, rt);
                            continue;
                        }
                    }
                }
                let stream_index = match auto_stream {
                    Some(index) => index,
                    None => {
                        let payloads = text_track_options(&entry, false);
                        let (vpath, vname) = (rt.video_path.clone(), rt.video_file_name.clone());
                        let payload = register_and_wait(
                            control,
                            sink,
                            rt,
                            DecisionKind::ReviewTrack,
                            &vpath,
                            &vname,
                            payloads,
                        )?;
                        match &payload {
                            DecisionOptionPayload::ReviewTrack { stream_index, .. } => {
                                *stream_index
                            }
                            _ => unreachable!("نوع تصمیم ثابت است"),
                        }
                    }
                };
                match crate::commands::subtitle::run_review_blocking(
                    state,
                    &rt.video_path,
                    stream_index,
                    &cancel,
                ) {
                    Ok(review) if review.persian_confirmed => {
                        // انتخاب خودکار فقط وقتی واقعاً فارسی تأیید شد ثبت می‌ماند
                        rt.artifacts.auto_decision = auto_record;
                        if softsub_mode && !rt.sidecar_valid.is_empty() {
                            // زیرنویس کناری مبنای sync است؛ Review فقط Track داخلیِ
                            // قابل‌جایگزینی را تأیید می‌کند و sidecar جدید نمی‌سازد.
                            rt.embedded_stream_index = Some(stream_index);
                            rt.stage_status = StageStatus::Done;
                        } else {
                            match crate::commands::subtitle::promote_review_core(
                                state,
                                &rt.video_path,
                                stream_index,
                            ) {
                                Ok(updated) => {
                                    rt.has_sidecar = true;
                                    rt.generated_sync_input = true;
                                    rt.embedded_stream_index = updated
                                        .analysis
                                        .as_ref()
                                        .and_then(|a| a.last_extraction.as_ref())
                                        .map(|e| e.stream_index);
                                    rt.artifacts.sync_input_path = updated
                                        .analysis
                                        .as_ref()
                                        .and_then(|a| a.last_extraction.as_ref())
                                        .map(|e| e.target_path.clone());
                                    rt.stage_status = StageStatus::Done;
                                    counts.extracted += 1;
                                    super::emit_to(
                                        sink,
                                        PipelineEvent::LibraryEntry { entry: updated },
                                    );
                                }
                                Err(err) => {
                                    rt.stage_status = StageStatus::Failed {
                                        reason: err.clone(),
                                    };
                                }
                            }
                        }
                    }
                    Ok(_review) => {
                        rt.stage_status = StageStatus::Skipped {
                            reason: "بررسی محتوا فارسی تأیید نکرد".into(),
                        };
                    }
                    Err(err) => {
                        rt.stage_status = StageStatus::Failed {
                            reason: err.clone(),
                        };
                    }
                }
                emit_item(control, sink, rt);
            }
            AnalysisStatus::ImageSubtitleFound => {
                rt.stage_status = StageStatus::Skipped {
                    reason: "زیرنویس تصویری — OCR پشتیبانی نمی‌شود".into(),
                };
                emit_item(control, sink, rt);
            }
            AnalysisStatus::NoEmbeddedSubtitle => {
                rt.stage_status = StageStatus::Skipped {
                    reason: "زیرنویس داخلی ندارد".into(),
                };
                emit_item(control, sink, rt);
            }
            AnalysisStatus::Extracted => {
                rt.has_sidecar = true;
                // ورودی سینک از استخراج قبلی؛ فقط اگر همین اجرا آن را نساخته
                // باشد، پس از SoftSub هم به‌عنوان فایل کاربر حفظ می‌شود.
                if let Some(extraction) = entry
                    .analysis
                    .as_ref()
                    .and_then(|a| a.last_extraction.as_ref())
                {
                    rt.embedded_stream_index = Some(extraction.stream_index);
                    rt.artifacts.sync_input_path = Some(extraction.target_path.clone());
                }
                rt.stage_status = StageStatus::Done;
                emit_item(control, sink, rt);
            }
            _ => {}
        }
        ensure_running()?;
    }
    refresh_sidecar_flags(state, &mut items, control, sink);

    // ---- S4.5: کشف بین‌فایلی — زیرنویس داخلیِ کپی هم‌محتوا (داخل همین مرحله) ----
    // ویدیوهایی که از فایل خودشان زیرنویس فارسی قابل‌استفاده نگرفتند؛ هر ویدیو
    // فقط طبق استراتژی خودش (سریال: سقف‌دار و نزدیک‌ترین قسمت اول / فیلم:
    // جامعِ هم‌عنوان) بررسی می‌شود. بدون نتیجه = وضعیت اطلاعاتی؛ ادامهٔ کار
    // با دانلود/منابع آنلاین دست‌نخورده می‌ماند.
    let discovery_targets: Vec<String> = items
        .iter()
        .filter(|rt| discovery_eligible(rt) && !series_no_embedded.contains(&rt.video_path))
        .map(|rt| rt.video_path.clone())
        .collect();
    if !discovery_targets.is_empty() {
        control.set_message("بررسی زیرنویس‌های داخلی…");
        control.set_stage_progress(0, discovery_targets.len() as u32);
        emit_state(control, sink);
        let library = state
            .library
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let mut on_discovery_progress = |done: usize, total: usize, current_file: &str| {
            control.set_current_file(Some(current_file.to_string()));
            control.set_message(format!("بررسی زیرنویس داخلی: {current_file}"));
            control.set_stage_progress(done as u32, total as u32);
            emit_state(control, sink);
        };
        match super::discovery::discover_references(
            state,
            &library,
            &discovery_targets,
            &cancel,
            &mut on_discovery_progress,
        ) {
            Ok(references) => {
                // هدف‌هایی که برایشان مرجع پیدا شد (حتی با جانمایی ناموفق) — پیام
                // «پیدا نشد» هرگز نباید روی آن‌ها بنشیند.
                let mut discovered_targets: Vec<&str> = Vec::new();
                for reference in &references {
                    discovered_targets.push(reference.target_path.as_str());
                    let Some(rt) = items
                        .iter_mut()
                        .find(|rt| rt.video_path == reference.target_path)
                    else {
                        continue;
                    };
                    let Some(placed) = &reference.placed_path else {
                        // جانمایی ناموفق = هشدار صادقانه؛ مسیر دانلود/منابع آنلاین باز است
                        if let Some(err) = &reference.placement_error {
                            control.push_warning(err.clone());
                        }
                        continue;
                    };
                    crate::logging::info(
                        "pipeline",
                        &format!(
                            "زیرنویس داخلی ویدیوی هم‌محتوا به‌عنوان مرجع سینک انتخاب شد: {} (Track #{}) از {} → {}",
                            reference.source_video_name,
                            reference.stream_index,
                            reference.source_video_path,
                            placed.display()
                        ),
                    );
                    rt.has_sidecar = true;
                    rt.generated_sync_input = true;
                    rt.artifacts.sync_input_path = Some(placed.to_string_lossy().into_owned());
                    let mut reasons = reference.match_reasons.clone();
                    reasons.extend(reference.score_reasons.iter().cloned());
                    reasons.push(format!("امتیاز محتوا {:.2}", reference.score));
                    rt.artifacts.auto_decision = Some(AutoDecisionRecord {
                        kind: DecisionKind::EmbeddedTrack,
                        chosen: format!("{} — از {}", reference.label, reference.source_video_name),
                        reasons,
                    });
                    rt.stage_status = StageStatus::Done;
                    counts.extracted += 1;
                    emit_item(control, sink, rt);
                    refresh_entry_siblings(state, &rt.video_path, sink);
                }
                // بدون نتیجه — صادقانه اطلاعاتی؛ نه شکست و نه نتیجهٔ نهایی
                for target in &discovery_targets {
                    if discovered_targets.iter().any(|t| t == target) {
                        continue;
                    }
                    let Some(rt) = items.iter_mut().find(|rt| &rt.video_path == target) else {
                        continue;
                    };
                    if rt.has_sidecar
                        || rt.outcome.is_some()
                        || rt.artifacts.sync_input_path.is_some()
                    {
                        continue;
                    }
                    rt.stage_status = StageStatus::Skipped {
                        reason: "زیرنویس داخلی مناسبی پیدا نشد".into(),
                    };
                    emit_item(control, sink, rt);
                }
            }
            Err(super::discovery::DiscoveryError::Cancelled) => {
                mark_all_cancelled(control);
                return Err(PipelineError::Cancelled);
            }
            Err(super::discovery::DiscoveryError::Failed(err)) => {
                // شکست pass کشف هرگز نتیجهٔ آیتم‌ها را خراب نمی‌کند — مسیر
                // دانلود/منابع آنلاین مثل قبل ادامه می‌یابد
                crate::logging::warn(
                    "pipeline",
                    &format!("کشف بین‌فایلی زیرنویس ادامه نیافت: {err}"),
                );
                control.push_warning(format!(
                    "بررسی زیرنویس‌های داخلی ویدیوهای هم‌پوشه ادامه نیافت: {err}"
                ));
            }
        }
    }

    set_counts_snapshot(control, &mut counts);
    ensure_running()?;

    // فهرست دانلود پس از استخراج/کشف دوباره محاسبه می‌شود: آیتم‌هایی که در
    // همین اجرا Track داخلی یا مرجع بین‌فایلی گرفتند یا از ابتدا sidecar
    // معتبر داشتند نباید وارد دانلود شوند (حتی اگر در مرحلهٔ تشخیص بررسی شدند).
    needer_idxs = items
        .iter()
        .enumerate()
        .filter(|(_, rt)| {
            rt.outcome.is_none()
                && !rt.has_sidecar
                && rt.sidecar_valid.is_empty()
                && !rt.inspection_failed
        })
        .map(|(i, _)| i)
        .collect();

    // ---- S5: Downloading ----
    control.set_stage(PipelineStage::Downloading);
    if preset.allows_online_sources() {
        push_state!("بررسی زیرنویس‌های جاافتاده…");
    } else {
        push_state!("بررسی زیرنویس‌های محلی…");
    }
    if !preset.allows_online_sources() {
        for &i in &needer_idxs {
            let rt = &mut items[i];
            rt.stage = PipelineStage::Downloading;
            rt.outcome = Some(ItemOutcome::Skipped {
                reason: "زیرنویس محلی پیدا نشد؛ جست‌وجوی آنلاین در این شیوه خاموش است.".into(),
            });
            rt.stage_status = StageStatus::Done;
            counts.skipped += 1;
            emit_item(control, sink, rt);
        }
    } else if !needer_idxs.is_empty() {
        match (io.key_provider)() {
            Err(err) => {
                // خطای مخزن کلید ≠ «کلید تنظیم نشده» — جدا و صادقانه گزارش می‌شود
                control.set_key_store_error(Some(err.clone()));
                for &i in &needer_idxs {
                    items[i].stage = PipelineStage::Downloading;
                    items[i].outcome = Some(ItemOutcome::KeyStoreUnavailable {
                        reason: err.clone(),
                    });
                    items[i].stage_status = StageStatus::Done;
                    counts.key_store_unavailable += 1;
                }
            }
            // کلید اختیاری است: None/خالی = دانلود ناشناس با sub-rs
            Ok(key) => {
                let key = key.unwrap_or_default();
                if key.trim().is_empty() {
                    crate::logging::info(
                        "pipeline",
                        "کلید API تنظیم نشده — دانلود ناشناس SubSource",
                    );
                }
                match crate::commands::media::resolve_tool(state, "subsource") {
                    Err(err) => {
                        for &i in &needer_idxs {
                            items[i].stage = PipelineStage::Downloading;
                            items[i].outcome = Some(ItemOutcome::Skipped {
                                reason: format!("ابزار SubSource در دسترس نیست: {err}"),
                            });
                            counts.skipped += 1;
                        }
                    }
                    Ok(_sub_exe) => {
                        let needer_paths: Vec<String> = needer_idxs
                            .iter()
                            .map(|&i| items[i].video_path.clone())
                            .collect();
                        let library = state.library.lock().unwrap().clone();
                        let plan = create_download_plan(&library, &needer_paths);
                        for skipped in &plan.skipped {
                            if let Some(rt) = items
                                .iter_mut()
                                .find(|rt| rt.video_path == skipped.video_path)
                            {
                                map_plan_skip(rt, skipped, &mut counts);
                            }
                        }
                        let result = crate::commands::subsource::run_download_blocking(
                            state,
                            &plan.items,
                            Some(key),
                            io.staging_base,
                            &cancel,
                            &mut |p| {
                                control.set_message(p.message.clone());
                                super::emit_to(
                                    sink,
                                    PipelineEvent::State {
                                        snapshot: control.snapshot(),
                                    },
                                );
                            },
                        );
                        control.set_staged_paths(result.staging_paths.clone());
                        staged_paths.extend(result.staging_paths.iter().cloned());
                        for root in &result.staging_paths {
                            staging_guard.add(root);
                        }
                        counts.downloaded += result.staged as u64;
                        for skipped in &result.skipped {
                            if let Some(rt) = items
                                .iter_mut()
                                .find(|rt| rt.video_path == skipped.video_path)
                            {
                                map_runtime_skip(rt, skipped, &mut counts);
                            }
                        }
                        for source in &result.archive_sources {
                            if let Some(rt) = items
                                .iter_mut()
                                .find(|rt| rt.video_path == source.video_path)
                            {
                                rt.archive_sources.push(source.clone());
                                rt.stage_status = StageStatus::Done;
                            }
                        }
                        // صداقت گزارش: آیتم‌های پلن‌شده که بعد از دانلود بدون
                        // نتیجه ماندند — دلیل واقعی دانلود را حمل می‌کنند، نه
                        // یک پیام گیج‌کننده از فاز آرشیو.
                        if !result.cancelled {
                            for item in &plan.items {
                                let Some(rt) =
                                    items.iter_mut().find(|rt| rt.video_path == item.video_path)
                                else {
                                    continue;
                                };
                                if rt.outcome.is_some() {
                                    continue;
                                }
                                let has_real_output =
                                    rt.archive_sources.iter().any(archive_output_dir_exists);
                                if !result.success && !has_real_output {
                                    // دانلود شکست خورده و هیچ خروجی واقعی نداشته —
                                    // فاز آرشیو برایش بی‌معناست؛ دلیل اصلی حفظ می‌شود
                                    rt.outcome = Some(ItemOutcome::Failed {
                                        reason: format!(
                                            "دانلود ناموفق بود: {} (کد خروج: {})",
                                            result.message,
                                            result
                                                .exit_code
                                                .map(|c| c.to_string())
                                                .unwrap_or_else(|| "—".into()),
                                        ),
                                    });
                                    counts.failed += 1;
                                    rt.archive_sources.clear();
                                } else if result.success && !has_real_output {
                                    rt.outcome = Some(ItemOutcome::Skipped {
                                        reason:
                                            "دانلود انجام شد اما زیرنویسی برای این ویدیو یافت نشد."
                                                .into(),
                                    });
                                    counts.skipped += 1;
                                }
                                rt.stage_status = StageStatus::Done;
                            }
                            if !result.success {
                                control.push_warning(format!(
                                    "دانلود با خطا مواجه شد: {}",
                                    result.message
                                ));
                            }
                        }
                    }
                }
            }
        }
        // emit همهٔ شاخه‌ها — outcomeهای ست‌شدهٔ این مرحله باید به snapshot/خلاصه برسند
        sync_all(control, sink, &items);
        if cancel.load(Ordering::SeqCst) {
            mark_all_cancelled(control);
            return Err(PipelineError::Cancelled);
        }
        set_counts_snapshot(control, &mut counts);
    }
    ensure_running()?;

    // ---- S6: PlanningArchives ----
    control.set_stage(PipelineStage::PlanningArchives);
    push_state!("بررسی آرشیوهای دانلودشده…");
    let all_sources: Vec<_> = items
        .iter()
        .flat_map(|rt| rt.archive_sources.iter().cloned())
        .collect();
    let mut seven_zip: Option<PathBuf> = None;
    if !all_sources.is_empty() {
        match crate::commands::media::resolve_tool(state, "sevenZip") {
            Err(err) => {
                for rt in items.iter_mut() {
                    if !rt.archive_sources.is_empty() {
                        rt.stage = PipelineStage::PlanningArchives;
                        rt.stage_status = StageStatus::Skipped {
                            reason: format!("ابزار 7-Zip در دسترس نیست: {err}"),
                        };
                    }
                }
                sync_all(control, sink, &items);
            }
            Ok(exe) => {
                seven_zip = Some(exe.clone());
                let plan =
                    crate::archive::engine::plan_archives(&exe, &all_sources, &cancel, &mut |p| {
                        control.set_message(p.message.clone());
                        super::emit_to(
                            sink,
                            PipelineEvent::State {
                                snapshot: control.snapshot(),
                            },
                        );
                    });
                for plan_item in &plan.items {
                    let Some(pos) = items
                        .iter()
                        .position(|rt| rt.video_path == plan_item.video_path)
                    else {
                        continue;
                    };
                    items[pos].stage = PipelineStage::PlanningArchives;
                    use crate::archive::types::ArchivePlanStatus as APS;
                    match plan_item.status {
                        APS::Ready => {
                            items[pos].stage_status = StageStatus::Done;
                            if let Some(sel) = &plan_item.selection {
                                items[pos].artifacts.pre_selection = Some(PreSelectionArtifact {
                                    archive_file_name: sel.archive_file_name.clone(),
                                    member_path: sel.member_path.clone(),
                                });
                            }
                        }
                        APS::Ambiguous => {
                            // D3: چند کاندیدای آرشیو — حالت خودکار: قانون tier
                            // کیفیت (فقط برندهٔ یکتا انتخاب می‌شود)؛ حالت تعاملی:
                            // انتخاب صریح کاربر (رفتار فعلی)
                            let auto_pick: Option<
                                Result<(String, String, AutoDecisionRecord), String>,
                            > = if auto_mode {
                                match super::policy::decide_archive(true, &plan_item.candidates) {
                                    super::policy::ArchiveDecision::Auto { member, reasons } => {
                                        let record = AutoDecisionRecord {
                                            kind: DecisionKind::ArchiveCandidate,
                                            chosen: member.member_path.clone(),
                                            reasons,
                                        };
                                        Some(Ok((
                                            member.archive_file_name.clone(),
                                            member.member_path.clone(),
                                            record,
                                        )))
                                    }
                                    super::policy::ArchiveDecision::NeedsReview { reason } => {
                                        Some(Err(reason))
                                    }
                                    super::policy::ArchiveDecision::Ask => None,
                                }
                            } else {
                                None
                            };
                            let (selection, record) = match auto_pick {
                                Some(Ok((archive_file_name, member_path, record))) => {
                                    ((archive_file_name, member_path), Some(record))
                                }
                                Some(Err(reason)) => {
                                    // اطمینان کافی نیست — نیازمند بررسی، نه حدس
                                    items[pos].outcome = Some(ItemOutcome::NeedsReview { reason });
                                    counts.needs_review += 1;
                                    items[pos].stage_status = StageStatus::Done;
                                    sync_one(control, sink, &items, pos);
                                    continue;
                                }
                                None => {
                                    let payloads: Vec<DecisionOptionPayload> = plan_item
                                        .candidates
                                        .iter()
                                        .map(|c| DecisionOptionPayload::ArchiveCandidate {
                                            archive_file_name: c.archive_file_name.clone(),
                                            member_path: c.member_path.clone(),
                                        })
                                        .collect();
                                    let (vpath, vname) = (
                                        plan_item.video_path.clone(),
                                        plan_item.video_file_name.clone(),
                                    );
                                    let resolved = register_and_wait(
                                        control,
                                        sink,
                                        &mut items[pos],
                                        DecisionKind::ArchiveCandidate,
                                        &vpath,
                                        &vname,
                                        payloads,
                                    )?;
                                    let selection = match &resolved {
                                        DecisionOptionPayload::ArchiveCandidate {
                                            archive_file_name,
                                            member_path,
                                        } => (archive_file_name.clone(), member_path.clone()),
                                        _ => unreachable!("نوع تصمیم ثابت است"),
                                    };
                                    (selection, None)
                                }
                            };
                            items[pos].artifacts.pre_selection = Some(PreSelectionArtifact {
                                archive_file_name: selection.0,
                                member_path: selection.1,
                            });
                            items[pos].artifacts.auto_decision = record;
                            items[pos].stage_status = StageStatus::Done;
                        }
                        APS::NoMatch => {
                            items[pos].stage_status = StageStatus::Skipped {
                                reason: "در آرشیوهای دانلودشده منطبق فارسی یافت نشد".into(),
                            };
                        }
                    }
                    sync_one(control, sink, &items, pos);
                }
            }
        }
        if cancel.load(Ordering::SeqCst) {
            mark_all_cancelled(control);
            return Err(PipelineError::Cancelled);
        }
        sync_all(control, sink, &items);
    }
    ensure_running()?;

    // ---- S7: ExtractingArchives ----
    control.set_stage(PipelineStage::ExtractingArchives);
    push_state!("استخراج زیرنویس از آرشیوها…");
    if let Some(exe) = &seven_zip {
        let requests: Vec<crate::archive::types::ArchiveExecuteRequest> = items
            .iter()
            // آیتم‌هایی که در S6 نتیجهٔ قطعی گرفته‌اند (مثلاً NeedsReview سیاست
            // خودکار روی ابهام آرشیو) هرگز در S7 دوباره اجرا و بازنویسی نمی‌شوند
            .filter(|rt| !rt.archive_sources.is_empty() && rt.outcome.is_none())
            .filter_map(|rt| {
                let source = rt.archive_sources.first()?.clone();
                let selection = rt.artifacts.pre_selection.as_ref().map(|pre| {
                    crate::archive::types::ArchiveSelection {
                        archive_file_name: pre.archive_file_name.clone(),
                        member_path: pre.member_path.clone(),
                    }
                });
                Some(crate::archive::types::ArchiveExecuteRequest { source, selection })
            })
            .collect();
        if !requests.is_empty() {
            let result = crate::archive::engine::execute_archive_extraction(
                exe,
                &requests,
                &cancel,
                &mut |p| {
                    control.set_message(p.message.clone());
                    super::emit_to(
                        sink,
                        PipelineEvent::State {
                            snapshot: control.snapshot(),
                        },
                    );
                },
            );
            for item in &result.items {
                let Some(pos) = items.iter().position(|rt| rt.video_path == item.video_path) else {
                    continue;
                };
                items[pos].stage = PipelineStage::ExtractingArchives;
                use crate::archive::types::ArchiveItemStatus as AIS;
                match item.status {
                    AIS::Placed => {
                        items[pos].stage_status = StageStatus::Done;
                        items[pos].has_sidecar = true;
                        items[pos].generated_sync_input = true;
                        counts.archives_placed += 1;
                        if let Some(out) = &item.output_path {
                            items[pos].artifacts.sync_input_path = Some(out.clone());
                        }
                        refresh_entry_siblings(state, &items[pos].video_path, sink);
                    }
                    AIS::Conflict => {
                        items[pos].outcome = Some(ItemOutcome::OutputConflict {
                            preserved_path: item.output_path.clone().unwrap_or_default(),
                        });
                        items[pos].stage_status = StageStatus::Done;
                        counts.conflicts += 1;
                    }
                    AIS::Ambiguous => {
                        // نتیجهٔ پایانی صادقانه — نه Skipped عمومی از مرحلهٔ بعد
                        items[pos].outcome = Some(ItemOutcome::Skipped {
                            reason: "کاندیداهای آرشیو همچنان مبهم‌اند".into(),
                        });
                        items[pos].stage_status = StageStatus::Done;
                        counts.skipped += 1;
                    }
                    AIS::NoMatch => {
                        items[pos].outcome = Some(ItemOutcome::Skipped {
                            reason: "منطبقی یافت نشد".into(),
                        });
                        items[pos].stage_status = StageStatus::Done;
                        counts.skipped += 1;
                    }
                    AIS::Failed => {
                        // شکست استخراج آرشیو = شکست واقعی آیتم؛ دلیل اصلی حفظ می‌شود
                        items[pos].outcome = Some(ItemOutcome::Failed {
                            reason: item.message.clone(),
                        });
                        items[pos].stage_status = StageStatus::Done;
                        counts.failed += 1;
                    }
                    AIS::Cancelled => {}
                }
                sync_one(control, sink, &items, pos);
            }
        }
        sync_all(control, sink, &items);
        if cancel.load(Ordering::SeqCst) {
            mark_all_cancelled(control);
            return Err(PipelineError::Cancelled);
        }
    }
    ensure_running()?;

    // ---- S7.5: ProviderSearch — منابع جایگزین برای ویدیوهای بی‌زیرنویس ----
    // چندمنبعه با رتبه‌بندی: ترتیب منابع = وزن پایهٔ ثابت + آمار محدود اخیر
    // (clamp ±۰٫۲۵ و کف ۰٫۳۵ — هیچ منبعی حذف دائمی نمی‌شود). همهٔ منابعِ
    // موجود جست‌وجو می‌شوند، نتایج نرمال/حذف‌تکراری/رتبه‌بندی می‌شوند و فقط
    // بهترینِ بااطمینان دانلود و جانمایی می‌شود؛ شکست هر منبع گزارش می‌شود
    // و کار بقیه را از بین نمی‌برد.
    control.set_stage(PipelineStage::ProviderSearch);
    if preset.allows_online_sources() {
        push_state!("جست‌وجوی زیرنویس در منابع آنلاین…");
    } else {
        push_state!("جست‌وجوی آنلاین در این شیوه خاموش است.");
    }
    {
        let eligible_idxs: Vec<usize> = if preset.allows_online_sources() {
            items
                .iter()
                .enumerate()
                .filter(|(_, rt)| provider_fallback_eligible(rt))
                .map(|(i, _)| i)
                .collect()
        } else {
            Vec::new()
        };
        if eligible_idxs.is_empty() {
            if preset.allows_online_sources() {
                push_state!("هیچ ویدیویی نیازمند منبع جایگزین نیست.");
            }
        } else if let Some(config) = io.provider_search.as_ref() {
            let total = eligible_idxs.len() as u32;
            control.set_stage_progress(0, total);
            emit_state(control, sink);
            // منابع بدون کلید اصلاً وارد چرخش نمی‌شوند (بدون درخواست بیهوده).
            // Podnapisi عمداً این‌جا نیست؛ دامنهٔ آن در تست واقعی DNS ندارد.
            let mut available: Vec<&str> = Vec::new();
            if !config.os_api_key.trim().is_empty() {
                available.push("opensubtitles");
            }
            if config
                .subdl_api_key
                .as_deref()
                .is_some_and(|k| !k.trim().is_empty())
            {
                available.push("subdl");
            }
            let any_automatic_source = !available.is_empty();
            let ranked = config
                .stats
                .map(|stats| stats.borrow().ranked_order(&available))
                .unwrap_or_else(|| {
                    crate::providers::ranking::ProviderStats::default().ranked_order(&available)
                });
            if !any_automatic_source {
                push_state!("منبع خودکار فعالی برای جست‌وجو در دسترس نیست…");
            }

            for (done, &idx) in eligible_idxs.iter().enumerate() {
                if cancel.load(Ordering::SeqCst) {
                    mark_all_cancelled(control);
                    return Err(PipelineError::Cancelled);
                }
                let rt = &mut items[idx];
                rt.stage = PipelineStage::ProviderSearch;
                rt.stage_status = StageStatus::InProgress;
                emit_item(control, sink, rt);

                let video = PathBuf::from(&rt.video_path);
                let Some(entry) = crate::commands::media::get_entry(state, &rt.video_path) else {
                    rt.stage_status = StageStatus::Skipped {
                        reason: "ویدیو در کتابخانه نیست".into(),
                    };
                    emit_item(control, sink, rt);
                    continue;
                };
                let search_ctx = crate::providers::SearchContext::from_video(
                    &entry.file_name,
                    entry.show_name.as_deref(),
                    entry.season,
                    entry.episode,
                );
                // گزارش SubSource از نتیجهٔ S5/S7 — شفافیت همهٔ منابع در UI
                let mut reports: Vec<crate::providers::ProviderReport> =
                    vec![subsource_report_for(rt)];
                let mut all_results: Vec<crate::providers::NormalizedSubtitleResult> = Vec::new();
                let mut raw_count = 0usize;

                for (pi, provider) in ranked.iter().enumerate() {
                    if cancel.load(Ordering::SeqCst) {
                        mark_all_cancelled(control);
                        return Err(PipelineError::Cancelled);
                    }
                    // پیام وضعیت فارسی و کاربر-محور — جزئیات منبع در ردیف آیتم
                    control.set_message(format!(
                        "جست‌وجوی زیرنویس از منبع {} از {}…",
                        display_num(pi as u64 + 1),
                        display_num(ranked.len() as u64)
                    ));
                    let started = Instant::now();
                    let outcome = match provider.as_str() {
                        "podnapisi" => {
                            crate::providers::podnapisi::search(config.fetch, &search_ctx)
                                .map(|results| (results, ()))
                        }
                        "opensubtitles" => crate::providers::opensubtitles::search(
                            config.fetch,
                            &config.os_api_key,
                            &search_ctx,
                        )
                        .map(|results| (results, ())),
                        "subdl" => crate::providers::subdl::search(
                            config.fetch,
                            config.subdl_api_key.as_deref(),
                            &search_ctx,
                        )
                        .map(|results| (results, ())),
                        other => Err(crate::providers::ProviderError::new(
                            crate::providers::ProviderErrorKind::InvalidResponse,
                            format!("منبع ناشناخته در رتبه‌بندی: {other}"),
                        )),
                    };
                    let elapsed = started.elapsed();
                    match outcome {
                        Err(err) => {
                            let stat =
                                if err.kind == crate::providers::ProviderErrorKind::RateLimited {
                                    crate::providers::ranking::ProviderOutcome::RateLimited
                                } else {
                                    crate::providers::ranking::ProviderOutcome::Failure
                                };
                            config.record_stat(provider, stat, elapsed.as_millis());
                            reports.push(crate::providers::ProviderReport {
                                provider: provider.clone(),
                                results_count: 0,
                                error: Some(err.message.clone()),
                                error_kind: Some(err.kind),
                            });
                        }
                        Ok((results, ())) => {
                            raw_count += results.len();
                            let confident = results
                                .iter()
                                .filter_map(|r| crate::providers::score_result(r, &search_ctx))
                                .any(|s| s.confident);
                            if !confident {
                                // جست‌وجو سالم بود ولی برای این عنوان اطمینان نداشت
                                config.record_stat(
                                    provider,
                                    crate::providers::ranking::ProviderOutcome::NoResults,
                                    elapsed.as_millis(),
                                );
                            }
                            reports.push(crate::providers::ProviderReport {
                                provider: provider.clone(),
                                results_count: results.len(),
                                error: None,
                                error_kind: None,
                            });
                            all_results.extend(results);
                        }
                    }
                    super::emit_to(
                        sink,
                        PipelineEvent::State {
                            snapshot: control.snapshot(),
                        },
                    );
                }

                let ranked_results = crate::providers::dedup_scored_results(
                    crate::providers::rank_results(&all_results, &search_ctx),
                );
                let result_count = ranked_results.len();
                let best = ranked_results
                    .iter()
                    .find(|scored| scored.confident)
                    .cloned();

                match best {
                    None => {
                        let best_score = ranked_results.first().map(|s| s.score);
                        let reason = if !any_automatic_source {
                            String::from(
                                "هیچ منبع خودکاری برای جست‌وجوی آنلاین فعال نیست — گزینه‌های جایگزین را از کنار همین ویدیو انتخاب کنید.",
                            )
                        } else if raw_count == 0 {
                            String::from("هیچ نتیجه‌ای از منابع جایگزین یافت نشد.")
                        } else {
                            format!(
                                "نتایج منابع جایگزین اطمینان لازم را نداشتند — {} نتیجه، بهترین امتیاز {:.2} از {:.2}.",
                                result_count,
                                best_score.unwrap_or(0.0),
                                crate::providers::MIN_SELECT_SCORE
                            )
                        };
                        rt.artifacts.provider_search =
                            Some(crate::pipeline::types::ProviderSearchArtifact {
                                reports,
                                chosen_provider: None,
                                chosen_release: None,
                                chosen_score: None,
                                result_count: raw_count,
                                reason: reason.clone(),
                            });
                        // NeedsReview فقط وقتی نتیجه هست ولی اطمینان کافی نیست؛
                        // صفر نتیجه = شکست جست‌وجو، نه «نیازمند بررسی نتیجه‌ها»
                        if raw_count > 0 && supersedeable_outcome(rt) {
                            release_superseded_count(rt, &mut counts);
                            rt.outcome = Some(ItemOutcome::NeedsReview { reason });
                            counts.needs_review += 1;
                        }
                        rt.stage_status = StageStatus::Done;
                        emit_item(control, sink, rt);
                    }
                    Some(best) => {
                        // دانلود با سقف بستهٔ ۲ کاندیدا (بهترین → بعدی)
                        let candidates: Vec<&crate::providers::ScoredResult> = ranked_results
                            .iter()
                            .filter(|scored| scored.confident)
                            .take(2)
                            .collect();
                        match provider_download_and_place(
                            &video,
                            &candidates,
                            &config.os_api_key,
                            config.subdl_api_key.as_deref(),
                            config.fetch,
                        ) {
                            Ok(placed) => {
                                config.record_stat(
                                    &best.result.provider,
                                    crate::providers::ranking::ProviderOutcome::Success,
                                    0,
                                );
                                // نتیجهٔ جایگزین، skip/failed دانلودی قبلی را صادقانه
                                // جانشین می‌کند — شمارندهٔ قبلی هم آزاد می‌شود.
                                if supersedeable_outcome(rt) {
                                    release_superseded_count(rt, &mut counts);
                                    rt.outcome = None;
                                }
                                counts.provider_downloaded += 1;
                                rt.has_sidecar = true;
                                rt.generated_sync_input = true;
                                rt.artifacts.sync_input_path =
                                    Some(placed.0.to_string_lossy().into_owned());
                                rt.artifacts.provider_search =
                                    Some(crate::pipeline::types::ProviderSearchArtifact {
                                        reports,
                                        chosen_provider: Some(best.result.provider.clone()),
                                        chosen_release: best.result.release.clone(),
                                        chosen_score: Some(best.score),
                                        result_count,
                                        reason: format!(
                                            "انتخاب خودکار: بهترین تطبیق (فصل/قسمت/عنوان/کیفیت) با امتیاز {:.2} از {} نتیجه.",
                                            best.score, result_count
                                        ),
                                    });
                                crate::logging::info(
                                    "pipeline",
                                    &format!(
                                        "زیرنویس از منبع جایگزین ({}) دانلود و جانمایی شد: {}",
                                        best.result.provider,
                                        placed.0.display()
                                    ),
                                );
                                refresh_entry_siblings(state, &rt.video_path, sink);
                            }
                            Err(err) => {
                                // شکست دانلود از منبع انتخابی — آمار هم صادقانه
                                config.record_stat(
                                    &best.result.provider,
                                    crate::providers::ranking::ProviderOutcome::Failure,
                                    0,
                                );
                                rt.artifacts.provider_search =
                                    Some(crate::pipeline::types::ProviderSearchArtifact {
                                        reports,
                                        chosen_provider: Some(best.result.provider.clone()),
                                        chosen_release: best.result.release.clone(),
                                        chosen_score: Some(best.score),
                                        result_count,
                                        reason: err.clone(),
                                    });
                                if supersedeable_outcome(rt) {
                                    release_superseded_count(rt, &mut counts);
                                    rt.outcome = Some(ItemOutcome::Failed { reason: err });
                                    counts.failed += 1;
                                }
                                rt.stage_status = StageStatus::Done;
                            }
                        }
                        emit_item(control, sink, rt);
                    }
                }
                control.set_stage_progress(done as u32 + 1, total);
                emit_state(control, sink);
                ensure_running()?;
            }
            // راهنمای یک‌بارهٔ پایان جست‌وجو — فقط وقتی هیچ زیرنویسی برای
            // هیچ آیتمی پیدا نشد؛ نه برای هر قسمت.
            let run_warnings = control.warnings_snapshot();
            let hint = compute_search_hint(&items, config, &run_warnings);
            if hint.is_some() {
                control.set_search_hint(hint);
            }
            set_counts_snapshot(control, &mut counts);
            sync_all(control, sink, &items);
        }
    }
    ensure_running()?;

    // ---- S8: SelectingSyncInput ----
    control.set_stage(PipelineStage::SelectingSyncInput);
    push_state!("انتخاب ورودی سینک…");
    for rt in items.iter_mut() {
        if rt.outcome.is_some() || rt.has_sidecar || rt.artifacts.sync_input_path.is_some() {
            continue; // ورودی معلوم دارد یا نهایی است
        }
        if cancel.load(Ordering::SeqCst) {
            mark_all_cancelled(control);
            return Err(PipelineError::Cancelled);
        }
        rt.stage = PipelineStage::SelectingSyncInput;
        let video = PathBuf::from(&rt.video_path);
        match inspect_persian_sidecars(&video) {
            Err(_) => {
                rt.outcome = Some(ItemOutcome::Skipped {
                    reason: "بازبینی sidecarها ناموفق بود — fail-closed".into(),
                });
                counts.skipped += 1;
            }
            Ok(inspection) => {
                rt.artifacts.sidecar_conflicts = inspection.conflicts.clone();
                rt.artifacts.valid_sidecar_paths = inspection
                    .valid
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect();
                let synced = inspection
                    .valid
                    .iter()
                    .any(|p| crate::output_naming::is_synced_sidecar_path(&video, p));
                if synced && !softsub_mode {
                    rt.outcome = Some(ItemOutcome::AlreadySynced);
                    counts.already_synced += 1;
                    rt.stage_status = StageStatus::Done;
                } else {
                    let normal: Vec<PathBuf> = inspection
                        .valid
                        .iter()
                        .filter(|p| {
                            softsub_mode || !crate::output_naming::is_synced_sidecar_path(&video, p)
                        })
                        .cloned()
                        .collect();
                    match normal.len() {
                        1 => {
                            // دقیقاً یک کاندیدا — انتخاب خودکار مجاز
                            rt.artifacts.sync_input_path =
                                Some(normal[0].to_string_lossy().into_owned());
                            rt.stage_status = StageStatus::Done;
                        }
                        0 => {
                            rt.outcome = Some(ItemOutcome::Skipped {
                                reason: "ورودی سینک معتبری یافت نشد".into(),
                            });
                            counts.skipped += 1;
                        }
                        _ => {
                            // ≥۲ → حالت خودکار: امتیازدهی محتوای فایل‌ها؛ حالت
                            // تعاملی: تصمیم صریح کاربر — هیچ انتخاب خودکار
                            let mut auto_record: Option<AutoDecisionRecord> = None;
                            let mut chosen: Option<PathBuf> = None;
                            if auto_mode {
                                rt.stage_status = StageStatus::InProgress;
                                emit_item(control, sink, rt);
                                let scores = super::policy::score_sidecar_files(
                                    &normal,
                                    video_duration_secs(state, &video, &cancel),
                                );
                                match super::policy::decide_sync_sidecar(true, &scores) {
                                    super::policy::SidecarDecision::Auto { path, reasons } => {
                                        auto_record = Some(AutoDecisionRecord {
                                            kind: DecisionKind::SyncSidecar,
                                            chosen: path.display().to_string(),
                                            reasons,
                                        });
                                        chosen = Some(path);
                                    }
                                    super::policy::SidecarDecision::NeedsReview { reason } => {
                                        rt.outcome = Some(ItemOutcome::NeedsReview { reason });
                                        counts.needs_review += 1;
                                        rt.stage_status = StageStatus::Done;
                                        emit_item(control, sink, rt);
                                        continue;
                                    }
                                    super::policy::SidecarDecision::Ask => {}
                                }
                            }
                            let chosen = match chosen {
                                Some(path) => path,
                                None => {
                                    rt.stage_status = StageStatus::NeedsDecision {
                                        decision_id: String::new(),
                                    };
                                    emit_item(control, sink, rt);
                                    let payloads = normal
                                        .iter()
                                        .map(|p| DecisionOptionPayload::SidecarPath {
                                            path: p.clone(),
                                        })
                                        .collect();
                                    let (vpath, vname) =
                                        (rt.video_path.clone(), rt.video_file_name.clone());
                                    let resolved = register_and_wait(
                                        control,
                                        sink,
                                        rt,
                                        DecisionKind::SyncSidecar,
                                        &vpath,
                                        &vname,
                                        payloads,
                                    )?;
                                    match &resolved {
                                        DecisionOptionPayload::SidecarPath { path } => path.clone(),
                                        _ => unreachable!("نوع تصمیم ثابت است"),
                                    }
                                }
                            };
                            // revalidation تازه — fail-closed (انتخاب خودکار هم معاف نیست)
                            let validation = crate::subtitle::validation::validate_file(&chosen);
                            if chosen.is_file() && validation.valid && validation.has_persian {
                                rt.artifacts.sync_input_path =
                                    Some(chosen.to_string_lossy().into_owned());
                                rt.artifacts.auto_decision = auto_record;
                                rt.stage_status = StageStatus::Done;
                            } else {
                                rt.stage_status = StageStatus::Failed {
                                    reason: "کاندیدای انتخاب‌شده دیگر معتبر نیست".into(),
                                };
                            }
                        }
                    }
                }
            }
        }
        emit_item(control, sink, rt);
        ensure_running()?;
    }

    // ---- S9: Syncing — pool باند به syncWorkers ----
    control.set_stage(PipelineStage::Syncing);
    control.set_active(0);
    push_state!("همگام‌سازی زیرنویس‌ها…");
    let ffs_res = crate::commands::media::resolve_tool(state, "ffsubsync");
    let ffmpeg_res = crate::commands::media::resolve_tool(state, "ffmpeg");
    let jobs: Vec<(usize, PathBuf, PathBuf)> = items
        .iter()
        .enumerate()
        .filter(|(_, rt)| {
            rt.outcome.is_none()
                && rt
                    .artifacts
                    .sync_input_path
                    .as_deref()
                    .map(|p| !p.is_empty())
                    .unwrap_or(false)
        })
        .map(|(i, rt)| {
            (
                i,
                PathBuf::from(&rt.video_path),
                PathBuf::from(rt.artifacts.sync_input_path.clone().unwrap()),
            )
        })
        .collect();

    let mut sync_outcomes: HashMap<usize, crate::sync::SyncOutcome> = HashMap::new();
    match (&ffs_res, &ffmpeg_res) {
        (Ok(ffs_exe), Ok(ffmpeg_exe)) if !jobs.is_empty() => {
            // snapshot S0 — نه خواندن زندهٔ تنظیمات وسط run (سازگاری پروفایل)
            let mut config = crate::sync::SyncConfig::from(&settings.processing);
            if preset.uses_all_sync_strategies() {
                config.multi_segment = true;
            }
            // شمارهٔ تلاش هر ویدیو (تنظیم دوباره‌ها) — نردبان استراتژی سینک می‌چرخد
            let attempts = state
                .sync_attempts
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            let queue: Arc<Mutex<VecDeque<usize>>> =
                Arc::new(Mutex::new(jobs.iter().map(|(i, _, _)| *i).collect()));
            let requests: Arc<Mutex<HashMap<usize, crate::sync::SyncRequest>>> =
                Arc::new(Mutex::new(
                    jobs.iter()
                        .map(|(i, video, sub)| {
                            (
                                *i,
                                crate::sync::SyncRequest {
                                    video_path: video.clone(),
                                    video_duration_seconds: video_duration_secs(
                                        state, video, &cancel,
                                    ),
                                    subtitle_path: sub.clone(),
                                    ffsubsync_path: ffs_exe.clone(),
                                    ffmpeg_path: Some(ffmpeg_exe.clone()),
                                    config,
                                    workspace_root: None,
                                    attempt: attempts
                                        .get(&video.to_string_lossy().into_owned())
                                        .copied(),
                                    // حالت خودکار: سقف تلاش + انتخاب بهترین نتیجهٔ
                                    // validated با شواهد کیفیت؛ تعاملی: رفتار فعلی
                                    select_best: auto_mode,
                                    max_strategies: if auto_mode {
                                        Some(max_sync_attempts)
                                    } else {
                                        None
                                    },
                                    timeout_override: None,
                                },
                            )
                        })
                        .collect(),
                ));
            let outcomes: Arc<Mutex<HashMap<usize, crate::sync::SyncOutcome>>> = Default::default();
            let workers = sync_workers.min(jobs.len());
            // نمایندهٔ UI برای stage سینک: پیام/فایل جاری/active را از workerها
            // با throttle منتشر می‌کند تا UI در طول FFsubsync زنده بماند.
            let ui = Arc::new(SyncUi::new(
                Arc::clone(control),
                Arc::clone(sink),
                jobs.iter()
                    .filter_map(|(i, _, _)| {
                        items.get(*i).map(|rt| {
                            let mut snap = rt.snapshot();
                            snap.stage = PipelineStage::Syncing;
                            snap.stage_status = StageStatus::Pending;
                            (*i, snap)
                        })
                    })
                    .collect(),
                jobs.len() as u32,
            ));
            control.set_stage_progress(0, jobs.len() as u32);
            let mut pool = Vec::new();
            let _ = (&ffs_res, &ffmpeg_res);
            for _ in 0..workers {
                let queue = Arc::clone(&queue);
                let requests = Arc::clone(&requests);
                let outcomes = Arc::clone(&outcomes);
                let cancel = Arc::clone(&cancel);
                let ui = Arc::clone(&ui);
                pool.push(std::thread::spawn(move || loop {
                    let Some(idx) = queue
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .pop_front()
                    else {
                        break;
                    };
                    if cancel.load(Ordering::SeqCst) {
                        outcomes
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .insert(
                                idx,
                                crate::sync::SyncOutcome::bare(
                                    crate::sync::SyncStatus::Cancelled,
                                    "لغو شد",
                                ),
                            );
                        continue;
                    }
                    let Some(request) = requests
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .get(&idx)
                        .cloned()
                    else {
                        break;
                    };
                    ui.started(idx);
                    let outcome = crate::sync::run_sync(&request, &cancel, &mut |p| {
                        ui.progress(idx, &p);
                    });
                    ui.finished(idx, &outcome);
                    outcomes
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .insert(idx, outcome);
                }));
            }
            for handle in pool {
                let _ = handle.join();
            }
            ui.finish_all();
            {
                let mut map = outcomes.lock().unwrap_or_else(PoisonError::into_inner);
                for (idx, outcome) in map.drain() {
                    sync_outcomes.insert(idx, outcome);
                }
            }
        }
        (Err(err), _) | (_, Err(err)) if !jobs.is_empty() => {
            for (idx, _, _) in &jobs {
                items[*idx].stage_status = StageStatus::Skipped {
                    reason: format!("ابزار سینک در دسترس نیست: {err}"),
                };
            }
            sync_all(control, sink, &items);
        }
        _ => {}
    }
    if cancel.load(Ordering::SeqCst) {
        mark_all_cancelled(control);
        return Err(PipelineError::Cancelled);
    }
    ensure_running()?;

    // ---- S10: Finalizing — جانمایی no-overwrite ----
    control.set_stage(PipelineStage::Finalizing);
    push_state!("جانمایی خروجی‌های سینک‌شده…");
    for (idx, outcome) in sync_outcomes {
        use crate::sync::SyncStatus as SS;
        let rt = &mut items[idx];
        rt.stage = PipelineStage::Finalizing;
        match outcome.status {
            SS::Synced => {
                let Some(candidate) = outcome.output_path.clone() else {
                    rt.outcome = Some(ItemOutcome::Failed {
                        reason: "سینک موفق بود اما مسیر کاندیدا گم شد".into(),
                    });
                    counts.failed += 1;
                    rt.stage_status = StageStatus::Done;
                    continue;
                };
                // رکورد تلاش‌های سینک — شفافیت کامل استراتژی‌ها برای UI/گزارش
                let sync_attempt_records = outcome.attempts.clone();
                let video = PathBuf::from(&rt.video_path);
                if softsub_mode {
                    let mux_result = (|| {
                        let ffmpeg_exe = crate::commands::media::resolve_tool(state, "ffmpeg")
                            .map_err(|error| {
                                crate::subtitle::mux::MuxError::Probe(format!(
                                    "ابزار FFmpeg برای ساخت SoftSub در دسترس نیست: {error}"
                                ))
                            })?;
                        let ffprobe_exe = crate::commands::media::resolve_tool(state, "ffprobe")
                            .map_err(|error| {
                                crate::subtitle::mux::MuxError::Probe(format!(
                                "ابزار FFprobe برای بررسی استریم‌های ویدیو در دسترس نیست: {error}"
                            ))
                            })?;
                        crate::subtitle::mux::softsub_in_place(
                            &ffmpeg_exe,
                            &ffprobe_exe,
                            &video,
                            &candidate,
                            rt.embedded_stream_index,
                            &cancel,
                        )
                    })();
                    match mux_result {
                        Ok(success) => {
                            let mut completed_outcome = outcome;
                            let discard_warnings = completed_outcome
                                .take_workspace()
                                .map(|handle| handle.discard())
                                .unwrap_or_default();
                            for warning in discard_warnings {
                                control.push_warning(warning);
                            }
                            if let Some(warning) = success.cleanup_warning {
                                control.push_warning(warning);
                            }
                            if let Some(warning) = remove_generated_sync_input(rt) {
                                control.push_warning(warning);
                            }
                            rt.outcome = Some(ItemOutcome::SoftSubbed {
                                video_path: rt.video_path.clone(),
                            });
                            rt.artifacts.offset_seconds = completed_outcome.offset_seconds;
                            rt.artifacts.sync_strategy = completed_outcome.strategy.clone();
                            rt.artifacts.sync_attempts = sync_attempt_records;
                            counts.softsubbed += 1;
                            rt.stage_status = StageStatus::Done;
                            refresh_entry_siblings(state, &rt.video_path, sink);
                        }
                        Err(crate::subtitle::mux::MuxError::Cancelled) => {
                            rt.artifacts.sync_candidate_path = outcome
                                .workspace_display_root()
                                .map(|path| path.to_string_lossy().into_owned());
                            rt.stage_status = StageStatus::Failed {
                                reason: "عملیات SoftSub لغو شد؛ فایل اصلی تغییر نکرد".into(),
                            };
                            emit_item(control, sink, rt);
                            mark_all_cancelled(control);
                            return Err(PipelineError::Cancelled);
                        }
                        Err(error) => {
                            rt.outcome = Some(ItemOutcome::Failed {
                                reason: format!("ساخت SoftSub ناموفق بود: {error}"),
                            });
                            rt.artifacts.sync_candidate_path = outcome
                                .workspace_display_root()
                                .map(|path| path.to_string_lossy().into_owned());
                            counts.failed += 1;
                            rt.stage_status = StageStatus::Done;
                        }
                    }
                    emit_item(control, sink, rt);
                    continue;
                }

                // نام خروجی قرارداد ثابت دارد: هم‌نام خود ویدیو با پسوند
                // قراردادی حفظ‌شده؛ تعارض مثل سابق از مسیر no-overwrite
                // (create_new) با حفظ هر دو فایل می‌گذرد
                let target = crate::output_naming::synced_sidecar_target(&video);
                match crate::archive::placement::place_subtitle(&candidate, &target) {
                    Ok(_) => {
                        // workspace فقط پس از جانمایی موفق حذف می‌شود
                        let mut placed_outcome = outcome;
                        let discard_warnings = placed_outcome
                            .take_workspace()
                            .map(|handle| handle.discard())
                            .unwrap_or_default();
                        for warning in discard_warnings {
                            control.push_warning(warning);
                        }
                        rt.outcome = Some(ItemOutcome::Synced {
                            output_path: target.to_string_lossy().into_owned(),
                        });
                        rt.artifacts.placed_path = Some(target.to_string_lossy().into_owned());
                        rt.artifacts.offset_seconds = placed_outcome.offset_seconds;
                        rt.artifacts.sync_strategy = placed_outcome.strategy.clone();
                        rt.artifacts.sync_attempts = sync_attempt_records;
                        // ورودی سینک ساختهٔ همین اجرا (استخراج Track / دانلود
                        // Provider / آرشیو) دیگر لازم نیست؛ حذف آن مانع باقی
                        // ماندن هم‌زمان `<stem>.fa.srt` و `<stem>.srt` می‌شود.
                        if let Some(warning) = remove_generated_sync_input(rt) {
                            control.push_warning(warning);
                        }
                        counts.synced += 1;
                        refresh_entry_siblings(state, &rt.video_path, sink);
                    }
                    Err(crate::archive::placement::PlacementError::TargetExists(preserved)) => {
                        // تعارض: مقصد + کاندیدا هر دو حفظ می‌شوند؛ هیچ حذفی
                        rt.outcome = Some(ItemOutcome::OutputConflict {
                            preserved_path: preserved.to_string_lossy().into_owned(),
                        });
                        rt.artifacts.conflict_path = Some(preserved.to_string_lossy().into_owned());
                        rt.artifacts.sync_candidate_path = outcome
                            .workspace_display_root()
                            .map(|p| p.to_string_lossy().into_owned());
                        counts.conflicts += 1;
                        rt.stage_status = StageStatus::Done;
                    }
                    Err(err) => {
                        rt.outcome = Some(ItemOutcome::Failed {
                            reason: format!("جانمایی ناموفق: {err}"),
                        });
                        rt.artifacts.sync_candidate_path = outcome
                            .workspace_display_root()
                            .map(|p| p.to_string_lossy().into_owned());
                        counts.failed += 1;
                        rt.stage_status = StageStatus::Done;
                    }
                }
            }
            SS::UnchangedLowQuality => {
                rt.outcome = Some(ItemOutcome::UnchangedLowQuality {
                    reason: outcome.summary.clone(),
                });
                counts.unchanged_low_quality += 1;
                rt.stage_status = StageStatus::Done;
            }
            SS::Cancelled => {} // لغو سراسری پایین‌تر مدیریت می‌شود
            _ => {
                rt.outcome = Some(ItemOutcome::Failed {
                    reason: outcome.diagnostic.clone(),
                });
                counts.failed += 1;
                rt.stage_status = StageStatus::Done;
            }
        }
        emit_item(control, sink, rt);
    }

    // ---- اقدام‌های جایگزین — فقط پس از پایان کامل مسیر خودکار ----
    // این پرچم‌ها به UI می‌گویند «هر دو مسیر داخلی و آنلاین تمام شده و
    // نتیجه‌ای نبوده»؛ نه صرفاً «یک مرحله رد شد». پیام‌ها غیرفنی‌اند و
    // جزئیات Provider در artifact/report می‌ماند.
    for rt in items.iter_mut() {
        rt.artifacts.recovery = recovery_actions_for(rt, preset.allows_online_sources());
    }
    sync_all(control, sink, &items);

    // ---- Done ----
    control.set_stage(PipelineStage::Done);
    control.set_status(PipelineStatus::Completed);
    control.set_active(0);
    control.set_current_file(None);
    control.set_cancelling(false);
    set_counts_snapshot(control, &mut counts);
    let duration_ms = started.elapsed().as_millis() as u64;
    control.set_message("pipeline کامل شد.");
    let summary = {
        let g = control.lock_inner();
        PipelineSummary {
            run_id: control.run_id().to_string(),
            status: PipelineStatus::Completed,
            cancelled: false,
            counts: g.counts,
            items: g.items.clone(),
            invalid_selections: g.invalid_selections.clone(),
            staged_paths: g.staged_paths.clone(),
            warnings: g.warnings.clone(),
            key_store_error: g.key_store_error.clone(),
            search_hint: g.search_hint.clone(),
            duration_ms,
            ephemeral: true,
        }
    };
    super::emit_to(
        sink,
        PipelineEvent::State {
            snapshot: control.snapshot(),
        },
    );
    Ok(summary)
}

// ---------------------------------------------------------------------
// helperها
// ---------------------------------------------------------------------

/// ثبت نتیجهٔ نهایی هاردساب و پاک‌کردن شمارندهٔ قبلی در صورت بازنویسی
/// AlreadySynced (sidecar موجود هرگز به‌تنهایی مانع تشخیص تصویری نمی‌شود).
fn mark_hardsub_outcome(rt: &mut ItemRuntime, provenance: &str, counts: &mut PipelineCounts) {
    if matches!(rt.outcome, Some(ItemOutcome::AlreadySynced)) {
        counts.already_synced = counts.already_synced.saturating_sub(1);
    }
    rt.outcome = Some(ItemOutcome::Hardsubbed);
    rt.artifacts.hardsub_provenance = Some(provenance.into());
    rt.stage_status = StageStatus::Done;
    counts.hardsubbed += 1;
}

/// همهٔ اعداد نمایشی با ارقام لاتین — سیاست واحد UI.
fn display_num(value: u64) -> String {
    value.to_string()
}

fn resolve_all_tools(state: &AppState) -> HashMap<&'static str, Option<PathBuf>> {
    let mut map = HashMap::new();
    for id in ["ffprobe", "ffmpeg", "subsource", "sevenZip", "ffsubsync"] {
        map.insert(id, crate::commands::media::resolve_tool(state, id).ok());
    }
    map
}

fn set_counts_snapshot(control: &PipelineControl, counts: &mut PipelineCounts) {
    counts.decisions_pending = 0;
    control.set_counts(*counts);
}

/// نتیجهٔ نمایشی فوری یک job سینک — صادقانه و بدون ادعای جانمایی.
/// Cancelled نتیجه نمی‌گیرد (mark_all_cancelled پس از pool می‌گذارد).
fn interim_outcome(outcome: &crate::sync::SyncOutcome) -> Option<ItemOutcome> {
    use crate::sync::SyncStatus as SS;
    match outcome.status {
        SS::Synced => outcome.output_path.as_ref().map(|p| ItemOutcome::Synced {
            output_path: p.to_string_lossy().into_owned(),
        }),
        SS::UnchangedLowQuality => Some(ItemOutcome::UnchangedLowQuality {
            reason: outcome.summary.clone(),
        }),
        SS::Cancelled => None,
        _ => Some(ItemOutcome::Failed {
            reason: outcome.diagnostic.clone(),
        }),
    }
}

/// پل پیشرفت stage سینک بین workerهای موازی و UI.
///
/// - فقط رویدادهای واقعی: شروع/پایان هر فایل و پیام‌های خود FFsubsync.
/// - رویداد State با throttle منتشر می‌شود تا Tauri/React زیر بار نرود.
/// - پایان هر job نتیجهٔ واقعی آن را روی ردیف می‌نشیند؛ جانمایی نهایی در
///   Finalizing همان outcome را refine می‌کند.
struct SyncUi {
    control: Arc<PipelineControl>,
    sink: super::SinkStore,
    base: HashMap<usize, PipelineItemSnapshot>,
    active: Mutex<BTreeMap<usize, String>>,
    last_emit: Mutex<Instant>,
    /// شمارندهٔ واقعی jobهای تمام‌شدهٔ سینک — مبنای stage_progress
    sync_done: AtomicU32,
    sync_total: u32,
}

impl SyncUi {
    fn new(
        control: Arc<PipelineControl>,
        sink: super::SinkStore,
        base: HashMap<usize, PipelineItemSnapshot>,
        sync_total: u32,
    ) -> Self {
        SyncUi {
            control,
            sink,
            base,
            active: Mutex::new(BTreeMap::new()),
            last_emit: Mutex::new(Instant::now() - Duration::from_secs(1)),
            sync_done: AtomicU32::new(0),
            sync_total,
        }
    }

    fn name_of(&self, idx: usize) -> String {
        self.base
            .get(&idx)
            .map(|s| s.video_file_name.clone())
            .unwrap_or_else(|| "—".into())
    }

    fn active_count(&self) -> usize {
        self.active
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    fn emit_state(&self, force: bool) {
        {
            let mut last = self
                .last_emit
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if !force && last.elapsed() < Duration::from_millis(400) {
                return;
            }
            *last = Instant::now();
        }
        super::emit_to(
            &self.sink,
            PipelineEvent::State {
                snapshot: self.control.snapshot(),
            },
        );
    }

    fn started(&self, idx: usize) {
        let name = self.name_of(idx);
        self.active
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(idx, name.clone());
        if let Some(mut snap) = self.base.get(&idx).cloned() {
            snap.stage = PipelineStage::Syncing;
            snap.stage_status = StageStatus::InProgress;
            self.control.put_item_snapshot(snap.clone());
            super::emit_to(&self.sink, PipelineEvent::Item { item: snap });
        }
        self.control.set_current_file(Some(name.clone()));
        self.control.set_active(self.active_count());
        self.control.set_message(format!("همگام‌سازی: {name}"));
        self.emit_state(true);
    }

    fn progress(&self, idx: usize, progress: &crate::sync::SyncProgress) {
        let name = self.name_of(idx);
        self.control.set_current_file(Some(name.clone()));
        self.control.set_active(self.active_count());
        self.control
            .set_message(format!("{name} — {}", progress.message));
        self.emit_state(false);
    }

    fn finished(&self, idx: usize, outcome: &crate::sync::SyncOutcome) {
        let name = self.name_of(idx);
        self.active
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&idx);
        if let Some(mut snap) = self.base.get(&idx).cloned() {
            snap.stage = PipelineStage::Syncing;
            snap.stage_status = StageStatus::Done;
            // نتیجهٔ واقعی این job بلافاصله روی ردیف می‌نشیند — پیش از
            // جانمایی نهایی S10؛ جانمایی بعداً همان outcome را refine می‌کند
            snap.outcome = interim_outcome(outcome);
            self.control.put_item_snapshot(snap.clone());
            super::emit_to(&self.sink, PipelineEvent::Item { item: snap });
        }
        let active = self.active_count();
        let next = self
            .active
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .next()
            .cloned();
        self.control.set_active(active);
        self.control.set_current_file(next);
        self.control
            .set_message(format!("همگام‌سازی انجام شد: {name}"));
        let done = self.sync_done.fetch_add(1, Ordering::SeqCst) + 1;
        self.control.set_stage_progress(done, self.sync_total);
        self.emit_state(true);
    }

    /// پایان pool — active/فایل جاری پاک می‌شوند و وضعیت نهایی منتشر می‌شود.
    fn finish_all(&self) {
        self.active
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        self.control.set_active(0);
        self.control.set_current_file(None);
        self.emit_state(true);
    }
}

/// آیا خروجی دانلود برای این منبع واقعاً روی دیسک هست؟ ثبت provenance پیش
/// از اجرای CLI انجام می‌شود؛ پس وجود «پوشهٔ sub» در staging تنها نشانهٔ
/// خروجی واقعی است — نه خود رکورد provenance.
fn archive_output_dir_exists(source: &crate::subsource::plan::ArchiveSource) -> bool {
    let dir = Path::new(&source.staging_root)
        .join(&source.relative_video_dir)
        .join("sub");
    dir.is_dir()
}

/// emit آیتم مستقیماً از rt قابل-mut — برای حلقه‌های iter_mut.
fn emit_item(control: &PipelineControl, sink: &super::SinkStore, rt: &ItemRuntime) {
    let snapshot = rt.snapshot();
    control.put_item_snapshot(snapshot.clone());
    super::emit_to(sink, PipelineEvent::Item { item: snapshot });
}

/// انتشار snapshot وضعیت — پس از هر تغییر واقعی `stage_progress` لازم است؛
/// در غیر این صورت ETA و درصد مرحله تا رویداد بعدی در فرانت تازه نمی‌شوند.
fn emit_state(control: &PipelineControl, sink: &super::SinkStore) {
    super::emit_to(
        sink,
        PipelineEvent::State {
            snapshot: control.snapshot(),
        },
    );
}

fn sync_all(control: &PipelineControl, sink: &super::SinkStore, items: &[ItemRuntime]) {
    for rt in items {
        emit_item(control, sink, rt);
    }
}

fn sync_one(control: &PipelineControl, sink: &super::SinkStore, items: &[ItemRuntime], idx: usize) {
    let snapshot = items[idx].snapshot();
    control.put_item_snapshot(snapshot.clone());
    super::emit_to(sink, PipelineEvent::Item { item: snapshot });
}

fn mark_all_cancelled(control: &PipelineControl) {
    let mut g = control.lock_inner();
    for item in &mut g.items {
        if item.outcome.is_none() {
            item.outcome = Some(ItemOutcome::Cancelled);
            item.stage_status = StageStatus::Done;
        }
    }
    g.status = PipelineStatus::Cancelled;
    g.counts.decisions_pending = 0;
    g.active = 0;
    g.current_file = None;
    g.cancelling = false;
    drop(g);
    control.set_message("pipeline لغو شد.");
}

/// فقط وضعیت واقعی کتابخانه را می‌بیند — Extracted → sidecar تازه موجود است.
fn refresh_sidecar_flags(
    state: &AppState,
    items: &mut [ItemRuntime],
    control: &PipelineControl,
    sink: &super::SinkStore,
) {
    for rt in items.iter_mut() {
        if rt.outcome.is_some() {
            continue;
        }
        // آیتم‌های has_sidecar بدون ورودی سینک هم باید ورودی‌شان از
        // last_extraction پر شود (نه فقط آیتم‌های بدون sidecar)
        if rt.has_sidecar && rt.artifacts.sync_input_path.is_some() {
            continue;
        }
        let Some(entry) = crate::commands::media::get_entry(state, &rt.video_path) else {
            continue;
        };
        if entry
            .analysis
            .as_ref()
            .map(|a| a.status == AnalysisStatus::Extracted)
            .unwrap_or(false)
        {
            rt.has_sidecar = true;
            rt.stage_status = StageStatus::Done;
            if let Some(extraction) = entry
                .analysis
                .as_ref()
                .and_then(|a| a.last_extraction.as_ref())
            {
                rt.artifacts.sync_input_path = Some(extraction.target_path.clone());
            }
            emit_item(control, sink, rt);
        }
    }
}

/// فقط فایل زیرنویسی را حذف می‌کند که همین اجرای pipeline ساخته است؛
/// فایل‌های قبلی کاربر یا فایل‌های خارج از پوشهٔ ویدیو هرگز حذف نمی‌شوند.
fn remove_generated_sync_input(rt: &ItemRuntime) -> Option<String> {
    if !rt.generated_sync_input {
        return None;
    }
    let video = Path::new(&rt.video_path);
    let input = rt.artifacts.sync_input_path.as_deref()?;
    let subtitle = Path::new(input);
    if subtitle == video || subtitle.parent() != video.parent() {
        return Some(format!(
            "فایل موقت زیرنویس به‌صورت خودکار حذف نشد و برای بررسی حفظ شد: {input}"
        ));
    }
    match std::fs::symlink_metadata(subtitle) {
        Ok(metadata)
            if metadata.is_file() && !crate::archive::listing::is_link_or_reparse(&metadata) =>
        {
            std::fs::remove_file(subtitle).err().map(|error| {
                format!("SoftSub موفق بود اما حذف زیرنویس موقت ناموفق شد: {input} ({error})")
            })
        }
        Ok(_) => Some(format!(
            "زیرنویس موقت حذف نشد چون دیگر یک فایل معمولی امن نیست: {input}"
        )),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => Some(format!(
            "بررسی زیرنویس موقت برای حذف ناموفق بود؛ فایل حفظ شد: {input} ({error})"
        )),
    }
}
fn refresh_entry_siblings(state: &AppState, video_path: &str, sink: &super::SinkStore) {
    let Some(mut entry) = crate::commands::media::get_entry(state, video_path) else {
        return;
    };
    let parent = PathBuf::from(&entry.parent_dir);
    let stem = Path::new(&entry.file_name)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    entry.sibling_subtitles = crate::scanner::scan_sibling_subtitles(&parent, &stem);
    crate::commands::media::apply_entry(state, entry.clone());
    super::emit_to(sink, PipelineEvent::LibraryEntry { entry });
}

/// نگاشت skipهای پلن (typed) به آیتم — هیچ parse رشته‌ای.
fn map_plan_skip(rt: &mut ItemRuntime, skipped: &SkippedDownload, counts: &mut PipelineCounts) {
    rt.stage = PipelineStage::Downloading;
    match skipped.code {
        SkipReasonCode::ValidSidecarExists => {
            // sidecar معتبر موجود → به SelectingSyncInput می‌رود (نه دانلود)
            rt.sidecar_valid = skipped
                .valid_sidecar_paths
                .iter()
                .map(PathBuf::from)
                .collect();
            rt.stage_status = StageStatus::Done;
        }
        SkipReasonCode::SidecarConflict => {
            rt.outcome = Some(ItemOutcome::Skipped {
                reason: skipped.reason.clone(),
            });
            rt.artifacts.sidecar_conflicts = skipped.sidecar_conflicts.clone();
            counts.skipped += 1;
            rt.stage_status = StageStatus::Done;
        }
        SkipReasonCode::SidecarInspectionFailed => {
            rt.outcome = Some(ItemOutcome::Skipped {
                reason: skipped.reason.clone(),
            });
            counts.skipped += 1;
            rt.stage_status = StageStatus::Done;
        }
        SkipReasonCode::MissingAtExecution => {
            rt.outcome = Some(ItemOutcome::Skipped {
                reason: skipped.reason.clone(),
            });
            counts.skipped += 1;
            rt.stage_status = StageStatus::Done;
        }
        _ => {
            rt.outcome = Some(ItemOutcome::Skipped {
                reason: skipped.reason.clone(),
            });
            counts.skipped += 1;
            rt.stage_status = StageStatus::Done;
        }
    }
}

/// نگاشت skipهای runtime (بین پلن و اجرا).
fn map_runtime_skip(rt: &mut ItemRuntime, skipped: &SkippedDownload, counts: &mut PipelineCounts) {
    rt.stage = PipelineStage::Downloading;
    match skipped.code {
        SkipReasonCode::SidecarAppearedAtExecution => {
            // sidecar معتبر ظاهر شد → به SelectingSyncInput می‌رود، نه skip نهایی
            rt.sidecar_valid = skipped
                .valid_sidecar_paths
                .iter()
                .map(PathBuf::from)
                .collect();
            rt.stage_status = StageStatus::Done;
        }
        SkipReasonCode::SidecarConflict => {
            rt.outcome = Some(ItemOutcome::Skipped {
                reason: skipped.reason.clone(),
            });
            rt.artifacts.sidecar_conflicts = skipped.sidecar_conflicts.clone();
            counts.skipped += 1;
            rt.stage_status = StageStatus::Done;
        }
        SkipReasonCode::MissingAtExecution => {
            rt.outcome = Some(ItemOutcome::Skipped {
                reason: skipped.reason.clone(),
            });
            counts.skipped += 1;
            rt.stage_status = StageStatus::Done;
        }
        _ => {
            rt.outcome = Some(ItemOutcome::Skipped {
                reason: skipped.reason.clone(),
            });
            counts.skipped += 1;
            rt.stage_status = StageStatus::Done;
        }
    }
}

/// گزینه‌های Track متنی — fa_only برای انتخاب استخراج، غیر آن برای review.
fn text_track_options(entry: &VideoEntry, fa_only: bool) -> Vec<DecisionOptionPayload> {
    entry
        .analysis
        .as_ref()
        .map(|analysis| {
            analysis
                .streams
                .iter()
                .filter(|stream| stream.kind == SubtitleKind::Text)
                .filter(|stream| !fa_only || (stream.persian_candidate || stream.persian_confirmed))
                .map(|stream| {
                    let label = track_label(entry, stream.stream_index);
                    if fa_only {
                        DecisionOptionPayload::EmbeddedTrack {
                            stream_index: stream.stream_index,
                            label,
                        }
                    } else {
                        DecisionOptionPayload::ReviewTrack {
                            stream_index: stream.stream_index,
                            label,
                        }
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

/// تحلیل یک ویدیو در مرحلهٔ Analyzing — وضعیت/رویدادها را به‌روز می‌کند.
/// خروجی `true` یعنی تحلیل موفق بود (شمارندهٔ analyzed فقط برای همین).
fn analyze_item(
    state: &AppState,
    control: &PipelineControl,
    sink: &super::SinkStore,
    rt: &mut ItemRuntime,
    cancel: &AtomicBool,
) -> Result<bool, PipelineError> {
    rt.stage = PipelineStage::Analyzing;
    rt.stage_status = StageStatus::InProgress;
    control.set_current_file(Some(rt.video_file_name.clone()));
    control.set_message(format!("تحلیل زیرنویس داخلی: {}", rt.video_file_name));
    emit_item(control, sink, rt);
    super::emit_to(
        sink,
        PipelineEvent::State {
            snapshot: control.snapshot(),
        },
    );
    let ok = match crate::commands::media::run_analyze_blocking(state, &rt.video_path, cancel) {
        Ok(_) => {
            rt.stage_status = StageStatus::Done;
            true
        }
        Err(err) => {
            rt.stage_status = StageStatus::Failed {
                reason: err.clone(),
            };
            false
        }
    };
    emit_item(control, sink, rt);
    Ok(ok)
}

/// ارزیابی محتوایی یک قسمت نمونه — فقط وقتی متادیتا Track متنی بدون tag
/// فارسی نشان داده است. هر ابهام/شکست probe = `Inconclusive` (تحلیل همه).
fn probe_series_sample(
    state: &AppState,
    entry: &VideoEntry,
    cancel: &AtomicBool,
) -> Result<super::series_assessment::SampleVerdict, PipelineError> {
    use super::series_assessment::SampleVerdict;
    let indexes: Vec<(u32, bool)> = entry
        .analysis
        .as_ref()
        .map(|analysis| {
            analysis
                .streams
                .iter()
                .filter(|stream| stream.kind == SubtitleKind::Text)
                .map(|stream| {
                    (
                        stream.stream_index,
                        stream.persian_candidate || stream.persian_confirmed,
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    if indexes.is_empty() {
        return Ok(SampleVerdict::NoUsable);
    }
    match super::policy::probe_and_score_tracks(state, Path::new(&entry.path), &indexes, cancel) {
        Ok(scores) => match super::policy::decide_track(true, &scores, true) {
            super::policy::TrackDecision::Auto(_) => Ok(SampleVerdict::Usable),
            super::policy::TrackDecision::NoPersianEvidence { .. } => Ok(SampleVerdict::NoUsable),
            super::policy::TrackDecision::NeedsReview { .. }
            | super::policy::TrackDecision::Ask => Ok(SampleVerdict::Inconclusive),
        },
        Err(super::policy::ProbeError::Cancelled) => Err(PipelineError::Cancelled),
        Err(super::policy::ProbeError::Failed(_)) => Ok(SampleVerdict::Inconclusive),
    }
}

/// ایندکس‌های Track متنی با فلگ tag فارسی — ورودی probe امتیازدهی سیاست.
fn fa_text_stream_indexes(entry: &VideoEntry, fa_only: bool) -> Vec<(u32, bool)> {
    entry
        .analysis
        .as_ref()
        .map(|analysis| {
            analysis
                .streams
                .iter()
                .filter(|stream| stream.kind == SubtitleKind::Text)
                .filter(|stream| !fa_only || (stream.persian_candidate || stream.persian_confirmed))
                .map(|stream| {
                    let tagged = stream.persian_candidate || stream.persian_confirmed;
                    (stream.stream_index, tagged)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// برچسب نمایشی یک Track — همان قالب گزینه‌های تصمیم؛ رکورد تصمیم خودکار
/// هم با همین قالب گزارش می‌شود تا کاربر ببیند چه انتخابی شده.
fn track_label(entry: &VideoEntry, stream_index: u32) -> String {
    entry
        .analysis
        .as_ref()
        .and_then(|analysis| {
            analysis
                .streams
                .iter()
                .find(|stream| stream.stream_index == stream_index)
        })
        .map(|stream| {
            format!(
                "#{} {} [{}] {}",
                stream.stream_index,
                stream.codec_name,
                stream.language.clone().unwrap_or_else(|| "?".into()),
                stream.title.clone().unwrap_or_else(|| "—".into())
            )
        })
        .unwrap_or_else(|| format!("#{stream_index}"))
}

/// طول ویدیو با ffprobe — برای متریک coverage امتیازدهی sidecar؛
/// نبودِ ابزار/طول فقط fallback به شمارش cue است، نه شکست.
fn video_duration_secs(state: &AppState, video: &Path, cancel: &AtomicBool) -> Option<f64> {
    crate::commands::media::resolve_tool(state, "ffprobe")
        .ok()
        .and_then(|ffprobe| {
            crate::media::ffprobe::probe_duration(&ffprobe, video, cancel)
                .ok()
                .flatten()
        })
}

fn mark_suspicious_existing_sidecar_for_review(
    rt: &mut ItemRuntime,
    duration_seconds: Option<f64>,
    counts: &mut PipelineCounts,
) -> bool {
    if !matches!(rt.outcome, Some(ItemOutcome::AlreadySynced)) {
        return false;
    }

    let video = Path::new(&rt.video_path);
    let mut found = false;
    let mut issue = None;
    for path in &rt.sidecar_valid {
        if !crate::output_naming::is_synced_sidecar_path(video, path) {
            continue;
        }
        found = true;
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "sidecar".into());
        let extension = path
            .extension()
            .map(|extension| extension.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if extension != "srt" {
            issue = Some(format!(
                "فرمت زیرنویس سینک‌شدهٔ {name} برای بررسی زمان‌بندی پشتیبانی نمی‌شود"
            ));
            break;
        }
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) => {
                issue = Some(format!("خواندن زیرنویس سینک‌شدهٔ {name} ناموفق بود: {error}"));
                break;
            }
        };
        if let Err(reason) =
            crate::subtitle::validation::validate_synced_sidecar_duration(&bytes, duration_seconds)
        {
            issue = Some(format!("زیرنویس سینک‌شدهٔ {name} بررسی لازم دارد: {reason}"));
            break;
        }
    }
    if !found {
        issue = Some("زیرنویس سینک‌شدهٔ موجود هنگام بازبینی دوباره پیدا نشد".into());
    }
    let Some(issue) = issue else {
        return false;
    };

    let reason = format!("{issue}؛ فایل موجود حفظ شد و همگام‌سازی خودکار انجام نشد.");
    crate::logging::warn("pipeline", &reason);
    counts.already_synced = counts.already_synced.saturating_sub(1);
    counts.needs_review += 1;
    rt.outcome = Some(ItemOutcome::NeedsReview { reason });
    rt.stage_status = StageStatus::Done;
    true
}

/// آیا این آیتم برای جست‌وجوی منبع جایگزین کاندیداست؟
/// شرط ساختاری: بدون sidecar/ورودی سینک؛ شرط نتیجه: نتیجهٔ فعلی یا None است
/// یا یکی از skip/failedهای دانلودی که نتیجهٔ جایگزین می‌تواند جانشین شود.
fn provider_fallback_eligible(rt: &ItemRuntime) -> bool {
    if rt.has_sidecar || !rt.sidecar_valid.is_empty() || rt.artifacts.sync_input_path.is_some() {
        return false;
    }
    supersedeable_outcome(rt)
}

/// اقدام‌های جایگزین یک ویدیو — فقط پس از تمام‌شدن مسیر خودکار.
///
/// عمداً از `outcome` نهایی استفاده می‌کند، نه صرفِ `Skipped` یک مرحله؛
/// ویدیویی که در مرحلهٔ میانی رد شده ولی بعداً Provider/Import آن را حل
/// کرده، این‌جا هیچ اقدام جایگزینی نمی‌گیرد.
fn recovery_actions_for(rt: &ItemRuntime, allows_online_search: bool) -> Option<RecoveryActions> {
    match rt.outcome.as_ref() {
        None
        | Some(ItemOutcome::AlreadySynced)
        | Some(ItemOutcome::Synced { .. })
        | Some(ItemOutcome::SoftSubbed { .. })
        | Some(ItemOutcome::Hardsubbed)
        | Some(ItemOutcome::OutputConflict { .. })
        | Some(ItemOutcome::Cancelled) => return None,
        Some(ItemOutcome::Skipped { .. })
        | Some(ItemOutcome::Failed { .. })
        | Some(ItemOutcome::NeedsReview { .. })
        | Some(ItemOutcome::NeedsApiKey)
        | Some(ItemOutcome::KeyStoreUnavailable { .. })
        | Some(ItemOutcome::UnchangedLowQuality { .. }) => {}
    }

    let no_automatic_source = rt
        .artifacts
        .provider_search
        .as_ref()
        .is_some_and(|artifact| artifact.reason.contains("هیچ منبع خودکاری"));
    let ambiguous_import = rt
        .artifacts
        .imported_subtitle
        .as_ref()
        .is_some_and(|imported| {
            imported.status == crate::pipeline::types::ImportedSubtitleStatus::Ambiguous
        });

    let message = if !allows_online_search {
        "زیرنویس محلی پیدا نشد؛ می‌توانید فایل زیرنویس را اضافه کنید."
    } else if ambiguous_import {
        "زیرنویس واردشده به‌طور قطعی به این قسمت نسبت داده نشد؛ می‌توانید زیرنویس دیگری اضافه کنید یا در اینترنت جست‌وجو کنید."
    } else if no_automatic_source {
        "منبع خودکار فعالی برای جست‌وجوی آنلاین وجود ندارد؛ می‌توانید در اینترنت جست‌وجو کنید یا زیرنویس فارسی اضافه کنید."
    } else {
        match rt.outcome.as_ref() {
            Some(ItemOutcome::NeedsReview { .. }) => {
                "نتیجهٔ خودکار برای این ویدیو قطعی نبود؛ می‌توانید در اینترنت جست‌وجو کنید یا زیرنویس فارسی اضافه کنید."
            }
            Some(ItemOutcome::UnchangedLowQuality { .. }) => {
                "کیفیت زیرنویس موجود کافی نبود؛ می‌توانید زیرنویس دیگری اضافه کنید یا در اینترنت جست‌وجو کنید."
            }
            Some(ItemOutcome::NeedsApiKey) | Some(ItemOutcome::KeyStoreUnavailable { .. }) => {
                "جست‌وجوی خودکار کامل انجام نشد؛ می‌توانید در اینترنت جست‌وجو کنید یا زیرنویس فارسی اضافه کنید."
            }
            Some(ItemOutcome::Failed { .. }) => {
                "پردازش خودکار برای این ویدیو کامل نشد؛ می‌توانید در اینترنت جست‌وجو کنید یا زیرنویس فارسی اضافه کنید."
            }
            _ => {
                "زیرنویس فارسی قابل‌استفاده‌ای برای این ویدیو پیدا نشد؛ می‌توانید در اینترنت جست‌وجو کنید یا زیرنویس اضافه کنید."
            }
        }
    };

    Some(RecoveryActions {
        internet_search: allows_online_search,
        import_subtitle: true,
        message: message.to_string(),
    })
}

/// شمارهٔ قسمت برای ترتیب نمونه‌گیری گروه هاردساب — از Scanner یا نام فایل.
fn episode_order_key(rt: &ItemRuntime) -> u32 {
    if let Some(episode) = rt.episode {
        return episode;
    }
    let Some(stem) = Path::new(&rt.video_file_name)
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
    else {
        return u32::MAX;
    };
    match crate::scanner::naming::parse_episode_identity(&stem) {
        Some(crate::scanner::naming::EpisodeIdentity::Single { episode, .. }) => episode,
        Some(crate::scanner::naming::EpisodeIdentity::Range { episode_start, .. }) => episode_start,
        Some(crate::scanner::naming::EpisodeIdentity::Sequence { episodes, .. }) => {
            episodes.first().copied().unwrap_or(u32::MAX)
        }
        None => u32::MAX,
    }
}

/// آیا زیرنویس تطبیق‌یافته (کاربر یا ZIP محلی) ورودی سینک این آیتم است؟
fn has_matched_import(rt: &ItemRuntime) -> bool {
    rt.artifacts
        .imported_subtitle
        .as_ref()
        .is_some_and(|item| item.status == crate::pipeline::types::ImportedSubtitleStatus::Matched)
}

/// کاندیدای کشف بین‌فایلی — ویدیویی که از فایل خودش هیچ منبع زیرنویس
/// قابل‌استفاده نگرفته و هیچ نتیجهٔ نهایی‌ای ندارد. نام فایل/گروه رلیز
/// به‌تنهایی شاهد هاردساب نیست و در این تصمیم استفاده نمی‌شود.
fn discovery_eligible(rt: &ItemRuntime) -> bool {
    !(rt.outcome.is_some()
        || rt.has_sidecar
        || !rt.sidecar_valid.is_empty()
        || rt.inspection_failed
        || rt.artifacts.sync_input_path.is_some())
}

/// نتیجه‌هایی که دانلود موفق از Provider جایگزین می‌تواند صادقانه جانشین‌شان شود.
fn supersedeable_outcome(rt: &ItemRuntime) -> bool {
    match &rt.outcome {
        None => true,
        Some(ItemOutcome::Skipped { reason }) => {
            reason.contains("یافت نشد")
                || reason.contains("منطبقی")
                || reason.contains("کاندیداهای آرشیو")
                || reason.starts_with("ابزار SubSource")
        }
        // هر شکست در زنجیرهٔ دانلود/آرشیو قابل جانشینی توسط Provider جایگزین است
        Some(ItemOutcome::Failed { .. }) => true,
        _ => false,
    }
}

/// شمارندهٔ نتیجهٔ قبلی را آزاد می‌کند تا جانشینی، آمار نهایی را دوبار نشمارد.
fn release_superseded_count(rt: &ItemRuntime, counts: &mut PipelineCounts) {
    match &rt.outcome {
        Some(ItemOutcome::Failed { .. }) => {
            counts.failed = counts.failed.saturating_sub(1);
        }
        Some(ItemOutcome::Skipped { .. }) => {
            counts.skipped = counts.skipped.saturating_sub(1);
        }
        Some(ItemOutcome::NeedsReview { .. }) => {
            counts.needs_review = counts.needs_review.saturating_sub(1);
        }
        _ => {}
    }
}

/// راهنمای کوتاه و قابل‌اقدام پایان جست‌وجوی آنلاین — یک‌بار برای کل run.
/// فقط وقتی هیچ آیتمی زیرنویس قابل‌استفاده ندارد؛ شبکه از نبود کلید و
/// شکست احراز هویت از «نتیجه‌ای پیدا نشد» جدا می‌شود.
fn compute_search_hint(
    items: &[ItemRuntime],
    config: &ProviderSearchIo<'_>,
    run_warnings: &[String],
) -> Option<crate::pipeline::types::SearchHint> {
    use crate::pipeline::types::{SearchHint, SearchHintKind};
    use crate::providers::ProviderErrorKind as K;

    let any_subtitle = items.iter().any(|rt| {
        rt.has_sidecar
            || rt.artifacts.sync_input_path.is_some()
            || !rt.sidecar_valid.is_empty()
            || rt
                .artifacts
                .provider_search
                .as_ref()
                .is_some_and(|artifact| artifact.chosen_provider.is_some())
            || rt.outcome.as_ref().is_some_and(|outcome| {
                matches!(
                    outcome,
                    ItemOutcome::Synced { .. }
                        | ItemOutcome::SoftSubbed { .. }
                        | ItemOutcome::AlreadySynced
                        | ItemOutcome::Hardsubbed
                )
            })
    });
    if any_subtitle {
        return None;
    }

    let reports: Vec<&crate::providers::ProviderReport> = items
        .iter()
        .filter_map(|rt| rt.artifacts.provider_search.as_ref())
        .flat_map(|artifact| artifact.reports.iter())
        .collect();
    if reports.is_empty() {
        return None;
    }

    // بدون هیچ کلید، هیچ Provider خودکاری در چرخه نیست؛ پیام «نتیجه پیدا نشد»
    // یا «کلید نامعتبر» این واقعیت را پنهان می‌کند. جایگزین‌های دستی کنار
    // همان ویدیو نمایش داده می‌شوند و این راهنما فقط وضعیت را صادقانه می‌گوید.
    let any_automatic_source = !config.os_api_key.trim().is_empty()
        || config
            .subdl_api_key
            .as_deref()
            .is_some_and(|key| !key.trim().is_empty());
    if !any_automatic_source {
        return Some(SearchHint {
            kind: SearchHintKind::NoAutomaticSource,
            message: String::from(
                "منبع خودکار فعالی برای جست‌وجوی آنلاین وجود ندارد؛ از گزینه‌های جایگزین کنار همان ویدیو استفاده کنید.",
            ),
            open_settings: false,
        });
    }

    // خطای SubSource در S5 به‌صورت warning ثبت می‌شود و ممکن است در outcome
    // نهایی آیتم باقی نماند؛ برای تشخیص درست «کلید نامعتبر» آن را هم می‌خوانیم.
    let subsource_auth = run_warnings.iter().any(|warning| {
        warning.contains("SubSource")
            && (warning.contains("401")
                || warning.contains("احراز هویت")
                || warning.contains("کلید API"))
    });
    let subsource_network = run_warnings.iter().any(|warning| {
        warning.contains("SubSource")
            && (warning.contains("شبکه") || warning.to_lowercase().contains("dns"))
    });
    let auth = subsource_auth
        || reports
            .iter()
            .any(|r| r.error_kind == Some(K::AuthenticationRequired));
    let network = subsource_network || reports.iter().any(|r| r.error_kind == Some(K::Network));
    let rate = reports.iter().any(|r| r.error_kind == Some(K::RateLimited));
    let any_ok = reports.iter().any(|r| r.error.is_none());
    let keys_missing = config.os_api_key.trim().is_empty()
        || config
            .subdl_api_key
            .as_deref()
            .map(|k| k.trim().is_empty())
            .unwrap_or(true);

    let (kind, message, open_settings) = if auth && network {
        (
            SearchHintKind::Authentication,
            "کلید API یک منبع معتبر نیست و دسترسی شبکه به منبع دیگر برقرار نشد. کلید را در تنظیمات بررسی کنید و اتصال اینترنت را هم ببینید.",
            true,
        )
    } else if auth {
        (
            SearchHintKind::Authentication,
            "کلید API یک منبع معتبر نیست یا منقضی شده است. برای ادامهٔ جست‌وجو، کلید را در تنظیمات بررسی کنید.",
            true,
        )
    } else if network && !any_ok {
        (
            SearchHintKind::Network,
            "دسترسی به منابع آنلاین برقرار نشد (شبکه یا DNS). افزودن کلید API این مشکل را حل نمی‌کند؛ اتصال اینترنت را بررسی کنید.",
            false,
        )
    } else if keys_missing {
        (
            SearchHintKind::NeedsApiKey,
            "زیرنویس مناسبی پیدا نشد. برای افزایش منابع جست‌وجو، می‌توانید در تنظیمات کلید API اضافه کنید.",
            true,
        )
    } else if rate {
        (
            SearchHintKind::RateLimited,
            "منابع آنلاین موقتاً محدودیت درخواست دارند؛ کمی بعد دوباره تلاش کنید.",
            false,
        )
    } else {
        (
            SearchHintKind::NoResults,
            "زیرنویس مناسبی در منابع آنلاین پیدا نشد.",
            false,
        )
    };
    Some(SearchHint {
        kind,
        message: message.into(),
        open_settings,
    })
}

/// گزارش SubSource از آنچه تا اینجا رخ داده — برای شفافیت هر دو منبع در UI.
fn subsource_report_for(rt: &ItemRuntime) -> crate::providers::ProviderReport {
    let (count, error) = match &rt.outcome {
        None => (0, None),
        Some(ItemOutcome::Skipped { reason }) => (0, Some(reason.clone())),
        Some(ItemOutcome::Failed { reason })
            if reason.contains("دانلود ناموفق") || reason.contains("احراز هویت") =>
        {
            (0, Some(reason.clone()))
        }
        _ => (0, Some(String::from("جریان SubSource کامل نشده بود"))),
    };
    let error_kind = error.as_deref().and_then(classify_provider_error_text);
    crate::providers::ProviderReport {
        provider: "subsource".into(),
        results_count: count,
        error,
        error_kind,
    }
}

/// تشخیص نوع شکست از متن گزارش — فقط برای گزارش‌هایی که kind ساختاریافته
/// ندارند (مثل خروجی CLI SubSource).
fn classify_provider_error_text(text: &str) -> Option<crate::providers::ProviderErrorKind> {
    use crate::providers::ProviderErrorKind as K;
    let lower = text.to_lowercase();
    if text.contains("401")
        || text.contains("403")
        || text.contains("احراز هویت")
        || text.contains("کلید API")
    {
        Some(K::AuthenticationRequired)
    } else if text.contains("429") || text.contains("محدودیت درخواست") {
        Some(K::RateLimited)
    } else if lower.contains("dns")
        || text.contains("شبکه")
        || text.contains("اتصال")
        || text.contains("resolve dns")
    {
        Some(K::Network)
    } else {
        None
    }
}

/// دانلود بهترین نتیجهٔ confident + اعتبارسنجی + جانمایی امن.
/// سقف تلاش: حداکثر ۲ کاندیدا — بدون حلقهٔ retry بی‌نهایت.
/// خروجی: (مسیر جانمایی‌شده، ()); پیام خطا در Err.
fn provider_download_and_place(
    video: &Path,
    candidates: &[&crate::providers::ScoredResult],
    os_api_key: &str,
    subdl_api_key: Option<&str>,
    fetch: crate::providers::HttpFetchKind<'_>,
) -> Result<(PathBuf, ()), String> {
    use crate::subtitle::validation::validate_bytes_for_extension;
    let mut last_error = String::new();
    for (attempt, candidate) in candidates.iter().enumerate() {
        if attempt > 0 {
            crate::logging::info(
                "pipeline",
                &format!("تلاش با کاندیدای بعدی منبع جایگزین ({attempt})"),
            );
        }
        let result = &candidate.result;

        // ۱) دانلود بایت‌ها با dispatch منبع — هر منبع hint خودش را می‌داند
        let download = (|| -> Result<(Vec<u8>, String), String> {
            match result.provider.as_str() {
                "opensubtitles" => {
                    let link = crate::providers::opensubtitles::fetch_download_link(
                        fetch,
                        os_api_key,
                        result
                            .result_id
                            .parse::<u64>()
                            .map_err(|_| String::from("file_id نامعتبر از منبع"))?,
                    )
                    .map_err(|e| e.message)?;
                    let bytes =
                        crate::providers::opensubtitles::download_bytes(fetch, os_api_key, &link)
                            .map_err(|e| e.message)?;
                    Ok((bytes, link))
                }
                "podnapisi" => {
                    let bytes =
                        crate::providers::podnapisi::download_bytes(fetch, &result.result_id)
                            .map_err(|e| e.message)?;
                    Ok((bytes, String::from("podnapisi-zip")))
                }
                "subdl" => {
                    // کلید دانلود SubDL: فقط با کلید فعال؛ مسیر از result_id می‌آید
                    if subdl_api_key.is_none_or(|k| k.trim().is_empty()) {
                        return Err(String::from("کلید SubDL تنظیم نشده است."));
                    }
                    let bytes = crate::providers::subdl::download_bytes(fetch, &result.result_id)
                        .map_err(|e| e.message)?;
                    Ok((bytes, String::from("subdl")))
                }
                other => Err(format!(
                    "منبع «{other}» دانلود ندارد — در این نسخه پشتیبانی نمی‌شود"
                )),
            }
        })();
        let (bytes, _link) = match download {
            Ok(ok) => ok,
            Err(err) => {
                last_error = format!("دانلود از {} ناموفق بود: {err}", result.provider);
                continue;
            }
        };

        // ۲) استخراج محتوا — srt مستقیم یا ZIP در حافظه (بدون نوشتن دیسک)
        let content: (Vec<u8>, String) = if bytes.starts_with(&[0x50, 0x4B]) {
            match pick_zip_member(&bytes) {
                Ok(ok) => ok,
                Err(err) => {
                    last_error = format!("استخراج ZIP منبع جایگزین: {err}");
                    continue;
                }
            }
        } else {
            (bytes.clone(), String::from("srt"))
        };
        let (content_bytes, ext) = content;

        // ۳) اعتبارسنجی — همان validator فعلی + فارسی
        let validation = validate_bytes_for_extension(&content_bytes, &ext);
        if !validation.valid || !validation.has_persian {
            last_error = format!(
                "محتوای دانلودشده زیرنویس فارسی معتبر نبود — دور ریخته شد ({})",
                validation.error.unwrap_or_else(|| String::from("نامشخص"))
            );
            continue;
        }

        // ۴) جانمایی امن — temp + rename، مقصد موجود = شکست این کاندیدا
        let dest = video.parent().unwrap_or(Path::new(".")).join(format!(
            "{}.fa.{}",
            video.file_stem().unwrap_or_default().to_string_lossy(),
            ext
        ));
        if dest.exists() {
            last_error = format!(
                "مقصد «{}» از قبل موجود است — بازنویسی ممنوع",
                dest.display()
            );
            continue;
        }
        let tmp = video.parent().unwrap_or(Path::new(".")).join(format!(
            "{}.fa.provider-{}.{}",
            video.file_stem().unwrap_or_default().to_string_lossy(),
            crate::subtitle::extraction::unique_probe_token(),
            ext
        ));
        if let Err(e) = std::fs::write(&tmp, &content_bytes) {
            let _ = std::fs::remove_file(&tmp);
            last_error = format!("نوشتن موقت Provider: {e}");
            continue;
        }
        if let Err(e) = std::fs::rename(&tmp, &dest) {
            let _ = std::fs::remove_file(&tmp);
            last_error = format!("جانمایی زیرنویس Provider: {e}");
            continue;
        }
        return Ok((dest, ()));
    }
    Err(last_error)
}

/// انتخاب بهترین عضو ZIP در حافظه — مسیر امن، زیرنویس فارسی معتبر، بزرگ‌تر
/// بهتر؛ هیچ عضوی روی دیسک استخراج نمی‌شود (path traversal بی‌اثر).
fn pick_zip_member(bytes: &[u8]) -> Result<(Vec<u8>, String), String> {
    use std::io::Read;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|e| format!("ZIP نامعتبر: {e}"))?;
    let mut best: Option<(Vec<u8>, String)> = None;
    for i in 0..archive.len() {
        let mut file = archive
            .by_index(i)
            .map_err(|e| format!("خواندن عضو ZIP: {e}"))?;
        if file.is_dir() {
            continue;
        }
        let name = file.name().to_string();
        // مسیر امن: بدون ریشه/تراورسال — هرچند خروجی فقط در حافظه است
        if name.starts_with('/') || name.contains("..") {
            continue;
        }
        let ext = name
            .rsplit('.')
            .next()
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if !matches!(ext.as_str(), "srt" | "vtt" | "ass" | "ssa") {
            continue;
        }
        if file.size() > crate::archive::types::MAX_SUBTITLE_BYTES {
            continue;
        }
        let mut content = Vec::new();
        if file.read_to_end(&mut content).is_err() {
            continue;
        }
        // نرمال‌سازی cp1256 دانلودی — همان مسیر فایل‌های دانلودی موجود
        let content = crate::subtitle::encoding::convert_windows1256_if_needed(&content)
            .map(|text| text.into_bytes())
            .unwrap_or(content);
        let validation = crate::subtitle::validation::validate_bytes_for_extension(&content, &ext);
        if !validation.valid || !validation.has_persian {
            continue;
        }
        if best
            .as_ref()
            .map(|(_, existing)| content.len() > existing.len())
            .unwrap_or(true)
        {
            best = Some((content, ext));
        }
    }
    best.ok_or_else(|| String::from("هیچ عضو زیرنویس فارسی معتبری در ZIP نبود"))
}

/// ثبت تصمیم + انتظار — با به‌روزرسانی وضعیت آیتم و رویدادها.
fn register_and_wait(
    control: &PipelineControl,
    sink: &super::SinkStore,
    rt: &mut ItemRuntime,
    kind: DecisionKind,
    video_path: &str,
    video_file_name: &str,
    payloads: Vec<DecisionOptionPayload>,
) -> Result<DecisionOptionPayload, PipelineError> {
    let decision_id = format!("dec-{}-{}", next_decision_id(), control.run_id());
    let decision = control.register_decision(
        decision_id.clone(),
        kind,
        video_path,
        video_file_name,
        payloads,
    );
    rt.stage_status = StageStatus::NeedsDecision {
        decision_id: decision.decision_id.clone(),
    };
    emit_item(control, sink, rt);
    super::emit_to(
        sink,
        PipelineEvent::State {
            snapshot: control.snapshot(),
        },
    );
    match control.wait_for_decision(&decision.decision_id) {
        WaitExit::Resolved(payload) => {
            control.clear_pending_decision(&decision.decision_id);
            Ok(payload)
        }
        WaitExit::Cancelled => Err(PipelineError::Cancelled),
    }
}

fn next_decision_id() -> u64 {
    use std::sync::atomic::AtomicU64;
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    COUNTER.fetch_add(1, Ordering::Relaxed)
}

#[cfg(test)]
mod engine_tests;
