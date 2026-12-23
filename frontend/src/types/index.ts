// انواع داده مشترک بین بک‌اند Rust و فرانت‌اند — قرینه serde structs

export interface SubtitleFileInfo {
  path: string;
  fileName: string;
  ext: string;
  sizeBytes: number;
  nameSuggestsFa: boolean;
}

export interface VideoEntry {
  id: string;
  path: string;
  fileName: string;
  sizeBytes: number;
  modifiedMs: number | null;
  parentDir: string;
  showName: string | null;
  season: number | null;
  episode: number | null;
  siblingSubtitles: SubtitleFileInfo[];
  analysis: VideoAnalysis | null;
}

export type SubtitleKind = "text" | "image" | "unknown";

export interface SubtitleStream {
  streamIndex: number;
  codecName: string;
  kind: SubtitleKind;
  language: string | null;
  languageIetf: string | null;
  title: string | null;
  defaultDisposition: boolean;
  forcedDisposition: boolean;
  persianCandidate: boolean;
  /** محتوا با استخراج آزمایشی به‌عنوان فارسی تأیید شده؟ */
  persianConfirmed: boolean;
}

export type AnalysisStatus =
  | "notAnalyzed"
  | "analyzing"
  | "persianTextTrackFound"
  | "imageSubtitleFound"
  | "noEmbeddedSubtitle"
  | "noPersianTrack"
  | "extracting"
  | "extracted"
  | "invalidSubtitle"
  | "needsTrackSelection"
  | "failed";

export interface SubtitleValidation {
  valid: boolean;
  sizeBytes: number;
  encoding: string;
  lineCount: number;
  cueCount: number;
  hasPersian: boolean;
  persianCharCount: number;
  error: string | null;
}

export interface ExtractionOutcome {
  streamIndex: number;
  targetPath: string;
  validation: SubtitleValidation;
  persianConfirmed: boolean;
}

export interface VideoAnalysis {
  status: AnalysisStatus;
  analyzedAtMs: number;
  streams: SubtitleStream[];
  message: string | null;
  lastExtraction: ExtractionOutcome | null;
  reviews: TrackReview[];
}

/** نتیجه «استخراج آزمایشی برای بررسی» یک Track متنی */
export interface TrackReview {
  streamIndex: number;
  reviewPath: string;
  validation: SubtitleValidation;
  persianConfirmed: boolean;
  promoted: boolean;
}

export interface ExtractionPlanItem {
  videoPath: string;
  videoFileName: string;
  streamIndex: number;
  trackLabel: string;
  targetPath: string;
}

export interface SkippedExtraction {
  videoPath: string;
  videoFileName: string;
  reason: string;
}

export interface ExtractionPlan {
  items: ExtractionPlanItem[];
  skipped: SkippedExtraction[];
}

export interface OpsProgress {
  kind: string;
  current: number;
  total: number;
  videoPath: string;
  message: string;
}

export interface ScanProgress {
  dirsScanned: number;
  filesSeen: number;
  videosFound: number;
  currentPath: string;
}

export interface ScanSummary {
  root: string;
  dirsScanned: number;
  filesSeen: number;
  videoCount: number;
  excludedDirHits: number;
  parseFailed: number;
  withFaSidecar: number;
  withAnySidecar: number;
  durationMs: number;
  cancelled: boolean;
}

export type ToolStatus = "found" | "missing" | "broken";

export interface ToolInfo {
  id: string;
  name: string;
  status: ToolStatus;
  path: string | null;
  version: string | null;
  detail: string | null;
}

export type LogLevel = "debug" | "info" | "warn" | "error";

export interface LogEntry {
  id: number;
  timestamp: string;
  level: LogLevel;
  source: string;
  message: string;
}

export interface ToolPathOverrides {
  ffmpeg: string | null;
  ffprobe: string | null;
  subsource: string | null;
  sevenZip: string | null;
  ffsubsync: string | null;
}

export interface ProcessingSettings {
  syncWorkers: number;
  multiSegment: boolean;
  segmentCount: number;
  skipIntroOutro: boolean;
  skipSyncOnLowQuality: boolean;
  subtitleOutputMode: "softSub" | "sidecar";
}

export type ProcessingPreset = "localOnly" | "recommended" | "complete";

/** تنظیمات اعلان‌های سیستمی پایان تسک‌ها — قرینه NotificationSettings بک‌اند */
export interface NotificationSettings {
  enabled: boolean;
  pipelineDone: boolean;
  hardsubDone: boolean;
  softsubDone: boolean;
}

/** تنظیمات هاردساب — قرینه HardsubSettings بک‌اند */
export type HardsubEncoder = "auto" | "nvidia" | "intel" | "amd" | "cpu";
export type HardsubQuality = "fast" | "balanced" | "high";

export interface HardsubSettings {
  encoder: HardsubEncoder;
  quality: HardsubQuality;
  workers: number;
  forceHardsub: boolean;
}

