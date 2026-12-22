import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import type {
  AppearanceApplyResult,
  BundledFontStatus,
  EditorLoadResult,
  EditorSaveOutcome,
  EncodingConvertOutcome,
  ExtractionPlan,
  ExtractionPlanItem,
  LogEntry,
  PreviewMediaInfo,
  ScanSummary,
  Settings,
  SubtitleAppearance,
  SubtitleCue,
  SubtitleEncodingReport,
  SubtitlePreviewAss,
  SubtitleValidation,
  ToolInfo,
  ToolStatus,
  TrackReview,
  VideoEntry,
} from "../types";
import type { PipelineItemSnapshot, PipelineSnapshot } from "../types/pipeline";
import type {
  BatchSearchApplyResult,
  BatchSearchCandidate,
  BatchSearchPlan,
  BatchSearchResult,
  GroupSearchPlan,
} from "../types/batchSearch";
import type { HardsubPlan, HardsubSnapshot } from "../types/hardsub";
import type { HistoryEntry, HistoryPrecheckMatch, HistoryRetryValidation } from "../types/history";
import type { MediaIdentity, MediaPoster } from "../types/metadata";
import type { UpdateInstallState, UpdateState } from "../types/update";
import type { WatchStatus } from "../types/watch";

/** وضعیت یک ابزار در معاونت راه‌اندازی — قرینه SetupToolStatus بک‌اند. */
export interface SetupToolStatus {
  id: string;
  label: string;
  requiredForEntry: boolean;
  sizeHint: string;
  status: ToolStatus;
}

/** پیام پیشرفت نصب — رویداد setup:progress؛ اعداد از واقعیت بک‌اند. */
export interface SetupProgressPayload {
  toolId: string;
  phase: string;
  receivedBytes: number;
  totalBytes: number;
  message: string;
}

/** نتیجهٔ آماده‌سازی جست‌وجوی اینترنتی — قرینه internet_search::InternetSearchOutcome */
export interface InternetSearchOutcome {
  query: string;
  launched: boolean;
  message: string;
}

/** یک مسیر رهاشدهٔ ردشده — قرینه commands::scan::DroppedPathIssue */
export interface DroppedPathIssue {
  path: string;
  reason: string;
}

/** تفکیک مسیرهای رهاشده — قرینه commands::scan::DroppedPaths */
export interface DroppedPaths {
  videos: string[];
  folders: string[];
  rejected: DroppedPathIssue[];
}

export type SubtitleImportStatus =
  | "attached"
  | "ambiguous"
  | "noMatch"
  | "conflict"
  | "failed";

export interface SubtitleImportItem {
  videoPath: string;
  videoFileName: string;
  status: SubtitleImportStatus;
  placedPath?: string;
  sourceLabel?: string;
  candidates?: string[];
  reason?: string;
}

export interface SubtitleImportResult {
  items: SubtitleImportItem[];
  warnings?: string[];
}

