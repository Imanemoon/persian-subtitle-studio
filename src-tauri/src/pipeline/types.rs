//! انواع عمومی Pipeline — قرارداد بک‌اند/فرانت‌اند (همه camelCase).
//!
//! تفکیک مفاهیم:
//! - `PipelineStage`: الان کدام مرحله است.
//! - `StageStatus`: وضعیت همین مرحله برای یک ویدیو (اطلاعاتی؛ نهایی نیست).
//! - `ItemOutcome`: وضعیت پایانی ویدیو (فقط یک‌بار ست می‌شود و `completed` را می‌سازد).
//! - `ItemArtifacts`: مسیرها/داده‌های قابل گزارش بدون parse رشته.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::models::VideoEntry;
use crate::subsource::plan::SidecarConflict;

/// ورودی pipeline — v1 فقط انتخاب دقیق فایل‌ها (هرگز والد اسکن نمی‌شود).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PipelineInput {
    Files {
        paths: Vec<String>,
        /// ویدیوهای زمینه (مثلاً هم‌پوشه‌های Watch Folder) که فقط برای کشف
        /// بین‌فایلی در library حاضرند و خودشان پردازش نمی‌شوند.
        #[serde(default)]
        context_paths: Vec<String>,
        /// زیرنویس‌های ارائه‌شده توسط کاربر — فایل، پوشه یا ZIP. این مسیرها
        /// فقط خوانده می‌شوند و کپی امن در workspace موقت ساخته می‌شود.
        #[serde(default, rename = "userSubtitles")]
        user_subtitles: Vec<String>,
    },
}

/// مراحل pipeline — barrier: هر مرحله تا همهٔ ویدیوها resolved نشوند جلوتر نمی‌رود.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PipelineStage {
    Validating,
    Scanning,
    EvaluatingExisting,
    Analyzing,
    /// تشخیص آفلاین زیرنویس فارسیِ حک‌شده در تصویر — پیش از استخراج/دانلود/
    /// جست‌وجو/سینک و مستقل از وجود sidecar، Track داخلی یا خروجی قبلی.
    DetectingHardsub,
    Extracting,
    Downloading,
    PlanningArchives,
    ExtractingArchives,
    /// جست‌وجوی Provider جایگزین برای ویدیوهای بی‌زیرنویس (فاز ۴)
    ProviderSearch,
    SelectingSyncInput,
    Syncing,
    Finalizing,
    Done,
}

/// وضعیت مرحلهٔ جاری برای یک ویدیو — اطلاعاتی؛ نهایی نیست.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "kind"
)]
pub enum StageStatus {
    Pending,
    InProgress,
    /// این مرحله برای این ویدیو با دلیل پرش شد (اطلاعاتی — نتیجه نهایی نیست)
    Skipped {
        reason: String,
    },
    /// شکست این مرحله برای این ویدیو (بقیهٔ مراحل ممکن است ادامه یابد)
    Failed {
        reason: String,
    },
    /// ویدیو منتظر تصمیم کاربر است (decision_id مات backend-owned)
    NeedsDecision {
        decision_id: String,
    },
    Done,
}

