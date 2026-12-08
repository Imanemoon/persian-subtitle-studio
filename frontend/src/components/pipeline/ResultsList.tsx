import { useEffect, useMemo, useState } from "react";
import {
  Captions,
  ChevronDown,
  Film,
  FolderOpen,
  Play,
  RotateCcw,
  Search,
  Tv,
} from "lucide-react";
import { Button } from "../ui";
import { api } from "../../lib/api";
import { faNum } from "../../lib/format";
import { fileBaseName } from "../../lib/videoFiles";
import {
  isHardsubEligible,
  isHardsubbedItem,
  isPlayableItem,
  isRedoEligible,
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

const SERIES_INITIAL_VISIBLE = 12;

interface ResultsListProps {
  items: PipelineItemSnapshot[];
  runActive: boolean;
  hardsubSelectMode: boolean;
  checked: Set<string>;
  onToggleHardsub: (path: string) => void;
  onRequestHardsub: (paths: string[]) => void;
  onSoftsub: (paths: string[]) => void;
  onImport: (item: PipelineItemSnapshot) => void;
  onRedo: (videoPath: string) => void;
  redoBusy: Set<string>;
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
  runActive,
  hardsubSelectMode,
  checked,
  onToggleHardsub,
  onRequestHardsub,
  onSoftsub,
  onImport,
  onRedo,
  redoBusy,
}: ResultsListProps) {
  const groups = useMemo(() => groupResultItems(items), [items]);
  const [expandedGroups, setExpandedGroups] = useState<Set<string>>(new Set());

  const toggleGroup = (key: string) => {
    setExpandedGroups((prev) => {
      const next = new Set(prev);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  };

  return (
    <div>
      {groups.map((group) => {
        if (group.kind === "single") {
          return (
            <ResultRow
              key={group.key}
              item={group.item}
              identity={group.identity}
              runActive={runActive}
              hardsubSelectMode={hardsubSelectMode}
              checked={checked.has(group.item.videoPath)}
              onToggleHardsub={() => onToggleHardsub(group.item.videoPath)}
              onRequestHardsub={onRequestHardsub}
              onSoftsub={onSoftsub}
              onImport={onImport}
              onRedo={onRedo}
              redoBusy={redoBusy.has(group.item.videoPath)}
            />
          );
        }

        const expanded = expandedGroups.has(group.key);
        const visible = expanded
          ? group.episodes
          : group.episodes.slice(0, SERIES_INITIAL_VISIBLE);
        const hidden = group.episodes.length - visible.length;

        return (
          <section key={group.key} className="border-b border-line/60 last:border-0">
            <div className="flex flex-wrap items-center justify-between gap-2 border-b border-line/50 bg-surface-2/35 px-5 py-3">
              <div className="flex min-w-0 items-center gap-2.5">
                <span className="flex size-8 shrink-0 items-center justify-center rounded-lg bg-surface-2 text-accent-strong">
                  <Tv className="size-4" />
                </span>
                <div className="min-w-0">
                  <h3 className="truncate text-sm font-semibold text-ink-1">
                    {group.showName}
                  </h3>
                  <p className="mt-0.5 text-[11px] text-ink-3">
                    {seasonLabel(group.season)} · {faNum(group.episodes.length)} قسمت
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
                  onToggleHardsub={() => onToggleHardsub(entry.item.videoPath)}
                  onRequestHardsub={onRequestHardsub}
                  onSoftsub={onSoftsub}
                  onImport={onImport}
                  onRedo={onRedo}
                  redoBusy={redoBusy.has(entry.item.videoPath)}
                />
              ))}
            </div>
            {hidden > 0 && (
              <button
                onClick={() => toggleGroup(group.key)}
                className="w-full border-t border-line/50 px-5 py-2.5 text-center text-[11px] text-ink-3 transition-colors hover:bg-surface-2/40 hover:text-ink-1"
              >
                نمایش {faNum(hidden)} قسمت دیگر
              </button>
            )}
            {expanded && group.episodes.length > SERIES_INITIAL_VISIBLE && (
              <button
                onClick={() => toggleGroup(group.key)}
                className="w-full border-t border-line/50 px-5 py-2.5 text-center text-[11px] text-ink-3 transition-colors hover:bg-surface-2/40 hover:text-ink-1"
              >
                نمایش کمتر
              </button>
            )}
          </section>
        );
      })}
    </div>
  );
}