export const api = {
  getLibrary: () => invoke<VideoEntry[]>("get_library"),
  getLastScan: () => invoke<ScanSummary | null>("get_last_scan"),
  isScanning: () => invoke<boolean>("is_scanning"),
  startScan: (root: string) => invoke<void>("start_scan", { root }),
  stopScan: () => invoke<boolean>("stop_scan"),
  /** تفکیک مسیرهای رهاشده در پنجره — فایل ویدیویی، پوشه و موارد ردشده */
  classifyDroppedPaths: (paths: string[]) =>
    invoke<DroppedPaths>("classify_dropped_paths", { paths }),

  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) =>
    invoke<Settings>("save_settings", { settings }),

  // ---- ظاهر زیرنویس: فونت‌های نصب‌شده، پیش‌فرض ماندگار و اعمال امن ----
  listSubtitleFonts: () => invoke<string[]>("list_subtitle_fonts"),
  saveSubtitleAppearance: (appearance: SubtitleAppearance) =>
    invoke<SubtitleAppearance>("save_subtitle_appearance", { appearance }),
  applySubtitleAppearance: (
    videoPaths: string[],
    appearance: SubtitleAppearance,
  ) =>
    invoke<AppearanceApplyResult>("apply_subtitle_appearance", {
      videoPaths,
      appearance,
    }),
  listBundledSubtitleFonts: () =>
    invoke<BundledFontStatus[]>("bundled_subtitle_fonts"),
  previewFontToken: (family: string) =>
    invoke<string | null>("preview_font_token", { family }),

  // ---- پیش‌نمایش ویدیوی داخلی: دسترسی محدود با توکن + ASS واقعی ----
  preparePreviewMedia: (videoPath: string) =>
    invoke<PreviewMediaInfo>("prepare_preview_media", { videoPath }),
  releasePreviewMedia: (token: string) =>
    invoke<boolean>("release_preview_media", { token }),
  buildSubtitlePreviewAss: (
    videoPath: string,
    subtitlePath: string | null,
    appearance: SubtitleAppearance,
  ) =>
    invoke<SubtitlePreviewAss>("build_subtitle_preview_ass", {
      videoPath,
      subtitlePath,
      appearance,
    }),

  // ---- جست‌وجوی گروهی یکجای زیرنویس (یک عبارت برای کل سریال/مجموعه) ----
  buildGroupSearchPlan: (videoPaths: string[]) =>
    invoke<GroupSearchPlan>("build_group_search_plan", { videoPaths }),
  openGroupSubtitleSearch: (videoPaths: string[], query: string) =>
    invoke<InternetSearchOutcome>("open_group_subtitle_search", {
      videoPaths,
      query,
    }),
  // ---- جست‌وجوی گروهی قدیمی Provider (برای سازگاری/آزمون‌های بک‌اند) ----
  classifySubtitleSearch: (videoPaths: string[]) =>
    invoke<BatchSearchPlan>("classify_subtitle_search", { videoPaths }),
  startBatchSubtitleSearch: (searchId: string, videoPaths: string[]) =>
    invoke<BatchSearchResult>("start_batch_subtitle_search", {
      searchId,
      videoPaths,
    }),
  cancelBatchSubtitleSearch: (searchId: string) =>
    invoke<boolean>("cancel_batch_subtitle_search", { searchId }),
  getBatchSubtitleSearch: (searchId: string) =>
    invoke<BatchSearchResult | null>("get_batch_subtitle_search", { searchId }),
  clearBatchSubtitleSearch: (searchId: string) =>
    invoke<boolean>("clear_batch_subtitle_search", { searchId }),
  applyBatchSearchCandidate: (
    videoPath: string,
    candidate: BatchSearchCandidate,
  ) =>
    invoke<BatchSearchApplyResult>("apply_batch_search_candidate", {
      videoPath,
      candidate,
    }),

  /** بازکردن صفحهٔ رسمی دریافت کلید API — URL در بک‌اند از allowlist ثابت
   * می‌آید؛ فرانت فقط شناسهٔ provider را می‌فرستد */
  openProviderApiPage: (provider: "subsource" | "opensubtitles" | "subdl") =>
    invoke<void>("open_provider_api_page", { provider }),

  // ---- فاز ۳: encoding لوکال، ویرایشگر SRT و فونت هاردساب ----
  /** انتخاب فایل فونت (ttf/otf/ttc) — مسیر برای fontsdir هاردساب */
  pickFont: () =>
    open({
      multiple: false,
      directory: false,
      filters: [
        { name: "فونت", extensions: ["ttf", "otf", "ttc"] },
      ],
    }) as Promise<string | null>,
  analyzeSubtitleEncoding: (path: string) =>
    invoke<SubtitleEncodingReport>("analyze_subtitle_encoding", { path }),
  convertSubtitleToUtf8: (path: string) =>
    invoke<EncodingConvertOutcome>("convert_subtitle_to_utf8", { path }),
  loadSubtitleForEdit: (path: string) =>
    invoke<EditorLoadResult>("load_subtitle_for_edit", { path }),
  validateSubtitleCues: (cues: SubtitleCue[]) =>
    invoke<EditorLoadResult>("validate_subtitle_cues", { cues }),
  saveSubtitleEdits: (path: string, cues: SubtitleCue[]) =>
    invoke<EditorSaveOutcome>("save_subtitle_edited", { path, cues }),

  // ---- مدیریت امن SubSource API key — فقط Credential Manager؛
  // مقدار واقعی کلید هرگز به فرانت برگردانده نمی‌شود، فقط وضعیت boolean ----
  setSubsourceApiKey: (apiKey: string) =>
    invoke<void>("set_subsource_api_key", { apiKey }),
  hasSubsourceApiKey: () => invoke<boolean>("has_subsource_api_key"),
  setOpenSubtitlesApiKey: (apiKey: string) =>
    invoke<void>("set_opensubtitles_api_key", { apiKey }),
  hasOpenSubtitlesApiKey: () =>
    invoke<boolean>("has_opensubtitles_api_key"),
  deleteOpenSubtitlesApiKey: () =>
    invoke<void>("delete_opensubtitles_api_key"),
  setSubdlApiKey: (apiKey: string) =>
    invoke<void>("set_subdl_api_key", { apiKey }),
  hasSubdlApiKey: () => invoke<boolean>("has_subdl_api_key"),
  deleteSubdlApiKey: () => invoke<void>("delete_subdl_api_key"),
  deleteSubsourceApiKey: () => invoke<void>("delete_subsource_api_key"),

  detectTools: () => invoke<ToolInfo[]>("detect_tools"),
  getLogs: (limit = 300) => invoke<LogEntry[]>("get_logs", { limit }),

  // ---- معاونت راه‌اندازی: نصب خودکار پیش‌نیازها + شتاب Defender + میان‌بر ----
  setupStatus: () => invoke<SetupToolStatus[]>("setup_status"),
  installTool: (id: string) => invoke<void>("install_tool", { id }),
  cancelSetup: () => invoke<void>("cancel_setup"),
  isElevated: () => invoke<boolean>("is_elevated"),
  addDefenderExclusion: (paths: string[]) =>
    invoke<string>("add_defender_exclusion", { paths }),
  createAdminShortcut: () => invoke<string>("create_admin_shortcut"),
  getAppDirHints: () =>
    invoke<{ installDir: string; toolsDir: string }>("get_app_dir_hints"),

  // ---- فاز ۲: تحلیل و استخراج زیرنویس داخلی ----
  analyzeVideo: (path: string) => invoke<VideoEntry>("analyze_video", { path }),
  analyzeAll: () => invoke<number>("analyze_all"),
  extractTrack: (path: string, streamIndex: number) =>
    invoke<VideoEntry>("extract_track", { path, streamIndex }),
  extractTrackForReview: (path: string, streamIndex: number) =>
    invoke<TrackReview>("extract_track_for_review", { path, streamIndex }),
  promoteReview: (path: string, streamIndex: number) =>
    invoke<VideoEntry>("promote_review", { path, streamIndex }),
  planExtractionAll: () => invoke<ExtractionPlan>("plan_extraction_all"),
  executeExtractionPlan: (items: ExtractionPlanItem[]) =>
    invoke<number>("execute_extraction_plan", { items }),
  cancelSubtitleOps: () => invoke<boolean>("cancel_subtitle_ops"),
  validateSubtitleFile: (path: string) =>
    invoke<SubtitleValidation>("validate_subtitle_file", { path }),

  pickFolder: async (): Promise<string | null> => {
    const picked = await open({ directory: true, multiple: false });
    return typeof picked === "string" ? picked : null;
  },

  /** انتخاب چند فایل ویدیویی با دیالوگ بومی ویندوز — فیلترها مطابق Scanner */
  pickVideos: async (): Promise<string[] | null> => {
    const picked = await open({
      multiple: true,
      filters: [
        {
          name: "Video",
          extensions: [
            "mkv", "mp4", "m4v", "mov", "avi", "ts", "m2ts", "mts",
            "webm", "mpg", "mpeg", "vob", "wmv", "flv",
          ],
        },
      ],
    });
    if (!picked) return null; // لغو دیالوگ — انتخاب فعلی دست‌نخورده می‌ماند
    return Array.isArray(picked) ? picked : [picked];
  },

  pickExecutable: async (): Promise<string | null> => {
    const picked = await open({
      multiple: false,
      filters: [{ name: "Executable", extensions: ["exe"] }],
    });
    return typeof picked === "string" ? picked : null;
  },

  // ---- Pipeline انتها-به-انتها — فرانت فقط شناسه‌های مات بک‌اند را می‌فرستد ----
  startPipeline: (paths: string[], userSubtitles: string[] = []) =>
    invoke<PipelineSnapshot>("start_pipeline", {
      input: { kind: "files", paths, userSubtitles },
    }),
  resolvePipelineDecision: (decisionId: string, optionId: string) =>
    invoke<void>("resolve_pipeline_decision", { decisionId, optionId }),
  cancelPipeline: () => invoke<boolean>("cancel_pipeline"),
  getPipelineState: () =>
    invoke<PipelineSnapshot | null>("get_pipeline_state"),
  getPipelineItems: () =>
    invoke<PipelineItemSnapshot[]>("get_pipeline_items"),
  isPipelineActive: () => invoke<boolean>("is_pipeline_active"),

  // ---- تاریخچهٔ پردازش — ماندگار زیر دادهٔ ProgramData؛ بک‌اند مالک ثبت/تلاش دوباره ----
  getHistory: () => invoke<HistoryEntry[]>("get_history"),
  /** هشدار مشاوره‌ای «قبلاً پردازش‌شده» — فقط خواندنی؛ هیچ چیز را نمی‌بندد */
  checkHistoryPrecheck: (paths: string[]) =>
    invoke<HistoryPrecheckMatch[]>("check_history_precheck", { videoPaths: paths }),
  validateHistoryRetry: (entryId: string) =>
    invoke<HistoryRetryValidation>("validate_history_retry", { entryId }),
  /** تلاش دوبارهٔ رکورد ناموفق — همان pipeline موجود با رکورد جدید لینک‌شده */
  retryHistoryEntry: (entryId: string) =>
    invoke<PipelineSnapshot>("retry_history_entry", { entryId }),
  /** تلاش دوبارهٔ فقط یک آیتم ناموفق از نتایج جاری — بدون تکرار موارد موفق */
  retryFailedItem: (videoPath: string) =>
    invoke<PipelineSnapshot>("retry_failed_item", { videoPath }),

  // ---- تشخیص زودهنگام عنوان/پوستر — محلی و سریع؛ پوستر با fallback ----
  detectMediaIdentity: (paths: string[]) =>
    invoke<MediaIdentity>("detect_media_identity", { paths }),
  resolveMediaPoster: (paths: string[]) =>
    invoke<MediaPoster>("resolve_media_poster", { paths }),

  // ---- بررسی و نصب امن به‌روزرسانی (بررسی در startup/دوره‌ای؛ نصب تأییدشده) ----
  /** وضعیت با احترام به cooldown — درون cooldown نتیجهٔ ذخیره‌شده می‌آید */
  getUpdateState: () => invoke<UpdateState>("get_update_state"),
  /** بررسی دستی صریح — همیشه شبکه */
  checkForUpdates: () => invoke<UpdateState>("check_for_updates"),
  /** باز کردن صفحهٔ انتشار — URL در بک‌اند دوباره اعتبارسنجی می‌شود */
  openReleasePage: (url: string) => invoke<void>("open_release_page", { url }),
  /** وضعیت آخرین تلاش نصب به‌روزرسانی */
  getUpdateInstallState: () =>
    invoke<UpdateInstallState>("get_update_install_state"),
  /** شروع دانلود + بررسی checksum + اجرای نصب‌کننده */
  startUpdateInstall: () =>
    invoke<UpdateInstallState>("start_update_install"),
  /** لغو امن دریافت به‌روزرسانی */
  cancelUpdateInstall: () => invoke<boolean>("cancel_update_install"),

  // ---- Watch Folder — polling پوشهٔ انتخابی و ارسال خودکار به pipeline موجود ----
  getWatchFolderStatus: () => invoke<WatchStatus>("get_watch_folder_status"),
  /** ذخیرهٔ پیکربندی + شروع/توقف حلقه؛ بک‌اند نویسندهٔ واحد پیکربندی است */
  setWatchFolderConfig: (config: { enabled: boolean; folder?: string | null; pollIntervalSecs?: number }) =>
    invoke<WatchStatus>("set_watch_folder_config", {
      enabled: config.enabled,
      folder: config.folder ?? null,
      pollIntervalSecs: config.pollIntervalSecs,
    }),

  // ---- افزودن مستقیم زیرنویس کاربر (فایل/پوشه/ZIP) بدون اجرای pipeline ----
  attachImportedSubtitles: (
    videoPaths: string[],
    sources: string[],
    selectedSource: string | null = null,
  ) =>
    invoke<SubtitleImportResult>("attach_imported_subtitles", {
      videoPaths,
      sources,
      selectedSource,
    }),

  // ---- هاردساب — عملیات اختیاری پس از سینک؛ خروجی فایل جدید کنار ویدیو ----
  planHardsub: (paths: string[]) =>
    invoke<HardsubPlan>("plan_hardsub", { paths }),
  startHardsub: (paths: string[]) =>
    invoke<HardsubSnapshot>("start_hardsub", { paths }),
  cancelHardsub: () => invoke<boolean>("cancel_hardsub"),
  getHardsubState: () => invoke<HardsubSnapshot | null>("get_hardsub_state"),
  isHardsubActive: () => invoke<boolean>("is_hardsub_active"),

  // ---- افزودن زیرنویس چسبیده برای ویدیوهای هاردساب‌دار ----
  // هر دو مسیر خروجی <stem>.fa.srt هم‌نام ویدیو می‌سازند و هرگز بازنویسی نمی‌کنند
  placeLocalSubtitle: (videoPath: string, subtitlePath: string) =>
    invoke<string>("place_local_subtitle", { videoPath, subtitlePath }),
  downloadSoftsubBatch: (paths: string[]) =>
    invoke<number>("download_softsub_batch", { paths }),
  /** تنظیم دوباره: حذف زیرنویس فعلی + دانلود تازه + سینک خودکار از اول */
  resetSubtitle: (videoPath: string) =>
    invoke<void>("reset_subtitle", { videoPath }),
  /** پخش ویدیو با پخش‌کنندهٔ پیش‌فرض ویندوز — برای قضاوت سریع سینک */
  playVideo: (videoPath: string) => invoke<void>("play_video", { path: videoPath }),
  /** باز کردن پوشهٔ محل ذخیره در Explorer با انتخاب فایل */
  revealInStorage: (videoPath: string) =>
    invoke<void>("reveal_in_explorer", { path: videoPath }),
  /** استخراج زیرنویس سینک‌شدهٔ نهایی به <base>.fa.srt — جایگزین زیرنویس لوکال */
  extractSyncedSubtitle: (videoPath: string) =>
    invoke<string>("extract_synced_subtitle", { path: videoPath }),
  /** پرس‌وجوی پیشنهادی «جستجو در اینترنت» — فقط تولید متن، بدون باز کردن مرورگر */
  internetSearchQuery: (videoPath: string) =>
    invoke<string>("internet_search_query", { videoPath }),
  /** باز کردن فرم محلی جست‌وجو در Chrome — پرس‌وجو قابل‌ویرایش، بدون ارسال خودکار */
  openInternetSearch: (videoPath: string) =>
    invoke<InternetSearchOutcome>("open_internet_search", { videoPath }),

  /** انتخاب یک فایل زیرنویس (srt/ass/ssa/vtt) با دیالوگ بومی */
  pickSubtitle: async (): Promise<string | null> => {
    const picked = await open({
      multiple: false,
      filters: [
        { name: "Subtitle", extensions: ["srt", "ass", "ssa", "vtt"] },
      ],
    });
    return typeof picked === "string" ? picked : null;
  },

  /** انتخاب چند فایل زیرنویس یا ZIP برای افزودن به‌عنوان منبع کاربر */
  pickSubtitleSources: async (): Promise<string[] | null> => {
    const picked = await open({
      multiple: true,
      filters: [
        { name: "Subtitle / ZIP", extensions: ["srt", "ass", "ssa", "vtt", "zip"] },
      ],
    });
    if (!picked) return null;
    return Array.isArray(picked) ? picked : [picked];
  },

  /** انتخاب پوشهٔ زیرنویس‌ها (فقط خواندنی؛ بک‌اند خودش فایل‌های معتبر را جدا می‌کند) */
  pickSubtitleFolder: async (): Promise<string | null> => {
    const picked = await open({ directory: true, multiple: false });
    return typeof picked === "string" ? picked : null;
  },
};