/// وضعیت پایانی یک ویدیو — فقط یک‌بار ست می‌شود و `completed` می‌سازد.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "kind"
)]
pub enum ItemOutcome {
    /// زیرنویس سینک‌شدهٔ معتبر از قبل موجود است (بازبینی تازهٔ فایل‌سیستم)
    AlreadySynced,
    /// فایل مقصد/کناری نامعتبر موجود است — حفظ شده؛ مسیرش گزارش می‌شود
    OutputConflict {
        preserved_path: String,
    },
    /// سینک موفق و جانمایی شد
    Synced {
        output_path: String,
    },
    /// زیرنویس سینک‌شده با موفقیت داخل خود ویدیو قرار گرفت.
    SoftSubbed {
        video_path: String,
    },
    /// زیرنویس فارسی داخل تصویر حک شده است (قرارداد نام‌گذاری گروه‌های رلیز
    /// مثل Film2Media) — دانلود خودکار بی‌معناست؛ کاربر می‌تواند پس از اجرا
    /// از اقدام «افزودن زیرنویس چسبیده» دانلود یا فایل محلی را هم‌نام ویدیو بگذارد.
    Hardsubbed,
    /// کیفیت هم‌ترازی پایین بود — ورودی دست‌نخورده ماند؛ `reason` خلاصهٔ
    /// انسانی تلاش‌هاست (کدام استراتژی‌ها، چه آفست‌هایی رد شدند)
    UnchangedLowQuality {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    /// سیاست خودکار (حالت Auto) نتوانست با اطمینان کافی تصمیم بگیرد —
    /// ورودی دست‌نخورده ماند؛ `reason` می‌گوید دقیقاً چه چیزی نامطمئن بود.
    /// هرگز حدسِ کم‌اطمینان به‌جای این وضعیت نمی‌نشیند.
    NeedsReview {
        reason: String,
    },
    /// برای دانلود به API key نیاز دارد (فقط ویدیوهای واقعاً نیازمند دانلود)
    NeedsApiKey,
    /// مخزن کلید (Credential Manager) خطا داد — جدا از «کلید نیست»
    KeyStoreUnavailable {
        reason: String,
    },
    Skipped {
        reason: String,
    },
    Failed {
        reason: String,
    },
    Cancelled,
}

/// مسیرها/داده‌های قابل گزارش هر ویدیو — بدون هیچ parse رشته‌ای.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemArtifacts {
    /// ورودی سینک انتخاب/رزروشده (از بازبینی تازه یا استخراج/جانمایی موفق)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync_input_path: Option<String>,
    /// زیرنویس سینک‌شدهٔ جانمایی‌شده
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placed_path: Option<String>,
    /// فایل تعارض حفظ‌شده (دست‌نخورده)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflict_path: Option<String>,
    /// کاندیدای موقت سینک داخل workspace (در تعارض حفظ می‌ماند)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync_candidate_path: Option<String>,
    /// ریشه‌های staging دانلود — برای بازیابی دستی
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub staged_paths: Vec<String>,
    /// مسیرهای sidecar فارسی معتبر (چندتایی → تصمیم کاربر در آینده)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub valid_sidecar_paths: Vec<String>,
    /// تعارض‌های sidecar حفظ‌شده
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sidecar_conflicts: Vec<SidecarConflict>,
    /// آفست گزارش‌شدهٔ سینک
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset_seconds: Option<f64>,
    /// روش سینکِ برنده (مرجع صوتی/مرجع کامل/نمونه‌برداری) — شفافیت حلقهٔ
    /// تنظیم دوباره: کاربر ببیند هر تلاش با چه روشی سینک شده
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync_strategy: Option<String>,
    /// انتخاب آرشیو (از Ready پلن یا resolve تصمیم کاربر) برای مرحلهٔ اجرا
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_selection: Option<PreSelectionArtifact>,
    /// تصمیم خودکار سیاست در حالت Auto — چه انتخابی و با چه دلایلی (شفافیت کامل)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_decision: Option<AutoDecisionRecord>,
    /// نتیجهٔ جست‌وجوی چندمنبعهٔ جایگزین — گزارش هر Provider + انتخاب و دلیل
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_search: Option<ProviderSearchArtifact>,
    /// رکورد همهٔ تلاش‌های سینک — هر استراتژی با وضعیت و آفستش (شفافیت حلقهٔ سینک)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sync_attempts: Vec<crate::sync::SyncAttemptRecord>,
    /// منشأ تشخیص هاردساب: `ocr` = تأیید مستقل همین ویدیو، `group` = تصمیم
    /// معتبر سطح گروه بر اساس نمونه‌های مثبت همان گروه. برای شفافیت داخلی و
    /// جلوگیری از ادعای OCR مستقل برای آیتم گروهی.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hardsub_provenance: Option<String>,
    /// نتیجهٔ تطبیق زیرنویس ارائه‌شده توسط کاربر — تأیید یا ابهام.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported_subtitle: Option<ImportedSubtitleArtifact>,
    /// اقدام‌های جایگزین این ویدیو — فقط وقتی زیرنویس قابل‌استفاده‌ای
    /// از Track داخلی یا منابع آنلاین به دست نیامده باشد.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery: Option<RecoveryActions>,
}

/// وضعیت تطبیق زیرنویس واردشده.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ImportedSubtitleStatus {
    Matched,
    Ambiguous,
}

