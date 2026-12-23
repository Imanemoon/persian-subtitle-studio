import { memo, useEffect, useMemo, useState } from "react";
import {
  Captions,
  ChevronDown,
  Film,
  FolderOpen,
  Play,
  RotateCcw,
  Search,
  Tv,
  Type,
} from "lucide-react";
import { Button } from "../ui";
import { api } from "../../lib/api";
import {
  isAppearanceEditableItem,
  isHardSubItem,
} from "../../lib/appearance";
import { formatNumber } from "../../lib/format";
import { fileBaseName } from "../../lib/videoFiles";
import {
  isHardsubEligible,
  isPlayableItem,
  isRedoEligible,
  isRetryEligible,
  itemProcessingState,
  recoveryActions,
  type ProcessingTone,
} from "../../lib/processing";
import {
  episodeLabel,
  existingSubtitlePath,
  groupResultItems,
  resultLocationPath,
  seasonLabel,
  subtitleAccess,
  type EpisodeIdentity,
} from "../../lib/results";
import type { PipelineItemSnapshot } from "../../types/pipeline";

/** حداقل تعداد ردیف در نمای جمع‌شده — بقیه با «نمایش بیشتر» باز می‌شوند. */
const COLLAPSED_VISIBLE = 5;

interface ResultsListProps {
  items: PipelineItemSnapshot[];
  /** شناسهٔ اجرای جاری — با شروع اجرای تازه، نمای جمع‌شده بازنشانی می‌شود. */
  runId?: string;
  runActive: boolean;
  hardsubSelectMode: boolean;
  checked: Set<string>;
  onToggleHardsub: (path: string) => void;
  onRequestHardsub: (paths: string[]) => void;
  onImport: (item: PipelineItemSnapshot) => void;
  onRedo: (videoPath: string) => void;
  redoBusy: Set<string>;
  onRetry: (videoPath: string) => void;
  retryBusy: Set<string>;
  onAppearance?: (videoPath: string) => void;
  onPlayInternal?: (videoPath: string) => void;
}

const CHIP: Record<ProcessingTone, string> = {
  success: "bg-emerald-500/10 text-emerald-400",
  warn: "bg-amber-500/10 text-amber-400",
  danger: "bg-red-500/10 text-red-400",
  info: "bg-sky-500/10 text-sky-400",
  neutral: "bg-zinc-800/60 text-ink-3",
};

const DOT: Record<ProcessingTone, string> = {
  success: "bg-emerald-400",
  warn: "bg-amber-400",
  danger: "bg-red-400",
  info: "animate-pulse bg-sky-400",
  neutral: "bg-zinc-600",
};

/**
 * نتایج پردازش — سریال‌ها بر اساس فصل/قسمت گروه می‌شوند، فیلم‌ها تکی
 * می‌مانند و ترتیب قسمت‌ها همیشه عددی است. هر ردیف فقط اقدام‌های معتبر
 * خودش را نشان می‌دهد.
 */