type RowMessage = { tone: "success" | "danger"; text: string };

function ResultRow({
  item,
  identity,
  runActive,
  hardsubSelectMode,
  checked,
  onToggleHardsub,
  onRequestHardsub,
  onSoftsub,
  onImport,
  onRedo,
  redoBusy,
}: {
  item: PipelineItemSnapshot;
  identity: EpisodeIdentity | null;
  runActive: boolean;
  hardsubSelectMode: boolean;
  checked: boolean;
  onToggleHardsub: () => void;
  onRequestHardsub: (paths: string[]) => void;
  onSoftsub: (paths: string[]) => void;
  onImport: (item: PipelineItemSnapshot) => void;
  onRedo: (videoPath: string) => void;
  redoBusy: boolean;
}) {
  const [message, setMessage] = useState<RowMessage | null>(null);
  const [extractedPath, setExtractedPath] = useState<string | null>(null);
  const [subtitleBusy, setSubtitleBusy] = useState(false);
  const state = itemProcessingState(item);
  const detail = item.outcome?.kind ? outcomeDetailText(item) : null;
  const reason =
    item.stageStatus.kind === "failed" || item.stageStatus.kind === "skipped"
      ? item.stageStatus.reason
      : null;
  const active = item.stageStatus.kind === "inProgress";
  const playable = isPlayableItem(item);
  const hardsubbable = isHardsubEligible(item);
  const redoEligible = isRedoEligible(item);
  const softsubEligible = isHardsubbedItem(item);
  const recovery = recoveryActions(item.recovery);
  const access = extractedPath
    ? ({ kind: "open", path: extractedPath } as const)
    : subtitleAccess(item);
  const locationPath = extractedPath ?? resultLocationPath(item);
  const hasSubtitle =
    extractedPath !== null ||
    existingSubtitlePath(item) !== null ||
    item.outcome?.kind === "softSubbed" ||
    item.outcome?.kind === "hardsubbed";
  const hasDetails =
    Boolean(detail) ||
    Boolean(reason) ||
    Boolean(locationPath) ||
    (hardsubbable && !runActive) ||
    (softsubEligible && !runActive) ||
    (redoEligible && !runActive) ||
    item.importedSubtitle != null ||
    (item.sidecarConflicts?.length ?? 0) > 0;

  useEffect(() => {
    if (message?.tone !== "success") return;
    const timer = window.setTimeout(() => setMessage(null), 5_000);
    return () => window.clearTimeout(timer);
  }, [message]);

  const play = async () => {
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
    <details className="group border-b border-line/50 last:border-0">
      <summary className="flex cursor-pointer list-none items-center gap-3 px-5 py-3.5 transition-colors hover:bg-surface-2/35">
        {hardsubSelectMode && hardsubbable && !runActive && (
          <input
            type="checkbox"
            className="size-4 shrink-0 accent-emerald-500"
            checked={checked}
            onClick={(event) => {
              event.stopPropagation();
              event.preventDefault();
            }}
            onChange={onToggleHardsub}
            aria-label={`انتخاب ${item.videoFileName} برای زیرنویس روی تصویر`}
          />
        )}

        {identity ? (
          <span className="flex w-16 shrink-0 justify-center rounded-md bg-surface-2 px-1.5 py-1 text-center text-[11px] font-semibold text-ink-2">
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
          {active && (
            <span className="mt-1.5 block h-0.5 overflow-hidden rounded-full bg-zinc-800">
              <span className="block h-full w-1/3 animate-progress rounded-full bg-sky-400/70" />
            </span>
          )}
        </span>

        <span
          className={`max-w-44 shrink-0 truncate rounded-md px-2.5 py-1 text-[11px] ${CHIP[state.tone]}`}
          title={state.label}
        >
          {state.label}
        </span>

        {playable && (
          <Button
            className="h-8 shrink-0 gap-1.5 border-accent/20 bg-accent/10 px-3 text-xs font-semibold text-accent-strong hover:bg-accent/15"
            onClick={(event) => {
              event.stopPropagation();
              event.preventDefault();
              void play();
            }}
            title="پخش ویدیو با پخش‌کنندهٔ پیش‌فرض ویندوز"
          >
            <Play className="size-3.5" />
            پخش
          </Button>
        )}

        {access && (
          <Button
            className="hidden h-8 shrink-0 gap-1.5 px-2.5 text-[11px] sm:flex"
            disabled={subtitleBusy}
            loading={subtitleBusy}
            onClick={(event) => {
              event.stopPropagation();
              event.preventDefault();
              void openSubtitle();
            }}
            title={
              access.kind === "open"
                ? "نمایش زیرنویس در Explorer"
                : "استخراج زیرنویس از ویدیو و آماده‌سازی آن کنار فایل"
            }
          >
            <Captions className="size-3.5" />
            {access.kind === "open" ? "زیرنویس" : "استخراج زیرنویس"}
          </Button>
        )}

        {hasDetails && (
          <ChevronDown className="size-4 shrink-0 text-ink-3 transition-transform group-open:rotate-180" />
        )}
      </summary>

      {recovery.length > 0 && (
        <div className="flex flex-wrap items-center gap-2 border-t border-line/40 bg-amber-500/5 px-5 py-2.5 ps-12">
          <p className="min-w-0 flex-1 text-[11px] leading-5 text-ink-2">
            {item.recovery?.message}
          </p>
          {recovery.includes("internetSearch") && (
            <Button
              className="h-7 shrink-0 px-2.5 text-[11px]"
              onClick={(event) => {
                event.stopPropagation();
                void openInternetSearch();
              }}
              title="صفحهٔ جست‌وجوی قابل‌ویرایش در Chrome — جست‌وجو فقط با تأیید شما ارسال می‌شود"
            >
              <Search className="size-3.5" />
              جست‌وجو در اینترنت
            </Button>
          )}
          {recovery.includes("importSubtitle") && (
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
          className={`border-t px-5 py-2 text-[11px] leading-5 ps-12 ${
            message.tone === "danger"
              ? "border-red-500/20 bg-red-500/5 text-red-300"
              : "border-line/40 bg-surface-2/30 text-ink-2"
          }`}
        >
          {message.text}
        </div>
      )}

      {hasDetails && (
        <div className="space-y-2 border-t border-line/40 bg-surface-2/20 px-5 py-3 ps-12">
          <div className="flex flex-wrap gap-1.5">
            {locationPath && (
              <Button
                className="h-7 px-2.5 text-[11px]"
                onClick={(event) => {
                  event.stopPropagation();
                  void revealLocation();
                }}
                title="باز کردن محل خروجی در Explorer"
              >
                <FolderOpen className="size-3.5" />
                محل خروجی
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
                زیرنویس روی تصویر
              </Button>
            )}
            {!runActive && softsubEligible && (
              <Button
                className="h-7 px-2.5 text-[11px]"
                onClick={(event) => {
                  event.stopPropagation();
                  onSoftsub([item.videoPath]);
                }}
                title="دانلود یا انتخاب فایل زیرنویس همراه — هم‌نام کنار ویدیو"
              >
                <Captions className="size-3.5" />
                زیرنویس همراه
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
          {detail && <p className="text-[11px] leading-5 text-ink-3">{detail}</p>}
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
    case "hardsubbed":
      return "زیرنویس داخل تصویر حک شده است.";
    case "outputConflict": {
      const name = fileBaseName(outcome.preservedPath);
      return name ? `فایل موجود حفظ شد: ${name}` : "فایل موجود حفظ شد.";
    }
    case "keyStoreUnavailable":
      return "دسترسی به منبع ممکن نشد.";
    case "skipped":
    case "failed":
    case "unchangedLowQuality":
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
