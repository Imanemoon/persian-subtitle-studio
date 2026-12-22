/**
 * انواع تاریخچهٔ پردازش — قرینهٔ بک‌اند `src-tauri/src/history.rs`.
 * همهٔ داده‌ها از بک‌اند می‌آید؛ فرانت فقط نمایش/فیلتر می‌کند.
 */

export type HistoryStatus =
  | "success"
  | "needsReview"
  | "failed"
  | "conflict"
  | "unchanged"
  | "cancelled"
  | "skipped";

export interface HistoryEntry {
  id: string;
  runId: string;
  /** اگر این رکورد حاصل تلاش دوباره است — شناسهٔ رکورد اجرای اصلی */
  retryOf?: string;
  videoPath: string;
  videoFileName: string;
  startedAtMs: number;
  completedAtMs: number;
  durationMs: number;
  status: HistoryStatus;
  reason?: string;
  outputPath?: string;
  offsetSeconds?: number;
  /** شاهد هاردساب: ocr / group / filename */
  hardsubProvenance?: "ocr" | "group" | "filename" | string;
  syncStrategy?: string;
  /** برچسب مرحلهٔ pipeline هنگام ثبت نتیجه — با PIPELINE_STAGE_LABELS خوانا می‌شود */
  failureStage?: string;
  /** سیاست پردازش در لحظهٔ اجرا — همیشه true در نسخه‌های جدید */
  autoMode: boolean;
  videoSize?: number;
}

/** یک تطبیق «قبلاً پردازش‌شده» — هشدار مشاوره‌ای؛ تصمیم با کاربر است */
export interface HistoryPrecheckMatch {
  videoPath: string;
  entry: HistoryEntry;
  /** حجم هر دو سمت معلوم و برابر بود؟ false = تطبیق مسیرمحور ضعیف‌تر */
  sizeVerified: boolean;
}

/** نتیجهٔ اعتبارسنجی retry — fail-closed با دلیل صریح */
export interface HistoryRetryValidation {
  ok: boolean;
  error?: string;
  entry?: HistoryEntry;
}

/** برچسب فارسی وضعیت‌های تاریخچه — برای badge و فیلتر */
export const HISTORY_STATUS_LABELS: Record<HistoryStatus, string> = {
  success: "موفق",
  needsReview: "نیازمند بررسی",
  failed: "ناموفق",
  conflict: "تعارض حفظ‌شده",
  unchanged: "بدون تغییر (همگام‌سازی نامطمئن)",
  cancelled: "لغو‌شده",
  skipped: "پرش‌شده",
};
