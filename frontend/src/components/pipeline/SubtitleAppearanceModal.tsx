import {
  lazy,
  Suspense,
  useEffect,
  useMemo,
  useState,
} from "react";
import {
  AlertTriangle,
  Captions,
  CheckCircle2,
  Eye,
  Film,
  Info,
  RotateCcw,
  Save,
  Sparkles,
} from "lucide-react";
import { Button, Modal } from "../ui";
import { useAppData } from "../../hooks/useAppData";
import { api } from "../../lib/api";
import {
  alignmentParts,
  APPEARANCE_PRESETS,
  appearanceTargetLabel,
  combineAlignment,
  DEFAULT_SUBTITLE_APPEARANCE,
  fontDisplayLabel,
  isAppearanceEditableItem,
  isHardSubItem,
  normalizeSubtitleAppearance,
} from "../../lib/appearance";
import { existingSubtitlePath } from "../../lib/results";
import { formatNumber } from "../../lib/format";
import type {
  AppearanceApplyResult,
  AppearanceApplyStatus,
  BundledFontStatus,
  SubtitleAppearance,
} from "../../types";
import type { PipelineItemSnapshot } from "../../types/pipeline";

const LazyPreviewPlayer = lazy(() => import("./SubtitlePreviewPlayer"));

const FALLBACK_FONT_NAMES = ["Tahoma", "Vazirmatn", "Estedad", "Sahel", "Segoe UI", "Arial"];

const APPLY_STATUS_LABEL: Record<AppearanceApplyStatus, string> = {
  assSidecar: "ASS کنار ویدیو",
  styledVideo: "MKV استایل‌دار",
  skipped: "رد شد",
  failed: "ناموفق",
};

function appearanceError(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return String(error ?? "");
}

function previewSubtitleHint(item: PipelineItemSnapshot | null): string | null {
  if (!item) return null;
  switch (item.outcome?.kind) {
    case "synced":
    case "subtitleImported":
      return item.outcome.outputPath;
    case "alreadySynced":
      return existingSubtitlePath(item) ?? item.placedPath ?? null;
    case "softSubbed":
      return null;
    default:
      return existingSubtitlePath(item);
  }
}

