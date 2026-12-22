import type { SubtitleAppearance } from "../types";
import type { PipelineItemSnapshot } from "../types/pipeline";

/** ظاهر پیش‌فرض — باید با settings::SubtitleAppearance::default هم‌خوان بماند. */
export const DEFAULT_SUBTITLE_APPEARANCE: SubtitleAppearance = {
  fontName: "Tahoma",
  fontSize: 56,
  primaryColor: "#FFFFFF",
  outlineColor: "#000000",
  outline: 3,
  shadow: 0,
  backgroundColor: "#000000",
  backgroundOpacity: 65,
  alignment: 2,
  marginV: 56,
};

const HEX_RE = /^#[0-9a-fA-F]{6}$/;

/** خانواده‌های همراه برنامه — نام‌های خوانای فارسی و فایل‌های TTF محلی. */
export const BUNDLED_FONT_LABELS: Record<string, string> = {
  Vazirmatn: "وزیرمتن",
  Estedad: "استعداد",
  Sahel: "ساحل",
};

export const BUNDLED_FONT_FILES: Record<
  string,
  { regular: string; bold: string }
> = {
  Vazirmatn: {
    regular: "/fonts/Vazirmatn-Regular.ttf",
    bold: "/fonts/Vazirmatn-Bold.ttf",
  },
  Estedad: {
    regular: "/fonts/Estedad-Regular.ttf",
    bold: "/fonts/Estedad-Bold.ttf",
  },
  Sahel: {
    regular: "/fonts/Sahel.ttf",
    bold: "/fonts/Sahel-Bold.ttf",
  },
};

export function bundledFontKey(family: string): string | null {
  const lower = family.trim().toLowerCase();
  return (
    Object.keys(BUNDLED_FONT_FILES).find(
      (name) => name.toLowerCase() === lower,
    ) ?? null
  );
}

export function bundledFontFiles(
  family: string,
): { regular: string; bold: string } | null {
  const key = bundledFontKey(family);
  return key ? BUNDLED_FONT_FILES[key] : null;
}

export function fontDisplayLabel(family: string): string {
  const key = bundledFontKey(family);
  const persian = key ? BUNDLED_FONT_LABELS[key] : null;
  return persian ? `${family} — ${persian}` : family;
}

/** پرست‌های آماده فقط مقادیر قابل‌ویرایش را پر می‌کنند؛ رندر جداگانه‌ای ندارند. */
export const APPEARANCE_PRESETS: {
  id: "classic" | "readable" | "noBackground" | "cinematic";
  label: string;
  appearance: SubtitleAppearance;
}[] = [
  {
    id: "classic",
    label: "کلاسیک",
    appearance: { ...DEFAULT_SUBTITLE_APPEARANCE },
  },
  {
    id: "readable",
    label: "خوانا",
    appearance: {
      fontName: "Vazirmatn",
      fontSize: 64,
      primaryColor: "#FFFFFF",
      outlineColor: "#000000",
      outline: 4,
      shadow: 1,
      backgroundColor: "#000000",
      backgroundOpacity: 85,
      alignment: 2,
      marginV: 64,
    },
  },
  {
    id: "noBackground",
    label: "بدون پس‌زمینه",
    appearance: {
      fontName: "Vazirmatn",
      fontSize: 60,
      primaryColor: "#FFFFFF",
      outlineColor: "#000000",
      outline: 4,
      shadow: 1,
      backgroundColor: "#000000",
      backgroundOpacity: 0,
      alignment: 2,
      marginV: 56,
    },
  },
  {
    id: "cinematic",
    label: "سینمایی",
    appearance: {
      fontName: "Estedad",
      fontSize: 58,
      primaryColor: "#FFE7A3",
      outlineColor: "#000000",
      outline: 3,
      shadow: 2,
      backgroundColor: "#000000",
      backgroundOpacity: 45,
      alignment: 2,
      marginV: 52,
    },
  },
];

export function normalizeHexColor(
  value: unknown,
  fallback: string,
): string {
  if (typeof value === "string" && HEX_RE.test(value.trim())) {
    return value.trim().toUpperCase();
  }
  return fallback;
}

function clampNumber(value: unknown, min: number, max: number, fallback: number) {
  const numeric = typeof value === "number" ? value : Number(value);
  if (!Number.isFinite(numeric)) return fallback;
  return Math.min(max, Math.max(min, Math.round(numeric)));
}