export function ResultsList({
  items,
  runId,
  runActive,
  hardsubSelectMode,
  checked,
  onToggleHardsub,
  onRequestHardsub,
  onImport,
  onRedo,
  redoBusy,
  onRetry,
  retryBusy,
  onAppearance,
  onPlayInternal,
}: ResultsListProps) {
  const groups = useMemo(() => groupResultItems(items), [items]);
  const [listExpanded, setListExpanded] = useState(false);

  // هر اجرای تازه با نمای جمع‌شده شروع می‌شود؛ گسترش دستی هنگام
  // به‌روزرسانی آیتم‌ها/پایان همان اجرا حفظ می‌شود.
  useEffect(() => {
    setListExpanded(false);
  }, [runId]);

  const visiblePaths = useMemo(() => {
    if (listExpanded || items.length <= COLLAPSED_VISIBLE) return null;
    const ordered = groups.flatMap((group) =>
      group.kind === "single"
        ? [group.item.videoPath]
        : group.episodes.map((entry) => entry.item.videoPath),
    );
    return new Set(ordered.slice(0, COLLAPSED_VISIBLE));
  }, [groups, items.length, listExpanded]);

  return (
    <div>
      {groups.map((group) => {
        if (group.kind === "single") {
          if (visiblePaths && !visiblePaths.has(group.item.videoPath)) return null;
          return (
            <ResultRow
              key={group.key}
              item={group.item}
              identity={group.identity}
              runActive={runActive}
              hardsubSelectMode={hardsubSelectMode}
              checked={checked.has(group.item.videoPath)}
              onToggleHardsub={onToggleHardsub}
              onRequestHardsub={onRequestHardsub}
              onImport={onImport}
              onRedo={onRedo}
              redoBusy={redoBusy.has(group.item.videoPath)}
              onRetry={onRetry}
              retryBusy={retryBusy.has(group.item.videoPath)}
              onAppearance={onAppearance}
              onPlayInternal={onPlayInternal}
            />
          );
        }

        const visible = visiblePaths
          ? group.episodes.filter((entry) => visiblePaths.has(entry.item.videoPath))
          : group.episodes;
        if (visible.length === 0) return null;

        return (
          <section key={group.key} className="border-b border-line/60 last:border-0">
            <div className="flex flex-wrap items-center justify-between gap-2 border-b border-line/50 bg-surface-2/35 px-4 py-3 sm:px-5">
              <div className="flex min-w-0 items-center gap-2.5">
                <span className="flex size-8 shrink-0 items-center justify-center rounded-lg bg-surface-2 text-accent-strong">
                  <Tv className="size-4" />
                </span>
                <div className="min-w-0">
                  <h3 className="truncate text-sm font-semibold text-ink-1">
                    {group.showName}
                  </h3>
                  <p className="mt-0.5 text-[11px] text-ink-3">
                    {seasonLabel(group.season)} · {formatNumber(group.episodes.length)} قسمت
                  </p>
                </div>
              </div>
            </div>
            <div>
              {visible.map((entry) => (
                <ResultRow
                  key={entry.item.videoPath}
                  item={entry.item}
                  identity={entry.identity}
                  runActive={runActive}
                  hardsubSelectMode={hardsubSelectMode}
                  checked={checked.has(entry.item.videoPath)}
                  onToggleHardsub={onToggleHardsub}
                  onRequestHardsub={onRequestHardsub}
                  onImport={onImport}
                  onRedo={onRedo}
                  redoBusy={redoBusy.has(entry.item.videoPath)}
                  onRetry={onRetry}
                  retryBusy={retryBusy.has(entry.item.videoPath)}
                  onAppearance={onAppearance}
                  onPlayInternal={onPlayInternal}
                />
              ))}
            </div>
          </section>
        );
      })}
      {items.length > COLLAPSED_VISIBLE && (
        <button
          type="button"
          onClick={() => setListExpanded((expanded) => !expanded)}
          className="w-full border-t border-line/50 px-4 py-2.5 text-center text-[11px] text-ink-3 transition-colors hover:bg-surface-2/40 hover:text-ink-1 sm:px-5"
        >
          {listExpanded ? "نمایش کمتر" : "نمایش بیشتر"}
        </button>
      )}
    </div>
  );
}

type RowMessage = { tone: "success" | "danger"; text: string };

interface ResultRowProps {
  item: PipelineItemSnapshot;
  identity: EpisodeIdentity | null;
  runActive: boolean;
  hardsubSelectMode: boolean;
  checked: boolean;
  onToggleHardsub: (videoPath: string) => void;
  onRequestHardsub: (paths: string[]) => void;
  onImport: (item: PipelineItemSnapshot) => void;
  onRedo: (videoPath: string) => void;
  redoBusy: boolean;
  onRetry: (videoPath: string) => void;
  retryBusy: boolean;
  onAppearance?: (videoPath: string) => void;
  onPlayInternal?: (videoPath: string) => void;
}