/// نتیجهٔ تطبیق یک زیرنویس واردشده برای نمایش در UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedSubtitleArtifact {
    pub status: ImportedSubtitleStatus,
    /// مسیر/برچسب منبع (بدون محتوای حساس)
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// اقدام‌های جایگزین یک ویدیو پس از ناکامی مسیر خودکار.
///
/// این ساختار فقط در پایان run و پس از جست‌وجوی آنلاین پر می‌شود؛ UI از آن
/// برای نمایش «جست‌وجو در اینترنت» و «افزودن زیرنویس» کنار همان ویدیو
/// استفاده می‌کند. پیام کوتاه و غیرفنی است و جزئیات Provider را افشا نمی‌کند.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryActions {
    pub internet_search: bool,
    pub import_subtitle: bool,
    /// پیام کوتاه فارسی برای توضیح اینکه چرا اقدام جایگزین لازم است.
    pub message: String,
}

/// گزارش جست‌وجوی چندمنبعهٔ یک ویدیو — شفافیت کامل منابع و دلیل انتخاب.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderSearchArtifact {
    /// وضعیت هر Provider — تعداد نتایج یا دلیل خطا
    pub reports: Vec<crate::providers::ProviderReport>,
    /// منبع نتیجهٔ انتخاب‌شده — None = انتخابی نبود
    pub chosen_provider: Option<String>,
    pub chosen_release: Option<String>,
    pub chosen_score: Option<f64>,
    /// تعداد کل نتایج نرمال‌شده
    pub result_count: usize,
    /// دلیل نهایی به فارسی — چرا انتخاب شد / چرا نشد
    pub reason: String,
}

/// نوع راهنمای پایان جست‌وجوی آنلاین — برای پیام کوتاه و قابل‌اقدام.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SearchHintKind {
    /// منابع پاسخ دادند ولی نتیجهٔ مطمئنی نبود.
    NoResults,
    /// هیچ منبع خودکار فعالی برای جست‌وجو وجود ندارد (نه خطای شبکه/نتیجه).
    NoAutomaticSource,
    /// منابع کلیددار پیکربندی نشده‌اند و افزودن کلید می‌تواند پوشش را زیاد کند.
    NeedsApiKey,
    /// کلید تنظیم‌شده معتبر نیست/منقضی شده است.
    Authentication,
    /// دسترسی شبکه/DNS به منابع برقرار نشد — افزودن کلید این را حل نمی‌کند.
    Network,
    /// منابع موقتاً محدودیت درخواست دارند.
    RateLimited,
}

/// راهنمای یک‌بارهٔ پایان جست‌وجو — نه برای هر قسمت، فقط برای کل run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHint {
    pub kind: SearchHintKind,
    /// پیام کوتاه فارسی و غیرفنی.
    pub message: String,
    /// آیا دکمهٔ «تنظیمات» (بخش کلیدهای API) باید نمایش داده شود؟
    pub open_settings: bool,
}

/// رکورد یک تصمیم خودکار سیاست — برای UI و گزارش batch؛ هیچ secretای ندارد.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoDecisionRecord {
    pub kind: DecisionKind,
    /// برچسب انتخاب (Track label / مسیر sidecar / عضو آرشیو)
    pub chosen: String,
    /// دلایل انسانی قابل‌نمایش — چرا این کاندیدا
    pub reasons: Vec<String>,
}

/// انتخاب آرشیو نهایی هر ویدیو — از پلن Ready یا تصمیم کاربر.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreSelectionArtifact {
    pub archive_file_name: String,
    pub member_path: String,
}

/// snapshot یک ویدیو در pipeline — stage/status/outcome جداست.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PipelineItemSnapshot {
    pub video_path: String,
    pub video_file_name: String,
    pub stage: PipelineStage,
    pub stage_status: StageStatus,
    /// آیا نتیجهٔ نهایی همین آیتم از دید بک‌اند قطعی شده است؟ نتیجهٔ میان‌مرحله‌ای
    /// سینک (پیش از جانمایی/SoftSub) عمداً false است تا پخش زودهنگام فایل را قفل نکند.
    #[serde(default)]
    pub finalized: bool,
    pub outcome: Option<ItemOutcome>,
    #[serde(flatten)]
    pub artifacts: ItemArtifacts,
}

/// وضعیت کلی run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PipelineStatus {
    Running,
    AwaitingDecision,
    Completed,
    Cancelled,
    Failed,
}