function safeFontName(value: unknown): string {
  if (typeof value !== "string") return DEFAULT_SUBTITLE_APPEARANCE.fontName;
  const trimmed = value.trim();
  if (!trimmed || trimmed.length > 64) {
    return DEFAULT_SUBTITLE_APPEARANCE.fontName;
  }
  if (/['",:;\\/%`=\0\n\r]/.test(trimmed)) {
    return DEFAULT_SUBTITLE_APPEARANCE.fontName;
  }
  return trimmed;
}

/** پاک‌سازی سمت فرانت برای پیش‌نمایش/بارگذاری امن تنظیمات ذخیره‌شده. */
export function normalizeSubtitleAppearance(
  input?: Partial<SubtitleAppearance> | null,
): SubtitleAppearance {
  const source = input ?? {};
  return {
    fontName: safeFontName(source.fontName),
    fontSize: clampNumber(source.fontSize, 16, 160, DEFAULT_SUBTITLE_APPEARANCE.fontSize),
    primaryColor: normalizeHexColor(
      source.primaryColor,
      DEFAULT_SUBTITLE_APPEARANCE.primaryColor,
    ),
    outlineColor: normalizeHexColor(
      source.outlineColor,
      DEFAULT_SUBTITLE_APPEARANCE.outlineColor,
    ),
    outline: clampNumber(source.outline, 0, 10, DEFAULT_SUBTITLE_APPEARANCE.outline),
    shadow: clampNumber(source.shadow, 0, 10, DEFAULT_SUBTITLE_APPEARANCE.shadow),
    backgroundColor: normalizeHexColor(
      source.backgroundColor,
      DEFAULT_SUBTITLE_APPEARANCE.backgroundColor,
    ),
    backgroundOpacity: clampNumber(
      source.backgroundOpacity,
      0,
      100,
      DEFAULT_SUBTITLE_APPEARANCE.backgroundOpacity,
    ),
    alignment: clampNumber(source.alignment, 1, 9, DEFAULT_SUBTITLE_APPEARANCE.alignment),
    marginV: clampNumber(source.marginV, 0, 400, DEFAULT_SUBTITLE_APPEARANCE.marginV),
  };
}

export function hexToRgb(hex: string): { r: number; g: number; b: number } {
  const normalized = normalizeHexColor(hex, "#000000");
  return {
    r: parseInt(normalized.slice(1, 3), 16),
    g: parseInt(normalized.slice(3, 5), 16),
    b: parseInt(normalized.slice(5, 7), 16),
  };
}

export function previewBackgroundRgba(hex: string, opacity: number): string {
  const { r, g, b } = hexToRgb(hex);
  const alpha = Math.min(1, Math.max(0, opacity / 100));
  return `rgba(${r}, ${g}, ${b}, ${alpha})`;
}

export function previewFontFamily(fontName: string): string {
  const clean = fontName
    .replace(/["'`,:;\\/%=\0\n\r]/g, " ")
    .replace(/\s+/g, " ")
    .trim();
  return `${clean ? `"${clean}", ` : ""}Vazirmatn, Tahoma, sans-serif`;
}

export type AlignmentHorizontal = "left" | "center" | "right";
export type AlignmentVertical = "bottom" | "middle" | "top";

export function alignmentParts(alignment: number): {
  horizontal: AlignmentHorizontal;
  vertical: AlignmentVertical;
} {
  const safe = clampNumber(alignment, 1, 9, 2);
  const row = Math.floor((safe - 1) / 3);
  const col = ((safe - 1) % 3) + 1;
  return {
    horizontal: col === 1 ? "left" : col === 2 ? "center" : "right",
    vertical: row === 0 ? "bottom" : row === 1 ? "middle" : "top",
  };
}

export function combineAlignment(
  horizontal: AlignmentHorizontal,
  vertical: AlignmentVertical,
): number {
  const row = vertical === "bottom" ? 0 : vertical === "middle" ? 1 : 2;
  const col = horizontal === "left" ? 1 : horizontal === "center" ? 2 : 3;
  return row * 3 + col;
}

export function previewTextAlign(alignment: number): "left" | "center" | "right" {
  return alignmentParts(alignment).horizontal;
}

export function previewVerticalJustify(
  alignment: number,
): "flex-start" | "center" | "flex-end" {
  const { vertical } = alignmentParts(alignment);
  return vertical === "bottom"
    ? "flex-end"
    : vertical === "middle"
      ? "center"
      : "flex-start";
}

/** آیا زیرنویس متنی قابل‌استفاده دارد؟ (هاردساب زیرنویس متنی نیست) */
export function hasUsableSubtitle(item: PipelineItemSnapshot): boolean {
  const kind = item.outcome?.kind;
  return (
    kind === "alreadySynced" ||
    kind === "synced" ||
    kind === "softSubbed" ||
    kind === "subtitleImported"
  );
}

export function isHardSubItem(item: PipelineItemSnapshot): boolean {
  return item.outcome?.kind === "hardsubbed";
}

export function isAppearanceEditableItem(item: PipelineItemSnapshot): boolean {
  return hasUsableSubtitle(item);
}

/** آیا این ردیف در حالت تمام‌ناموفق/بدون‌زیرنویس قابل اقدام بازیابی است؟ */
export function isRecoverableMissingItem(item: PipelineItemSnapshot): boolean {
  if (hasUsableSubtitle(item)) return false;
  const recovery = item.recovery;
  return Boolean(recovery && (recovery.internetSearch || recovery.importSubtitle));
}

/** پنل بازیابی سراسری فقط وقتی همهٔ ردیف‌ها بدون زیرنویس و دارای اقدام‌اند. */
export function shouldShowGlobalRecovery(items: PipelineItemSnapshot[]): boolean {
  return items.length > 0 && items.every(isRecoverableMissingItem);
}

function extensionOf(path: string): string {
  const base = path.replace(/\\/g, "/").split("/").pop() ?? path;
  const dot = base.lastIndexOf(".");
  return dot > 0 ? base.slice(dot + 1).toLowerCase() : "";
}

/** توضیح شفاف مسیر خروجی هر نوع نتیجه برای انتخاب‌گر ویرایشگر ظاهر. */
export function appearanceOutputHint(item: PipelineItemSnapshot): string {
  if (item.outcome?.kind === "softSubbed") {
    const ext = extensionOf(item.outcome.videoPath || item.videoPath);
    if (ext === "mkv") {
      return "نسخهٔ جدید MKV با ASS — ویدیوی فعلی دست‌نخورده می‌ماند";
    }
    return `فایل ASS کنار ویدیو — کانتینر ${ext ? ext.toUpperCase() : "فعلی"} استایل کامل را در SoftSub حفظ نمی‌کند`;
  }
  return "فایل ASS کنار ویدیو — زیرنویس فعلی دست‌نخورده می‌ماند";
}

export function appearanceTargetLabel(item: PipelineItemSnapshot): string {
  return `${item.videoFileName} — ${appearanceOutputHint(item)}`;
}
