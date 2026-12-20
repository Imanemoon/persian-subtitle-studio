import { outcomeBadge } from "./pipeline";
import type { PipelineItemSnapshot } from "../types/pipeline";

export type ProcessingTone = "success" | "warn" | "danger" | "info" | "neutral";

/** برچسب کوتاه و انسانی وضعیت یک ویدیو — بدون نام مرحله یا جزئیات داخلی. */
export function itemProcessingState(item: PipelineItemSnapshot): {
  label: string;
  tone: ProcessingTone;
} {
  if (item.outcome && !item.finalized) {
    // نتیجهٔ سینک پیش از جانمایی/SoftSub هنوز نهایی نیست — نه «سینک شد» بگویید
    // و نه اجازهٔ پخش بدهید.
    return { label: "در حال نهایی‌سازی", tone: "info" };
  }
  if (item.outcome) {
    const badge = outcomeBadge(item.outcome);
    const tone: ProcessingTone =
      badge.tone === "success"
        ? "success"
        : badge.tone === "danger"
          ? "danger"
          : badge.tone === "warn"
            ? "warn"
            : badge.tone === "info"
              ? "info"
              : "neutral";
    return { label: badge.label, tone };
  }
  if (item.stageStatus.kind === "needsDecision") {
    return { label: "منتظر انتخاب شما", tone: "warn" };
  }
  switch (item.stageStatus.kind) {
    case "inProgress":
      return { label: "در حال پردازش", tone: "info" };
    case "failed":
      return { label: "متوقف شد", tone: "danger" };
    case "skipped":
      // یک مرحله رد شده ولی outcome نهایی هنوز نیامده — «انجام نشد» زودتر از موعد است.
      return { label: "در حال ادامه", tone: "neutral" };
    case "done":
      return { label: "در حال تکمیل", tone: "info" };
    default:
      return { label: "در انتظار", tone: "neutral" };
  }
}

/**
 * آیا این ویدیو نتیجهٔ قابل پخش/بررسی دارد؟ فقط نتیجهٔ نهایی‌شده از دید
 * بک‌اند مجاز است؛ نتیجهٔ میان‌مرحله‌ای سینک پیش از SoftSub/جانمایی هنوز
 * فایل را قفل‌پذیر می‌کند.
 */
export function isPlayableItem(item: PipelineItemSnapshot): boolean {
  return (
    item.finalized &&
    (item.outcome?.kind === "synced" ||
      item.outcome?.kind === "softSubbed" ||
      item.outcome?.kind === "subtitleImported" ||
      item.outcome?.kind === "alreadySynced" ||
      item.outcome?.kind === "hardsubbed")
  );
}

/** آیتم‌هایی که زیرنویس‌شان داخل تصویر حک شده — کاندید افزودن زیرنویس چسبیده. */
export function isHardsubbedItem(item: PipelineItemSnapshot): boolean {
  return item.outcome?.kind === "hardsubbed";
}

/** آیتم‌هایی که زیرنویس دارند و می‌توان برایشان «تنظیم دوباره» زد. */
export function isRedoEligible(item: PipelineItemSnapshot): boolean {
  return (
    item.outcome?.kind === "synced" ||
    item.outcome?.kind === "softSubbed" ||
    item.outcome?.kind === "alreadySynced"
  );
}

export function isHardsubEligible(item: PipelineItemSnapshot): boolean {
  return (
    item.outcome?.kind === "synced" ||
    item.outcome?.kind === "softSubbed" ||
    item.outcome?.kind === "alreadySynced"
  );
}

/** آیتم ناموفق واجد دکمهٔ Retry — بک‌اند جدیدترین رکورد Failed را دوباره اعتبارسنجی می‌کند. */
export function isRetryEligible(item: PipelineItemSnapshot): boolean {
  return item.outcome?.kind === "failed";
}

/**
 * اقدام‌های بازیابی مجاز برای یک ویدیو — فقط همان‌هایی که بک‌اند در
 * `recovery` علامت زده است. هیچ دکمه‌ای پیش از رسیدن این وضعیت ساخته نمی‌شود.
 */
export function recoveryActions(
  recovery: PipelineItemSnapshot["recovery"],
): Array<"internetSearch" | "importSubtitle"> {
  if (!recovery) return [];
  const actions: Array<"internetSearch" | "importSubtitle"> = [];
  if (recovery.internetSearch) actions.push("internetSearch");
  if (recovery.importSubtitle) actions.push("importSubtitle");
  return actions;
}