/** تایپوگرافی هاردساب — قرینه HardsubTypography بک‌اند.
 * رنگ‌ها با فرمت ASS &H[AA]BBGGRR (hex، ترتیب BGR). */
export interface HardsubTypography {
  enabled: boolean;
  fontName: string;
  fontPath: string | null;
  fontSize: number;
  primaryColor: string;
  outlineColor: string;
  outline: number;
  shadow: number;
  marginV: number;
}

/** گزارش تحلیل encoding زیرنویس لوکال — قرینه SubtitleEncodingReport */
export type SubtitleEncodingKind =
  | "utf8"
  | "utf8Bom"
  | "utf16Le"
  | "utf16Be"
  | "windows1256"
  | "unsupported";

export interface SubtitleEncodingReport {
  kind: SubtitleEncodingKind;
  label: string;
  confident: boolean;
  convertible: boolean;
  persianChars: number;
  detail?: string;
}

/** cue ویرایش‌پذیر — قرینه SubtitleCue بک‌اند؛ متن با \n خط‌بندی */
export interface SubtitleCue {
  startMs: number;
  endMs: number;
  text: string;
}

export interface EditorLoadResult {
  path: string;
  cues: SubtitleCue[];
  warnings: string[];
}

export interface EditorSaveOutcome {
  outputPath: string;
  cueCount: number;
  warnings: string[];
}

export interface EncodingConvertOutcome {
  outputPath: string;
  fromLabel: string;
  persianChars: number;
}

export type ExistingFileBehavior = "neverOverwrite";

/** ظاهر زیرنویس فارسی — قرینه settings::SubtitleAppearance */
export interface SubtitleAppearance {
  fontName: string;
  fontSize: number;
  primaryColor: string;
  outlineColor: string;
  outline: number;
  shadow: number;
  backgroundColor: string;
  backgroundOpacity: number;
  /** جایگاه ASS (numpad 1..9؛ 2 = پایین‌وسط) */
  alignment: number;
  marginV: number;
}

export type AppearanceApplyStatus =
  | "assSidecar"
  | "styledVideo"
  | "skipped"
  | "failed";

export interface AppearanceApplyItem {
  videoPath: string;
  videoFileName: string;
  status: AppearanceApplyStatus;
  outputPath?: string;
  format?: string;
  reason?: string;
}

export interface AppearanceApplyResult {
  items: AppearanceApplyItem[];
}

/** وضعیت واقعی فونت‌های همراه برنامه روی ویندوز — قرینهٔ fonts::BundledFontStatus */
export interface BundledFontStatus {
  family: string;
  displayNameFa: string;
  bundledReady: boolean;
  windowsAvailable: boolean;
  owned: boolean;
  detail?: string | null;
}

/** خروجی ASS پیش‌نمایش — همان مولد خروجی استایل‌دار */
export interface SubtitlePreviewAss {
  ass: string;
  cueCount: number;
  sourceKind: string;
  sourceLabel: string;
}

/** نتیجهٔ آماده‌سازی ویدیوی پیش‌نمایش داخلی */
export interface PreviewMediaInfo {
  playable: boolean;
  token?: string | null;
  videoFileName: string;
  videoCodec?: string | null;
  audioCodec?: string | null;
  previewContainer?: string | null;
  remuxed: boolean;
  audioInPreview: boolean;
  reason?: string | null;
  notice?: string | null;
}

/** تنظیمات — فقط کنترل‌های واقعاً کاربر-محور؛ بقیه داخلی مدیریت می‌شود.
 * فیلدهای حذف‌شدهٔ settings.json قدیمی (rootFolder، excludedFolders،
 * automation، naming، profiles، activeProfileId، logsDir) در بک‌اند
 * نادیده گرفته می‌شوند — مهاجرت بی‌صدا بدون خرابکاری. */
export interface Settings {
  processingPreset: ProcessingPreset;
  toolPaths: ToolPathOverrides;
  processing: ProcessingSettings;
  hardsub: HardsubSettings;
  notifications: NotificationSettings;
  existingFileBehavior: ExistingFileBehavior;
  hardsubTypography: HardsubTypography;
  subtitleAppearance: SubtitleAppearance;
  /** معاونت راه‌اندازی یک‌بار طی شده یا پشت زده شده */
  setupCompleted: boolean;
}

/**
 * صفحاتی که ناوبری عمومی دارند. تاریخچه و ویرایشگر زیرنویس عمداً route
 * عمومی ندارند؛ منطق داخلی تاریخچه در Backend و فایل‌های ویرایشگر حفظ
 * می‌شوند اما کاربر از Header به آن‌ها دسترسی ندارد.
 */
export type PageId = "home" | "setup" | "settings";

/** انتخاب کاربر در صفحهٔ خانه — پوشه یا چند فایل، هر دو با هم نه */
export type HomeSelection =
  | { kind: "folder"; path: string }
  | { kind: "files"; paths: string[] };