/// شمارنده‌های واقعی — هیچ درصد ساختگی.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PipelineCounts {
    pub analyzed: u64,
    pub extracted: u64,
    pub downloaded: u64,
    pub archives_placed: u64,
    pub synced: u64,
    pub softsubbed: u64,
    pub hardsubbed: u64,
    pub unchanged_low_quality: u64,
    /// مواردی که سیاست خودکار تصمیم‌نگرفت — نیازمند بررسی کاربر
    pub needs_review: u64,
    /// زیرنویس از Provider جایگزین دانلود و جانمایی شد
    pub provider_downloaded: u64,
    pub already_synced: u64,
    pub conflicts: u64,
    pub needs_api_key: u64,
    pub key_store_unavailable: u64,
    pub skipped: u64,
    pub failed: u64,
    pub decisions_pending: u64,
}

/// snapshot کامل run — برای `get_pipeline_state` و رویداد `pipeline:state`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PipelineSnapshot {
    /// شمارهٔ یکنوای snapshot — فرانت رویدادهای قدیمی‌تر را دور می‌ریزد.
    #[serde(default)]
    pub seq: u64,
    pub run_id: String,
    pub stage: PipelineStage,
    pub status: PipelineStatus,
    pub total: usize,
    pub completed: usize,
    /// تعداد آیتم‌هایی که همین حالا در حال پردازش‌اند (مثلاً workerهای سینک).
    #[serde(default)]
    pub active: usize,
    /// درخواست توقف ثبت شده و worker هنوز به وضعیت پایانی نرسیده است.
    #[serde(default)]
    pub cancelling: bool,
    /// زمان سپری‌شده از شروع run (میلی‌ثانیه) — مبنای ETA تاریخی/کل.
    #[serde(default)]
    pub elapsed_ms: u64,
    pub current_file: Option<String>,
    pub counts: PipelineCounts,
    pub message: String,
    /// پیشرفت واقعی مرحلهٔ جاری (شمارندهٔ آیتم‌های تمام‌شدهٔ همین مرحله) —
    /// شمارش صادقانهٔ بک‌اند است؛ وقتی مرحله پیشرفت آیتمی ندارد حاضر نیست.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage_progress: Option<StageProgress>,
    /// تصمیم باز در صورت انتظار — رویداد `pipeline:decision` فقط یک‌بار منتشر
    /// می‌شود؛ بدون این فیلد، بازگشایی UI حین انتظار تصمیم نمی‌تواند دیالوگ را
    /// بازیابی کند و کاربر راهی برای پاسخ ندارد.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_decision: Option<PendingDecision>,
    /// راهنمای کوتاه پایان جست‌وجوی آنلاین — یک‌بار برای کل run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search_hint: Option<SearchHint>,
}

/// شمارندهٔ مرحلهٔ جاری — فقط از شمارش واقعی آیتم‌های تمام‌شدهٔ همان مرحله
/// ساخته می‌شود؛ هیچ تخمین یا درصد ساختگی‌ای در این مسیر وجود ندارد.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StageProgress {
    pub completed: u32,
    pub total: u32,
}

/// گزینهٔ ثبت‌شدهٔ backend-owned برای یک تصمیم — شناسه مات؛ فرانت هرگز
/// مسیر/metadata خام نمی‌فرستد و فقط همین idها را برمی‌گرداند.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisteredOption {
    pub option_id: String,
    #[serde(flatten)]
    pub payload: DecisionOptionPayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum DecisionOptionPayload {
    /// چند Track متنی فارسی کاندید — انتخاب استخراج مستقیم
    EmbeddedTrack { stream_index: u32, label: String },
    /// کاندیدای آرشیو (نام آرشیو + مسیر عضو)
    ArchiveCandidate {
        archive_file_name: String,
        member_path: String,
    },
    /// مسیر sidecar معتبر (چند کاندیدا → کاربر انتخاب می‌کند)
    SidecarPath { path: PathBuf },
    /// Track متنی مشکوک/بدون نشانه → مسیر استخراج آزمایشی برای بررسی محتوا
    ReviewTrack { stream_index: u32, label: String },
}

/// تصمیم بازِ منتشرشده به فرانت — در snapshot هم می‌آید.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingDecision {
    pub decision_id: String,
    pub kind: DecisionKind,
    pub video_path: String,
    pub video_file_name: String,
    pub options: Vec<RegisteredOption>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DecisionKind {
    EmbeddedTrack,
    ReviewTrack,
    ArchiveCandidate,
    SyncSidecar,
}