function ResultRowComponent({
  item,
  identity,
  runActive,
  hardsubSelectMode,
  checked,
  onToggleHardsub,
  onRequestHardsub,
  onImport,
  onRedo,
  redoBusy,
  onRetry,
  retryBusy,
  onAppearance,
  onPlayInternal,
}: ResultRowProps) {
  const [message, setMessage] = useState<RowMessage | null>(null);
  const [extractedPath, setExtractedPath] = useState<string | null>(null);
  const [subtitleBusy, setSubtitleBusy] = useState(false);
  const state = itemProcessingState(item);
  const detail = item.outcome?.kind ? outcomeDetailText(item) : null;
  const technicalOutcomeDetail =
    item.outcome?.kind === "unchangedLowQuality"
      ? item.outcome.reason ?? null
      : null;
  const reason =
    item.stageStatus.kind === "failed" || item.stageStatus.kind === "skipped"
      ? item.stageStatus.reason
      : null;
  const playable = isPlayableItem(item);
  const hardsubbable = isHardsubEligible(item);
  const redoEligible = isRedoEligible(item);
  const retryEligible = isRetryEligible(item);
  const appearanceEditable = isAppearanceEditableItem(item);
  const hardsubLocked = isHardSubItem(item);
  const recovery = recoveryActions(item.recovery);
  const primaryRecovery = recovery.includes("importSubtitle")
    ? "importSubtitle"
    : recovery.includes("internetSearch")
      ? "internetSearch"
      : null;
  const access = extractedPath
    ? ({ kind: "open", path: extractedPath } as const)
    : subtitleAccess(item);
  const locationPath = extractedPath ?? resultLocationPath(item);
  const hasSubtitle =
    extractedPath !== null ||
    existingSubtitlePath(item) !== null ||
    item.outcome?.kind === "softSubbed";
  const hasDetails =
    Boolean(detail) ||
    Boolean(reason) ||
    Boolean(locationPath) ||
    (hardsubbable && !runActive) ||
    (redoEligible && !runActive) ||
    (retryEligible && !runActive) ||
    (appearanceEditable && !runActive && onAppearance !== undefined) ||
    hardsubLocked ||
    item.importedSubtitle != null ||
    (item.sidecarConflicts?.length ?? 0) > 0;

  useEffect(() => {
    if (message?.tone !== "success") return;
    const timer = window.setTimeout(() => setMessage(null), 5_000);
    return () => window.clearTimeout(timer);
  }, [message]);

  const play = async () => {
    if (onPlayInternal) {
      onPlayInternal(item.videoPath);
      return;
    }
    try {
      await api.playVideo(item.videoPath);
      setMessage(null);
    } catch (error) {
      setMessage({ tone: "danger", text: `پخش ممکن نشد: ${errorText(error)}` });
    }
  };

  const openSubtitle = async () => {
    if (!access || subtitleBusy) return;
    setSubtitleBusy(true);
    try {
      if (access.kind === "open") {
        await api.revealInStorage(access.path);
        setMessage(null);
      } else {
        await api.extractSyncedSubtitle(access.videoPath);
        setExtractedPath(access.targetPath);
        setMessage({
          tone: "success",
          text: "زیرنویس آماده شد؛ برای نمایش دوباره روی «زیرنویس» بزنید.",
        });
      }
    } catch (error) {
      setMessage({ tone: "danger", text: errorText(error) });
    } finally {
      setSubtitleBusy(false);
    }
  };

  const revealLocation = async () => {
    if (!locationPath) return;
    try {
      await api.revealInStorage(locationPath);
      setMessage(null);
    } catch (error) {
      setMessage({
        tone: "danger",
        text: `باز کردن محل خروجی ممکن نشد: ${errorText(error)}`,
      });
    }
  };

  const openInternetSearch = async () => {
    setMessage({ tone: "success", text: "در حال آماده‌سازی جست‌وجو…" });
    try {
      const outcome = await api.openInternetSearch(item.videoPath);
      setMessage({
        tone: "success",
        text: `${outcome.message} — «${outcome.query}»`,
      });
    } catch (error) {
      setMessage({
        tone: "danger",
        text: `آماده‌سازی جست‌وجو ناموفق بود: ${errorText(error)}`,
      });
    }
  };

  return (
    <details className="result-row group border-b border-line/50 last:border-0">
      <summary className="flex cursor-pointer list-none items-center gap-2 px-4 py-3 transition-colors hover:bg-surface-2/35 sm:gap-3 sm:px-5 sm:py-3.5">
        {hardsubSelectMode && hardsubbable && !runActive && (
          <input
            type="checkbox"
            className="size-4 shrink-0 accent-emerald-500"
            checked={checked}
            onClick={(event) => {
              // فقط کلیک را به summary نرسان؛ preventDefault باعث می‌شد مرورگر
              // حالت checked را برگرداند و انتخاب یک ردیف عقب‌تر دیده شود.
              event.stopPropagation();
            }}
            onChange={() => onToggleHardsub(item.videoPath)}
            aria-label={`انتخاب ${item.videoFileName} برای هاردساب`}
          />
        )}

        {identity ? (
          <span className="flex w-14 shrink-0 justify-center rounded-md bg-surface-2 px-1.5 py-1 text-center text-[11px] font-semibold text-ink-2 sm:w-16">
            {episodeLabel(identity)}
          </span>
        ) : (
          <span className="flex size-8 shrink-0 items-center justify-center rounded-lg bg-surface-2 text-ink-3">
            <Film className="size-4" />
          </span>
        )}

        <span className={`size-2 shrink-0 rounded-full ${DOT[state.tone]}`} />

        <span className="min-w-0 flex-1">
          <span className="flex min-w-0 items-center gap-1.5">
            <span
              dir="ltr"
              className="block min-w-0 flex-1 truncate text-start text-sm text-ink-1"
              title={item.videoPath}
            >
              {item.videoFileName}
            </span>
            {hasSubtitle && (
              <Captions
                className="size-3.5 shrink-0 text-emerald-400/80"
                aria-label="زیرنویس آماده است"
              />
            )}
          </span>
        </span>

        <span
          className={`max-w-24 shrink-0 truncate rounded-md px-2 py-1 text-[11px] sm:max-w-44 sm:px-2.5 ${CHIP[state.tone]}`}
          title={state.label}
          aria-label={`وضعیت: ${state.label}`}
        >
          {state.label}
        </span>

        {primaryRecovery && (
          <Button
            type="button"
            variant={primaryRecovery === "importSubtitle" ? "primary" : undefined}
            className="h-8 shrink-0 gap-1 px-2 text-[11px]"
            onClick={(event) => {
              event.stopPropagation();
              event.preventDefault();
              if (primaryRecovery === "importSubtitle") onImport(item);
              else void openInternetSearch();
            }}
            aria-label={
              primaryRecovery === "importSubtitle"
                ? "افزودن زیرنویس"
                : "جست‌وجو در اینترنت"
            }
            title={
              primaryRecovery === "importSubtitle"
                ? "افزودن زیرنویس برای این ویدیو"
                : "باز کردن جست‌وجوی قابل‌ویرایش در مرورگر"
            }
          >
            {primaryRecovery === "importSubtitle" ? (
              <Captions className="size-3.5" aria-hidden />
            ) : (
              <Search className="size-3.5" aria-hidden />
            )}
            <span>
              {primaryRecovery === "importSubtitle" ? "افزودن" : "جست‌وجو"}
            </span>
          </Button>
        )}

        {playable && (
          <Button
            className="h-8 w-8 shrink-0 border-accent/20 bg-accent/10 px-0 text-accent-strong hover:bg-accent/15"
            onClick={(event) => {
              event.stopPropagation();
              event.preventDefault();
              void play();
            }}
            aria-label="پخش"
            title="پخش در پخش‌کنندهٔ داخلی"
          >
            <Play className="size-3.5" aria-hidden />
          </Button>
        )}

        {access && (
          <Button
            className="hidden h-8 w-8 shrink-0 px-0 sm:flex"
            disabled={subtitleBusy}
            loading={subtitleBusy}
            onClick={(event) => {
              event.stopPropagation();
              event.preventDefault();
              void openSubtitle();
            }}
            aria-label={
              access.kind === "open" ? "زیرنویس" : "استخراج زیرنویس"
            }
            title={
              access.kind === "open"
                ? "نمایش زیرنویس در پوشهٔ فایل"
                : "استخراج زیرنویس از ویدیو و آماده‌سازی آن کنار فایل"
            }
          >
            {!subtitleBusy && <Captions className="size-3.5" aria-hidden />}
          </Button>
        )}

        {hasDetails && (
          <ChevronDown className="size-4 shrink-0 text-ink-3 transition-transform group-open:rotate-180" />
        )}
      </summary>

      {recovery.length > 0 && (
        <div className="flex flex-wrap items-center gap-2 border-t border-line/40 bg-amber-500/5 px-4 py-2.5 ps-7 sm:px-5 sm:ps-12">
          <p className="min-w-0 flex-1 text-[11px] leading-5 text-ink-2">
            {item.recovery?.message}
          </p>
          {recovery.includes("internetSearch") &&
            primaryRecovery !== "internetSearch" && (
            <Button
              className="h-7 shrink-0 px-2.5 text-[11px]"
              onClick={(event) => {
                event.stopPropagation();
                void openInternetSearch();
              }}
              title="باز کردن صفحهٔ جست‌وجوی قابل‌ویرایش در مرورگر — جست‌وجو فقط با تأیید شما ارسال می‌شود"
            >
              <Search className="size-3.5" />
              جست‌وجو در اینترنت
            </Button>
          )}
          {recovery.includes("importSubtitle") &&
            primaryRecovery !== "importSubtitle" && (
            <Button
              variant="primary"
              className="h-7 shrink-0 px-2.5 text-[11px]"
              onClick={(event) => {
                event.stopPropagation();
                onImport(item);
              }}
              title="افزودن فایل، پوشه یا ZIP زیرنویس برای همین قسمت"
            >
              <Captions className="size-3.5" />
              افزودن زیرنویس
            </Button>
          )}
        </div>
      )}

      {message && (
        <div
          role={message.tone === "danger" ? "alert" : "status"}
          className={`border-t px-4 py-2 text-[11px] leading-5 ps-7 sm:px-5 sm:ps-12 ${
            message.tone === "danger"
              ? "border-red-500/20 bg-red-500/5 text-red-300"
              : "border-line/40 bg-surface-2/30 text-ink-2"
          }`}
        >
          {message.text}
        </div>
      )}

      {hasDetails && (
        <div className="space-y-2 border-t border-line/40 bg-surface-2/20 px-4 py-3 ps-7 sm:px-5 sm:ps-12">
          <div className="flex flex-wrap gap-1.5">
            {locationPath && (
              <Button
                className="h-8 w-8 px-0"
                onClick={(event) => {
                  event.stopPropagation();
                  void revealLocation();
                }}
                aria-label="محل خروجی"
                title="باز کردن پوشهٔ فایل در ویرایشگر فایل ویندوز"
              >
                <FolderOpen className="size-3.5" aria-hidden />
              </Button>
            )}
            {!runActive && hardsubbable && (
              <Button
                className="h-7 px-2.5 text-[11px]"
                onClick={(event) => {
                  event.stopPropagation();
                  onRequestHardsub([item.videoPath]);
                }}
                title="حک کردن زیرنویس داخل تصویر — خروجی فایل جدید کنار ویدیو"
              >
                <Film className="size-3.5" />
                هاردساب
              </Button>
            )}
            {!runActive && retryEligible && (
              <Button
                className="h-7 px-2.5 text-[11px]"
                disabled={retryBusy}
                loading={retryBusy}
                onClick={(event) => {
                  event.stopPropagation();
                  onRetry(item.videoPath);
                }}
                title="اجرای دوبارهٔ فقط این آیتم ناموفق — موارد موفق و خروجی‌هایشان دست‌نخورده می‌مانند"
              >
                <RotateCcw className="size-3.5" />
                تلاش دوباره
              </Button>
            )}
            {!runActive && appearanceEditable && onAppearance && (
              <Button
                className="h-7 px-2.5 text-[11px]"
                onClick={(event) => {
                  event.stopPropagation();
                  onAppearance(item.videoPath);
                }}
                title="تنظیم ظاهر زیرنویس این ویدیو — پیش‌نمایش زنده و خروجی ASS یا MKV استایل‌دار"
              >
                <Type className="size-3.5" aria-hidden />
                ظاهر زیرنویس
              </Button>
            )}
            {!runActive && redoEligible && (
              <Button
                className="h-7 px-2.5 text-[11px]"
                disabled={redoBusy}
                loading={redoBusy}
                onClick={(event) => {
                  event.stopPropagation();
                  onRedo(item.videoPath);
                }}
                title="زیرنویس فعلی حذف و زیرنویس تازه دانلود و از اول سینک می‌شود"
              >
                <RotateCcw className="size-3.5" />
                تنظیم دوباره
              </Button>
            )}
          </div>
          {detail && (
            <p
              data-testid="result-outcome-detail"
              title={technicalOutcomeDetail ?? undefined}
              className="text-[11px] leading-5 text-ink-3"
            >
              {detail}
            </p>
          )}
          {hardsubLocked && (
            <p
              data-testid="hardsub-appearance-locked"
              className="text-[11px] leading-5 text-ink-3"
            >
              زیرنویس این ویدیو داخل تصویر حک شده است؛ ظاهر آن از ویرایشگر «ظاهر
              زیرنویس» قابل تغییر نیست.
            </p>
          )}
          {item.hardsubProvenance === "group" && (
            <p
              data-testid="hardsub-group-provenance"
              className="text-[11px] leading-5 text-ink-3"
            >
              این قسمت بر پایهٔ تأیید سه نمونهٔ مستقل از همین گروه/نسخهٔ انتشار
              هاردساب شناسایی شد؛ تشخیص تصویری جداگانه‌ای برای این فایل اجرا نشد.
            </p>
          )}
          {item.hardsubProvenance === "filename" && (
            <p
              data-testid="hardsub-filename-provenance"
              className="text-[11px] leading-5 text-ink-3"
            >
              این نتیجه از نشانهٔ صریح و قابل‌اعتماد نام فایل (HardSub/Hardsubbed)
              تأیید شده است، نه از تشخیص تصویری جداگانهٔ همین ویدیو.
            </p>
          )}
          {reason && <p className="text-[11px] leading-5 text-ink-3">{reason}</p>}
          {item.importedSubtitle && (
            <p
              className={
                item.importedSubtitle.status === "matched"
                  ? "text-[11px] leading-5 text-emerald-300/90"
                  : "text-[11px] leading-5 text-amber-300/90"
              }
            >
              {item.importedSubtitle.status === "matched"
                ? `زیرنویس واردشده استفاده شد: ${fileBaseName(item.importedSubtitle.source)}`
                : `زیرنویس واردشده مبهم بود — ${item.importedSubtitle.reason ?? "بدون تطبیق خودکار"}`}
            </p>
          )}
          {item.sidecarConflicts?.map((conflict, index) => (
            <p key={index} className="text-[11px] leading-5 text-ink-3">
              فایل موجود حفظ شد: {fileBaseName(conflict.path)} — {conflict.reason}
            </p>
          ))}
        </div>
      )}
    </details>
  );
}