export function SubtitleAppearanceModal({
  open,
  items,
  initialTargetPath = null,
  onClose,
}: {
  open: boolean;
  items: PipelineItemSnapshot[];
  initialTargetPath?: string | null;
  onClose: () => void;
}) {
  const { settings, reloadSettings } = useAppData();
  const styleableItems = useMemo(
    () => items.filter(isAppearanceEditableItem),
    [items],
  );
  const hardSubCount = useMemo(
    () => items.filter(isHardSubItem).length,
    [items],
  );
  const [draft, setDraft] = useState<SubtitleAppearance>(() =>
    normalizeSubtitleAppearance(settings?.subtitleAppearance),
  );
  const [fonts, setFonts] = useState<string[]>([]);
  const [bundledFonts, setBundledFonts] = useState<BundledFontStatus[]>([]);
  const [fontsLoading, setFontsLoading] = useState(false);
  const [fontsFailed, setFontsFailed] = useState(false);
  const [selectedTarget, setSelectedTarget] = useState("");
  const [saveBusy, setSaveBusy] = useState(false);
  const [applyBusy, setApplyBusy] = useState(false);
  const [message, setMessage] = useState<{
    tone: "success" | "danger";
    text: string;
  } | null>(null);
  const [applyResult, setApplyResult] = useState<AppearanceApplyResult | null>(
    null,
  );

  // بارگذاری فونت‌های نصب‌شده + وضعیت فونت‌های همراه هنگام بازشدن ویرایشگر.
  useEffect(() => {
    if (!open) return;
    setDraft(normalizeSubtitleAppearance(settings?.subtitleAppearance));
    setMessage(null);
    setApplyResult(null);
    const preferred = initialTargetPath &&
      styleableItems.some((item) => item.videoPath === initialTargetPath)
      ? initialTargetPath
      : (styleableItems[0]?.videoPath ?? "");
    setSelectedTarget(preferred);
    let cancelled = false;
    setFontsLoading(true);
    setFontsFailed(false);
    Promise.allSettled([
      api.listSubtitleFonts(),
      typeof api.listBundledSubtitleFonts === "function"
        ? api.listBundledSubtitleFonts()
        : Promise.resolve([] as BundledFontStatus[]),
    ])
      .then(([fontResult, bundledResult]) => {
        if (cancelled) return;
        if (fontResult.status === "fulfilled" && Array.isArray(fontResult.value)) {
          setFonts(fontResult.value.filter((name) => typeof name === "string"));
        } else {
          setFonts([]);
          setFontsFailed(true);
        }
        if (
          bundledResult.status === "fulfilled" &&
          Array.isArray(bundledResult.value)
        ) {
          setBundledFonts(bundledResult.value);
        } else {
          setBundledFonts([]);
        }
      })
      .finally(() => {
        if (!cancelled) setFontsLoading(false);
      });
    return () => {
      cancelled = true;
    };
    // تنظیمات فقط هنگام بازشدن خوانده می‌شود؛ تغییر mid-edit نباید draft را بازنویسی کند.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, initialTargetPath]);

  const activeTarget = styleableItems.some(
    (item) => item.videoPath === selectedTarget,
  )
    ? selectedTarget
    : (styleableItems[0]?.videoPath ?? "");
  const activeItem =
    styleableItems.find((item) => item.videoPath === activeTarget) ?? null;

  const fontOptions = useMemo(() => {
    const names = new Set<string>();
    if (fonts.length === 0) {
      FALLBACK_FONT_NAMES.forEach((name) => names.add(name));
    } else {
      fonts.forEach((name) => names.add(name));
    }
    bundledFonts.forEach((font) => names.add(font.family));
    if (draft.fontName.trim()) names.add(draft.fontName.trim());
    return [...names].sort((a, b) =>
      fontDisplayLabel(a).localeCompare(fontDisplayLabel(b), "fa"),
    );
  }, [fonts, bundledFonts, draft.fontName]);

  const fontUnavailable =
    !fontsLoading &&
    fonts.length > 0 &&
    draft.fontName.trim() !== "" &&
    !fonts.some(
      (name) => name.toLowerCase() === draft.fontName.trim().toLowerCase(),
    );

  const patch = (partial: Partial<SubtitleAppearance>) => {
    setDraft((previous) =>
      normalizeSubtitleAppearance({ ...previous, ...partial }),
    );
    setMessage(null);
  };

  const applyPreset = (preset: SubtitleAppearance) => {
    setDraft(normalizeSubtitleAppearance(preset));
    setMessage(null);
    setApplyResult(null);
  };

  const resetDefaults = () => {
    setDraft({ ...DEFAULT_SUBTITLE_APPEARANCE });
    setMessage(null);
    setApplyResult(null);
  };

  const saveDefault = async () => {
    const clean = normalizeSubtitleAppearance(draft);
    setSaveBusy(true);
    setMessage(null);
    try {
      const saved = await api.saveSubtitleAppearance(clean);
      setDraft(normalizeSubtitleAppearance(saved));
      await reloadSettings();
      setMessage({ tone: "success", text: "ظاهر پیش‌فرض زیرنویس ذخیره شد." });
    } catch (error) {
      setMessage({
        tone: "danger",
        text: `ذخیرهٔ ظاهر پیش‌فرض ناموفق بود: ${appearanceError(error)}`,
      });
    } finally {
      setSaveBusy(false);
    }
  };

  const applyTo = async (paths: string[]) => {
    if (paths.length === 0) return;
    setApplyBusy(true);
    setMessage(null);
    setApplyResult(null);
    try {
      const result = await api.applySubtitleAppearance(
        paths,
        normalizeSubtitleAppearance(draft),
      );
      setApplyResult(result);
      const applied = result.items.filter(
        (item) =>
          item.status === "assSidecar" || item.status === "styledVideo",
      ).length;
      if (applied > 0) {
        setMessage({
          tone: "success",
          text: `${formatNumber(applied)} خروجی استایل‌دار ساخته شد؛ فایل‌های قبلی دست‌نخورده ماندند.`,
        });
      } else {
        setMessage({
          tone: "danger",
          text: "هیچ خروجی استایل‌داری ساخته نشد؛ جزئیات هر مورد را ببینید.",
        });
      }
    } catch (error) {
      setMessage({
        tone: "danger",
        text: `اعمال ظاهر ناموفق بود: ${appearanceError(error)}`,
      });
    } finally {
      setApplyBusy(false);
    }
  };

  const horizontal = alignmentParts(draft.alignment).horizontal;
  const vertical = alignmentParts(draft.alignment).vertical;
  const previewSubtitle = previewSubtitleHint(activeItem);
  const draftKey = JSON.stringify(draft);

  return (
    <Modal open={open} title="ظاهر زیرنویس" wide extraWide onClose={onClose}>
      <div data-testid="subtitle-appearance-modal" className="space-y-5">
        {/* ۱) پیش‌نمایش واقعی ویدیو + رندر ASS — تمام‌عرض و اول صفحه */}
        <section className="space-y-2" aria-label="پیش‌نمایش واقعی زیرنویس">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div>
              <h3 className="text-xs font-semibold text-ink-2">
                پیش‌نمایش ویدیو و زیرنویس
              </h3>
              <p
                data-testid="appearance-preview-caption"
                className="mt-0.5 text-[11px] leading-5 text-ink-3"
              >
                رندر واقعی ASS روی همین ویدیو با همان تنظیمات و فونت خروجی — تغییر
                هر کنترل بلافاصله روی پخش اعمال می‌شود.
              </p>
            </div>
            <span className="inline-flex items-center gap-1 rounded-full border border-line bg-surface-2/70 px-2 py-0.5 text-[10px] text-ink-3">
              <Eye className="size-3" aria-hidden />
              پخش واقعی + libass
            </span>
          </div>

          {activeItem ? (
            <Suspense
              fallback={
                <div
                  data-testid="preview-player-loading"
                  className="mx-auto flex aspect-video w-full max-w-3xl items-center justify-center rounded-xl border border-line bg-black/50 text-xs text-ink-3"
                >
                  در حال بارگذاری پخش‌کنندهٔ داخلی…
                </div>
              }
            >
              <LazyPreviewPlayer
                key={activeItem.videoPath}
                videoPath={activeItem.videoPath}
                subtitlePath={previewSubtitle}
                appearance={draft}
                onOpenExternal={() => {
                  void api.playVideo(activeItem.videoPath).catch((error) => {
                    setMessage({
                      tone: "danger",
                      text: `باز کردن پخش‌کنندهٔ بیرونی ناموفق بود: ${appearanceError(error)}`,
                    });
                  });
                }}
              />
            </Suspense>
          ) : (
            <div
              data-testid="appearance-preview-no-target"
              className="mx-auto flex aspect-video max-h-[280px] w-full max-w-3xl flex-col items-center justify-center gap-2 rounded-xl border border-dashed border-amber-500/30 bg-surface-2/20 p-5 text-center text-xs leading-6 text-amber-200/90"
            >
              <Film className="size-6 text-amber-300/80" aria-hidden />
              {hardSubCount > 0
                ? "در این نتیجه فقط ویدیوی هاردساب وجود دارد؛ زیرنویس داخل تصویر حک شده و قابل استایل‌دهی یا پیش‌نمایش ویرایشی نیست."
                : "ویدیوی دارای زیرنویس قابل‌استایل‌دهی در این نتیجه نیست."}
            </div>
          )}

          {bundledFonts.length > 0 && (
            <p
              data-testid="bundled-font-status"
              className="mx-auto w-full max-w-4xl text-[10px] leading-5 text-ink-3"
            >
              فونت‌های همراه:{" "}
              {bundledFonts
                .map(
                  (font) =>
                    `${font.displayNameFa}${
                      font.windowsAvailable ? " ✓" : " (نصب‌نشده)"
                    }`,
                )
                .join("، ")}
              {bundledFonts.some((font) => !font.windowsAvailable) && (
                <span className="text-amber-300/90">
                  {" "}
                  — نصب کاربری فونت‌ها کامل نشد؛ پیش‌نمایش از فایل‌های همراه
                  استفاده می‌کند.
                </span>
              )}
            </p>
          )}
        </section>

        {/* ۲) پرست‌ها — فقط مقداردهی کنترل‌های قابل‌ویرایش */}
        <section
          className="flex flex-wrap items-center gap-2 border-y border-line/60 py-3"
          aria-label="پیش‌تنظیم‌های ظاهر"
        >
          <span className="flex items-center gap-1.5 text-[11px] font-medium text-ink-2">
            <Sparkles className="size-3.5 text-accent" aria-hidden />
            تنظیم سریع:
          </span>
          {APPEARANCE_PRESETS.map((preset) => {
            const presetKey = JSON.stringify(
              normalizeSubtitleAppearance(preset.appearance),
            );
            const active = presetKey === draftKey;
            return (
              <button
                key={preset.id}
                type="button"
                data-testid={`appearance-preset-${preset.id}`}
                aria-pressed={active}
                onClick={() => applyPreset(preset.appearance)}
                className={`h-8 rounded-lg border px-3 text-[11px] transition-colors ${
                  active
                    ? "border-accent/60 bg-accent/15 text-accent-strong"
                    : "border-line bg-surface-2/50 text-ink-2 hover:border-line hover:bg-surface-2 hover:text-ink-1"
                }`}
              >
                {preset.label}
              </button>
            );
          })}
        </section>

        {/* ۳) کنترل‌های ظاهر — زیر پخش‌کننده، با فضای کافی */}
        <section className="space-y-4" aria-label="تنظیمات ظاهر زیرنویس">
          <div className="grid gap-4 md:grid-cols-2 xl:grid-cols-3">
            <div className="space-y-3 rounded-xl border border-line bg-surface-2/25 p-3.5">
              <h4 className="text-xs font-semibold text-ink-1">فونت و اندازه</h4>
              <div className="space-y-1.5">
                <label htmlFor="appearance-font" className="block text-[11px] text-ink-2">
                  فونت زیرنویس
                </label>
                <select
                  id="appearance-font"
                  data-testid="appearance-font"
                  value={draft.fontName}
                  onChange={(event) => patch({ fontName: event.target.value })}
                  className="h-9 w-full rounded-lg border border-line bg-surface-2 px-3 text-xs text-ink-1 outline-none focus:border-accent"
                >
                  {fontOptions.map((name) => (
                    <option key={name} value={name}>
                      {fontDisplayLabel(name)}
                      {fonts.length > 0 &&
                      !fonts.some(
                        (installed) =>
                          installed.toLowerCase() === name.toLowerCase(),
                      )
                        ? " (نصب‌نشده)"
                        : ""}
                    </option>
                  ))}
                </select>
                {fontsLoading && (
                  <p className="text-[10px] text-ink-3">
                    در حال خواندن فونت‌های ویندوز…
                  </p>
                )}
                {fontsFailed && (
                  <p
                    data-testid="appearance-fonts-failed"
                    className="text-[10px] leading-5 text-amber-300/90"
                  >
                    خواندن فونت‌های نصب‌شده ناموفق بود؛ فونت‌های همراه برنامه و
                    جایگزین‌های محلی نمایش داده می‌شوند.
                  </p>
                )}
                {fontUnavailable && (
                  <p
                    data-testid="appearance-font-fallback-warning"
                    className="text-[10px] leading-5 text-amber-300/90"
                  >
                    فونت «{draft.fontName}» روی این سیستم پیدا نشد؛ رندر از
                    Vazirmatn به‌عنوان جایگزین استفاده می‌کند.
                  </p>
                )}
              </div>

              <div className="space-y-1.5">
                <label
                  htmlFor="appearance-font-size"
                  className="flex items-center justify-between text-[11px] text-ink-2"
                >
                  <span>اندازهٔ فونت</span>
                  <span className="tabular-nums text-ink-3">
                    {formatNumber(draft.fontSize)}
                  </span>
                </label>
                <input
                  id="appearance-font-size"
                  data-testid="appearance-font-size"
                  type="range"
                  min={16}
                  max={160}
                  step={2}
                  value={draft.fontSize}
                  onChange={(event) =>
                    patch({ fontSize: Number(event.target.value) })
                  }
                  className="w-full accent-emerald-500"
                />
              </div>
            </div>

            <div className="space-y-3 rounded-xl border border-line bg-surface-2/25 p-3.5">
              <h4 className="text-xs font-semibold text-ink-1">رنگ‌ها و پس‌زمینه</h4>
              <div className="grid grid-cols-2 gap-2.5">
                <label className="flex items-center justify-between gap-2 rounded-lg border border-line bg-surface-2/45 px-3 py-2 text-[11px] text-ink-2">
                  <span>رنگ متن</span>
                  <span className="flex items-center gap-2">
                    <span dir="ltr" className="font-mono text-[10px] text-ink-3">
                      {draft.primaryColor}
                    </span>
                    <input
                      type="color"
                      data-testid="appearance-primary-color"
                      aria-label="رنگ متن"
                      value={draft.primaryColor}
                      onChange={(event) =>
                        patch({ primaryColor: event.target.value.toUpperCase() })
                      }
                      className="h-7 w-9 cursor-pointer rounded border border-line bg-surface-2 p-0.5"
                    />
                  </span>
                </label>
                <label className="flex items-center justify-between gap-2 rounded-lg border border-line bg-surface-2/45 px-3 py-2 text-[11px] text-ink-2">
                  <span>رنگ پس‌زمینه</span>
                  <span className="flex items-center gap-2">
                    <span dir="ltr" className="font-mono text-[10px] text-ink-3">
                      {draft.backgroundColor}
                    </span>
                    <input
                      type="color"
                      data-testid="appearance-background-color"
                      aria-label="رنگ پس‌زمینه"
                      value={draft.backgroundColor}
                      onChange={(event) =>
                        patch({ backgroundColor: event.target.value.toUpperCase() })
                      }
                      className="h-7 w-9 cursor-pointer rounded border border-line bg-surface-2 p-0.5"
                    />
                  </span>
                </label>
              </div>
              <div className="space-y-1.5">
                <label
                  htmlFor="appearance-background-opacity"
                  className="flex items-center justify-between text-[11px] text-ink-2"
                >
                  <span>پوشش پس‌زمینه</span>
                  <span className="tabular-nums text-ink-3">
                    {formatNumber(draft.backgroundOpacity)}%
                  </span>
                </label>
                <input
                  id="appearance-background-opacity"
                  data-testid="appearance-background-opacity"
                  type="range"
                  min={0}
                  max={100}
                  step={5}
                  value={draft.backgroundOpacity}
                  onChange={(event) =>
                    patch({ backgroundOpacity: Number(event.target.value) })
                  }
                  className="w-full accent-emerald-500"
                />
              </div>
            </div>

            <div className="space-y-3 rounded-xl border border-line bg-surface-2/25 p-3.5 md:col-span-2 xl:col-span-1">
              <h4 className="text-xs font-semibold text-ink-1">خط دور، سایه و جایگاه</h4>
              <div className="grid grid-cols-2 gap-3">
                <label className="flex items-center justify-between gap-2 rounded-lg border border-line bg-surface-2/45 px-3 py-2 text-[11px] text-ink-2">
                  <span>رنگ خط دور</span>
                  <input
                    type="color"
                    data-testid="appearance-outline-color"
                    aria-label="رنگ خط دور"
                    value={draft.outlineColor}
                    onChange={(event) =>
                      patch({ outlineColor: event.target.value.toUpperCase() })
                    }
                    className="h-7 w-9 cursor-pointer rounded border border-line bg-surface-2 p-0.5"
                  />
                </label>
                <div className="space-y-1">
                  <label
                    htmlFor="appearance-outline"
                    className="flex items-center justify-between text-[11px] text-ink-2"
                  >
                    <span>ضخامت خط دور</span>
                    <span className="tabular-nums text-ink-3">
                      {formatNumber(draft.outline)}
                    </span>
                  </label>
                  <input
                    id="appearance-outline"
                    data-testid="appearance-outline"
                    type="range"
                    min={0}
                    max={10}
                    step={0.5}
                    value={draft.outline}
                    onChange={(event) =>
                      patch({ outline: Number(event.target.value) })
                    }
                    className="w-full accent-emerald-500"
                  />
                </div>
              </div>

              <div className="grid grid-cols-2 gap-3">
                <div className="space-y-1">
                  <label
                    htmlFor="appearance-shadow"
                    className="flex items-center justify-between text-[11px] text-ink-2"
                  >
                    <span>سایه</span>
                    <span className="tabular-nums text-ink-3">
                      {formatNumber(draft.shadow)}
                    </span>
                  </label>
                  <input
                    id="appearance-shadow"
                    data-testid="appearance-shadow"
                    type="range"
                    min={0}
                    max={10}
                    step={1}
                    value={draft.shadow}
                    onChange={(event) =>
                      patch({ shadow: Number(event.target.value) })
                    }
                    className="w-full accent-emerald-500"
                  />
                </div>
                <div className="space-y-1">
                  <label
                    htmlFor="appearance-horizontal"
                    className="block text-[11px] text-ink-2"
                  >
                    چینش افقی
                  </label>
                  <select
                    id="appearance-horizontal"
                    data-testid="appearance-horizontal"
                    value={horizontal}
                    onChange={(event) =>
                      patch({
                        alignment: combineAlignment(
                          event.target.value as "left" | "center" | "right",
                          vertical,
                        ),
                      })
                    }
                    className="h-8 w-full rounded-lg border border-line bg-surface-2 px-2 text-[11px] text-ink-1 outline-none focus:border-accent"
                  >
                    <option value="right">راست</option>
                    <option value="center">وسط</option>
                    <option value="left">چپ</option>
                  </select>
                </div>
              </div>

              <div className="grid grid-cols-2 gap-3">
                <div className="space-y-1">
                  <label
                    htmlFor="appearance-vertical"
                    className="block text-[11px] text-ink-2"
                  >
                    جایگاه عمودی
                  </label>
                  <select
                    id="appearance-vertical"
                    data-testid="appearance-vertical"
                    value={vertical}
                    onChange={(event) =>
                      patch({
                        alignment: combineAlignment(
                          horizontal,
                          event.target.value as "bottom" | "middle" | "top",
                        ),
                      })
                    }
                    className="h-8 w-full rounded-lg border border-line bg-surface-2 px-2 text-[11px] text-ink-1 outline-none focus:border-accent"
                  >
                    <option value="bottom">پایین</option>
                    <option value="middle">وسط</option>
                    <option value="top">بالا</option>
                  </select>
                </div>
                <div className="space-y-1">
                  <label
                    htmlFor="appearance-margin-v"
                    className="flex items-center justify-between text-[11px] text-ink-2"
                  >
                    <span>فاصلهٔ عمودی</span>
                    <span className="tabular-nums text-ink-3">
                      {formatNumber(draft.marginV)}
                    </span>
                  </label>
                  <input
                    id="appearance-margin-v"
                    data-testid="appearance-margin-v"
                    type="range"
                    min={0}
                    max={240}
                    step={4}
                    value={draft.marginV}
                    onChange={(event) =>
                      patch({ marginV: Number(event.target.value) })
                    }
                    className="w-full accent-emerald-500"
                  />
                </div>
              </div>
            </div>
          </div>
        </section>

        {/* ۴) راهنما و محدودیت‌ها */}
        <div className="space-y-2 rounded-xl border border-line bg-surface-2/25 p-3.5 text-[11px] leading-5 text-ink-3">
          <p data-testid="appearance-compatibility-note">
            <span className="font-medium text-ink-2">نحوهٔ ذخیرهٔ استایل:</span>{" "}
            SRT نمی‌تواند فونت/رنگ/خط دور را حفظ کند؛ بنابراین فایل SRT فعلی و
            ویدیوی اصلی هرگز بازنویسی نمی‌شوند. خروجی ASS جدید کنار ویدیو ساخته
            می‌شود و در SoftSub برای کانتینر MKV، نسخهٔ جدید{" "}
            <span dir="ltr">.styled.mkv</span> با Track واقعی ASS و stream-copy
            ساخته می‌شود. برای MP4/MOV/WebM همان ASS صریح کنار ویدیو ذخیره
            می‌شود.
          </p>
          {hardSubCount > 0 && (
            <p
              data-testid="appearance-hardsub-note"
              className="flex items-start gap-1.5 rounded-lg border border-amber-500/25 bg-amber-500/8 px-2.5 py-2 text-amber-200/90"
            >
              <Film className="mt-0.5 size-3.5 shrink-0" aria-hidden />
              <span>
                {formatNumber(hardSubCount)} ویدیو هاردساب دارد؛ زیرنویس داخل
                تصویر حک شده و ظاهر آن از این ویرایشگر قابل تغییر نیست.
              </span>
            </p>
          )}
          {styleableItems.length === 0 && (
            <p
              data-testid="appearance-no-targets"
              className="rounded-lg border border-amber-500/25 bg-amber-500/8 px-2.5 py-2 text-amber-200/90"
            >
              در این نتیجه زیرنویس متنی قابل استایل‌دهی وجود ندارد؛ هاردساب پس از
              حک‌شدن در تصویر قابل ویرایش نیست.
            </p>
          )}
          <p className="flex items-start gap-1.5 text-[10px] text-ink-3">
            <Info className="mt-0.5 size-3 shrink-0" aria-hidden />
            پیش‌نمایش کاملاً محلی است و محتوای ویدیو/زیرنویس به هیچ سرویس بیرونی
            فرستاده نمی‌شود؛ در صورت ناسازگاری فرمت یا فونت، پیام روشن و گزینهٔ
            پخش‌کنندهٔ بیرونی نمایش داده می‌شود.
          </p>
        </div>

        {/* ۵) اعمال روی یک مورد/همه + ذخیره/بازنشانی */}
        <div className="space-y-3 rounded-xl border border-line bg-surface-2/25 p-3.5">
          <div className="flex flex-wrap items-end gap-2">
            <div className="min-w-0 flex-1 basis-64 space-y-1">
              <label
                htmlFor="appearance-target"
                className="block text-xs text-ink-2"
              >
                ویدیوی هدف برای اعمال
              </label>
              <select
                id="appearance-target"
                data-testid="appearance-target"
                value={activeTarget}
                disabled={styleableItems.length === 0 || applyBusy}
                onChange={(event) => setSelectedTarget(event.target.value)}
                className="h-9 w-full rounded-lg border border-line bg-surface-2 px-3 text-xs text-ink-1 outline-none focus:border-accent disabled:opacity-50"
              >
                {styleableItems.length === 0 ? (
                  <option value="">هیچ مورد قابل استایل‌دهی نیست</option>
                ) : (
                  styleableItems.map((item) => (
                    <option key={item.videoPath} value={item.videoPath}>
                      {appearanceTargetLabel(item)}
                    </option>
                  ))
                )}
              </select>
            </div>
            <Button
              type="button"
              className="h-9 px-3 text-xs"
              disabled={!activeTarget || applyBusy}
              loading={applyBusy}
              onClick={() => void applyTo([activeTarget])}
              data-testid="appearance-apply-one"
            >
              <Captions className="size-3.5" aria-hidden />
              اعمال روی همین ویدیو
            </Button>
            <Button
              type="button"
              variant="primary"
              className="h-9 px-3 text-xs"
              disabled={styleableItems.length === 0 || applyBusy}
              loading={applyBusy}
              onClick={() =>
                void applyTo(styleableItems.map((item) => item.videoPath))
              }
              data-testid="appearance-apply-all"
            >
              <Film className="size-3.5" aria-hidden />
              اعمال روی همه ({formatNumber(styleableItems.length)})
            </Button>
          </div>
          <p className="text-[11px] leading-5 text-ink-3">
            «اعمال روی همین ویدیو» فقط آیتم انتخاب‌شده را خروجی می‌گیرد؛ «اعمال روی
            همه» برای همهٔ ویدیوهای دارای زیرنویس متنی اجرا می‌شود. در هر دو حالت
            فایل‌های اصلی و خروجی‌های قبلی دست‌نخورده می‌مانند و خروجی جدید با نام
            شماره‌دار ساخته می‌شود.
          </p>
        </div>

        {message && (
          <div
            role={message.tone === "danger" ? "alert" : "status"}
            className={`flex items-start gap-2 rounded-lg border px-3 py-2 text-xs leading-5 ${
              message.tone === "success"
                ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-300"
                : "border-red-500/30 bg-red-500/10 text-red-300"
            }`}
          >
            {message.tone === "success" ? (
              <CheckCircle2 className="mt-0.5 size-3.5 shrink-0" aria-hidden />
            ) : (
              <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
            )}
            <span>{message.text}</span>
          </div>
        )}

        {applyResult && applyResult.items.length > 0 && (
          <div
            data-testid="appearance-apply-result"
            className="space-y-1.5 rounded-xl border border-line bg-surface-2/30 p-3"
          >
            <div className="flex flex-wrap items-center gap-2 text-[11px]">
              <span className="rounded-md bg-emerald-500/10 px-2 py-1 text-emerald-300">
                خروجی ساخته‌شده:{" "}
                {formatNumber(
                  applyResult.items.filter(
                    (item) =>
                      item.status === "assSidecar" ||
                      item.status === "styledVideo",
                  ).length,
                )}
              </span>
              <span className="rounded-md bg-amber-500/10 px-2 py-1 text-amber-300">
                ردشده:{" "}
                {formatNumber(
                  applyResult.items.filter((item) => item.status === "skipped")
                    .length,
                )}
              </span>
              <span className="rounded-md bg-red-500/10 px-2 py-1 text-red-300">
                ناموفق:{" "}
                {formatNumber(
                  applyResult.items.filter((item) => item.status === "failed")
                    .length,
                )}
              </span>
            </div>
            <div className="space-y-1">
              {applyResult.items.slice(0, 10).map((item) => (
                <div
                  key={item.videoPath}
                  data-testid="appearance-apply-item"
                  data-status={item.status}
                  className="rounded-lg border border-line/70 bg-surface-2/40 px-2.5 py-2 text-[11px] leading-5"
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <span
                      dir="ltr"
                      className="min-w-0 truncate font-mono text-ink-1"
                      title={item.videoPath}
                    >
                      {item.videoFileName}
                    </span>
                    <span className="shrink-0 text-ink-3">
                      {APPLY_STATUS_LABEL[item.status]}
                    </span>
                  </div>
                  {item.outputPath && (
                    <div
                      dir="ltr"
                      className="mt-0.5 break-all font-mono text-[10px] text-emerald-300/80"
                      title={item.outputPath}
                    >
                      {item.outputPath}
                    </div>
                  )}
                  {item.reason && (
                    <p className="mt-0.5 text-[10px] leading-4 text-ink-3">
                      {item.reason}
                    </p>
                  )}
                </div>
              ))}
              {applyResult.items.length > 10 && (
                <p className="text-[10px] text-ink-3">
                  {formatNumber(applyResult.items.length - 10)} مورد دیگر…
                </p>
              )}
            </div>
          </div>
        )}

        <div className="flex flex-wrap items-center justify-between gap-2 border-t border-line pt-3">
          <Button
            type="button"
            className="h-9 px-3 text-xs"
            onClick={resetDefaults}
            disabled={saveBusy || applyBusy}
            data-testid="appearance-reset"
          >
            <RotateCcw className="size-3.5" aria-hidden />
            بازنشانی به پیش‌فرض
          </Button>
          <Button
            type="button"
            variant="primary"
            className="h-9 px-3 text-xs"
            onClick={() => void saveDefault()}
            loading={saveBusy}
            disabled={saveBusy || applyBusy}
            data-testid="appearance-save"
          >
            <Save className="size-3.5" aria-hidden />
            ذخیره به‌عنوان پیش‌فرض
          </Button>
        </div>
      </div>
    </Modal>
  );
}