/// خلاصهٔ نهایی run — صادقانه: شمارش‌ها + موارد + مسیرهای قابل بازیابی.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PipelineSummary {
    pub run_id: String,
    pub status: PipelineStatus,
    pub cancelled: bool,
    pub counts: PipelineCounts,
    pub items: Vec<PipelineItemSnapshot>,
    /// مسیرهای انتخابی نامعتبر (ساختاریافته — از ScanOutput.issues)
    pub invalid_selections: Vec<crate::scanner::SelectionIssue>,
    /// ریشه‌های staging دانلود — بعد از restart منبع حقیقت نیستند (فقط برای بازیابی دستی)
    pub staged_paths: Vec<String>,
    pub warnings: Vec<String>,
    /// خطای مخزن کلید (جدا از «کلید تنظیم نشده») در صورت وقوع
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_store_error: Option<String>,
    /// راهنمای کوتاه پایان جست‌وجوی آنلاین — یک‌بار برای کل run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search_hint: Option<SearchHint>,
    pub duration_ms: u64,
    /// همهٔ منابع درون‌حافظه‌ای (provenance/workspace) با پایان process از بین می‌روند
    pub ephemeral: bool,
}

/// رویدادهای pipeline — mapping مستقیم به رویدادهای Tauri در command layer.
///
/// enum عمداً بدون Box است: این payloadها قرارداد سریال‌سازی هستند و رویدادها
/// کوتاه‌عمر و کم‌تعدادند؛ indirection فقط پیچیدگی و کپی اضافه می‌آورد.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "event")]
pub enum PipelineEvent {
    State { snapshot: PipelineSnapshot },
    Item { item: PipelineItemSnapshot },
    Decision { decision: PendingDecision },
    Done { summary: PipelineSummary },
    LibraryReplaced { entries: Vec<VideoEntry> },
    LibraryEntry { entry: VideoEntry },
}

/// snapshot آیتم از دید engine — نسخهٔ کامل شامل داده‌های غیر-serialize.
#[derive(Debug, Clone)]
pub(crate) struct ItemRuntime {
    pub video_path: String,
    pub video_file_name: String,
    /// هویت سریال/فصل از Scanner — فقط برای تصمیم سطح گروه هاردساب.
    pub show_name: Option<String>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub stage: PipelineStage,
    pub stage_status: StageStatus,
    pub outcome: Option<ItemOutcome>,
    pub artifacts: ItemArtifacts,
    /// نتیجهٔ بازبینی sidecar از EvaluatingExisting — مرجع مراحل بعدی
    pub sidecar_valid: Vec<PathBuf>,
    pub sidecar_conflicts: Vec<SidecarConflict>,
    /// کد skip دانلود در صورت شکست بازبینی (SidecarInspectionFailed)
    pub inspection_failed: bool,
    /// آیا استخراج/بررسی/جانمایی موفق sidecar تازه ساخته است
    pub has_sidecar: bool,
    /// stream داخلی فارسی‌ای که در SoftSub با نسخهٔ سینک‌شده جایگزین می‌شود.
    pub embedded_stream_index: Option<u32>,
    /// ورودی sync در همین اجرای pipeline ساخته شده و پس از mux موفق قابل حذف است.
    pub generated_sync_input: bool,
    /// آرشیوهای دانلودشدهٔ متناظر این ویدیو
    pub archive_sources: Vec<crate::subsource::plan::ArchiveSource>,
}

impl ItemRuntime {
    pub(crate) fn snapshot(&self) -> PipelineItemSnapshot {
        // نتیجهٔ سینک پیش از جانمایی/SoftSub فقط «میان‌مرحله‌ای» است؛ پخش در آن
        // بازه می‌تواند فایل را قفل کند و rename نهایی را بشکند. فاز Syncing
        // تنها جایی است که outcome میان‌مرحله‌ای منتشر می‌شود.
        let finalized = self.outcome.is_some() && self.stage != PipelineStage::Syncing;
        PipelineItemSnapshot {
            video_path: self.video_path.clone(),
            video_file_name: self.video_file_name.clone(),
            stage: self.stage,
            stage_status: self.stage_status.clone(),
            finalized,
            outcome: self.outcome.clone(),
            artifacts: self.artifacts.clone(),
        }
    }
}