/**
 * ردیف‌ها با دادهٔ واقعی خودشان مقایسه می‌شوند؛ callbackهای نازک والد
 * (که هر رندر بازساخته می‌شوند ولی فقط setter/API پایدار صدا می‌زنند) باعث
 * رندر مجدد صدها ردیف هنگام انتخاب یک قسمت یا بازشدن مودال نمی‌شوند.
 */
const ResultRow = memo(
  ResultRowComponent,
  (previous: ResultRowProps, next: ResultRowProps) =>
    previous.item === next.item &&
    previous.identity === next.identity &&
    previous.runActive === next.runActive &&
    previous.hardsubSelectMode === next.hardsubSelectMode &&
    previous.checked === next.checked &&
    previous.redoBusy === next.redoBusy &&
    previous.retryBusy === next.retryBusy &&
    (previous.onAppearance !== undefined) === (next.onAppearance !== undefined) &&
    (previous.onPlayInternal !== undefined) ===
      (next.onPlayInternal !== undefined),
);

function outcomeDetailText(item: PipelineItemSnapshot): string | null {
  const outcome = item.outcome;
  if (!outcome) return null;
  switch (outcome.kind) {
    case "synced": {
      const name = fileBaseName(outcome.outputPath);
      return name ? `زیرنویس خروجی: ${name}` : null;
    }
    case "softSubbed":
      return "زیرنویس داخل ویدیو قرار گرفته است.";
    case "subtitleImported": {
      const name = fileBaseName(outcome.outputPath);
      return name ? `زیرنویس افزوده‌شده: ${name}` : "زیرنویس افزوده شد.";
    }
    case "hardsubbed":
      return "زیرنویس به تصویر چسبیده و قابل غیرفعال‌کردن یا تغییر نیست.";
    case "outputConflict": {
      const name = fileBaseName(outcome.preservedPath);
      return name ? `فایل موجود حفظ شد: ${name}` : "فایل موجود حفظ شد.";
    }
    case "keyStoreUnavailable":
      return `دسترسی به منبع ممکن نشد: ${outcome.reason}`;
    case "skipped":
    case "failed":
      return outcome.reason ?? null;
    case "unchangedLowQuality":
      return "اطمینان همگام‌سازی خودکار کافی نبود؛ زمان‌بندی زیرنویس تغییر نکرد و ویدیو دست‌نخورده ماند. اگر زیرنویس با تصویر هم‌زمان نیست، آن را بررسی یا جایگزین کن.";
    case "needsReview":
      return outcome.reason ?? null;
    default:
      return null;
  }
}

function errorText(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return String(error);
}
