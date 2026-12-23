import { lazy, Suspense, useEffect, useMemo, useState } from "react";
import {
  AlertTriangle,
  ArrowLeft,
  Captions,
  CheckCircle2,
  ChevronDown,
  Film,
  FolderOpen,
  Info,
  Loader2,
  Square,
  Timer,
  Type,
  X,
  XCircle,
} from "lucide-react";
import { Button, Card, Modal } from "../ui";
import { MediaIdentityCard } from "./MediaIdentityCard";
import { ResultsList } from "./ResultsList";
import { GlobalRecoveryPanel } from "./GlobalRecoveryPanel";
import { SubtitleAppearanceModal } from "./SubtitleAppearanceModal";
import { shouldShowGlobalRecovery, normalizeSubtitleAppearance } from "../../lib/appearance";
import { useAppData } from "../../hooks/useAppData";
import { usePipeline } from "../../hooks/usePipeline";
import { useHardsub } from "../../hooks/useHardsub";
import { useStageEta } from "../../hooks/useStageEta";
import { usePriorRunEta } from "../../hooks/usePriorRunEta";
import { useMediaMetadata } from "../../hooks/useMediaMetadata";
import { ask } from "@tauri-apps/plugin-dialog";
import { listen } from "@tauri-apps/api/event";
import { useTaskFocus } from "../../hooks/useTaskFocus";
import { api, type SubtitleImportItem } from "../../lib/api";
import {
  DECISION_KIND_TEXT,
  friendlyStageLabel,
  optionDetail,
  optionLabel,
} from "../../lib/pipeline";
import { isHardsubEligible } from "../../lib/processing";
import { completionOverview, type CompletionTone } from "../../lib/results";
import { formatStageEta } from "../../lib/eta";
import { runProgress } from "../../lib/progress";
import { formatDuration, formatNumber } from "../../lib/format";
import { fileBaseName } from "../../lib/videoFiles";
import type {
  PipelineItemSnapshot,
  PipelineStatus,
  PipelineSummary,
  SearchHint,
} from "../../types/pipeline";
import type { HardsubPlan } from "../../types/hardsub";
import type { OpsProgress, PageId } from "../../types";

const LazyVideoPlayerModal = lazy(() =>
  import("./VideoPlayerModal").then((module) => ({
    default: module.VideoPlayerModal,
  })),
);

/**
 * نمای اجرای pipeline — همهٔ داده‌ها از بک‌اند می‌آید؛ هیچ درصد یا موفقیتی
 * ساختگی نیست. تمرکز این نما: «الان چه خبر است؟» و «چه چیزی از من می‌خواهد؟»
 */
export function PipelinePanel({
  onNavigate,
}: {
  onNavigate: (page: PageId) => void;
}) {
  const {
    snapshot,
    items,
    decision,
    summary,
    runActive,
    busy,
    actionError,
    resolveDecision,
    cancelPipeline,
    dismissSummary,
    applyImportedSubtitle,
    retryFailedItem,
    activePaths,
  } = usePipeline();
  const { settings } = useAppData();
  const { startHardsub } = useHardsub();
  /** راهنمای پایان جست‌وجو — snapshot حین اجرا، summary پس از پایان. */
  const searchHint: SearchHint | null =
    snapshot?.searchHint ?? summary?.searchHint ?? null;
  const [selectedOption, setSelectedOption] = useState<string | null>(null);
  // ---- هاردساب: انتخاب گروهی + پلن تأیید ----
  const [checked, setChecked] = useState<Set<string>>(new Set());
  const [plan, setPlan] = useState<HardsubPlan | null>(null);
  const [planLoading, setPlanLoading] = useState(false);
  const [planError, setPlanError] = useState<string | null>(null);
  // ---- افزودن زیرنویس همراه — مودال global از context ----
  const { setFocus } = useTaskFocus();
  // ---- انتخاب گروهی برای هاردساب — فقط در حالت انتخاب دیده می‌شود ----
  const [hardsubSelectMode, setHardsubSelectMode] = useState(false);
  // ---- تنظیم دوباره زیرنویس ----
  const [redoBusy, setRedoBusy] = useState<Set<string>>(new Set());
  const [redoError, setRedoError] = useState<string | null>(null);
  // ---- تلاش دوبارهٔ فقط آیتم‌های ناموفق ----
  const [retryBusy, setRetryBusy] = useState<Set<string>>(new Set());
  // ---- افزودن زیرنویس جایگزین (تکی یا گروهی برای همهٔ قسمت‌ها) ----
  const [importSession, setImportSession] = useState<{
    mode: "single" | "batch";
    targets: PipelineItemSnapshot[];
  } | null>(null);
  const [importBusy, setImportBusy] = useState(false);
  const [importError, setImportError] = useState<string | null>(null);
  const [importAmbiguity, setImportAmbiguity] = useState<{
    sources: string[];
    candidates: string[];
    reason?: string;
  } | null>(null);
  const [selectedImportSource, setSelectedImportSource] = useState<string | null>(null);
  const [batchResult, setBatchResult] = useState<{
    sources: string[];
    items: SubtitleImportItem[];
    warnings: string[];
  } | null>(null);
  const [batchSelections, setBatchSelections] = useState<Record<string, string>>({});
  // ---- ویرایشگر ظاهر زیرنویس پس از پایان موفق اجرا ----
  const [appearanceOpen, setAppearanceOpen] = useState(false);
  const [appearanceTargetPath, setAppearanceTargetPath] = useState<string | null>(null);
  const [internalPlayPath, setInternalPlayPath] = useState<string | null>(null);
  // ---- استخراج زیرنویس سینک‌شده (تکی و گروهی) ----
  const [extractBusy, setExtractBusy] = useState(false);
  const [extractMessage, setExtractMessage] = useState<string | null>(null);
  useEffect(() => {
    if (!extractMessage || extractMessage.includes("ناموفق")) return;
    const timer = window.setTimeout(() => setExtractMessage(null), 5_000);
    return () => window.clearTimeout(timer);
  }, [extractMessage]);
  const extractAllSubtitles = async () => {
    setExtractBusy(true);
    setExtractMessage(null);
    let ok = 0;
    const failed: string[] = [];
    for (const p of eligiblePaths) {
      try {
        await api.extractSyncedSubtitle(p);
        ok += 1;
      } catch {
        failed.push(fileBaseName(p));
      }
    }
    setExtractBusy(false);
    setExtractMessage(
      failed.length > 0
        ? `استخراج شد: ${formatNumber(ok)} — ناموفق: ${failed.join("، ")}`
        : `${formatNumber(ok)} زیرنویس استخراج و به <base>.fa.srt جایگزین شد.`,
    );
  };
  const status: PipelineStatus | undefined = summary?.status ?? snapshot?.status;
  const waiting = status === "awaitingDecision" || decision !== null;
  // تخمین فقط برای مرحلهٔ جاری و تنها با پیشرفت واقعی؛ در نبود دادهٔ کافی null.
  const etaSeconds = useStageEta(snapshot, runActive, waiting);
  // fallback کل برای تک‌فایل: مدت واقعی اجرای قبلی همان فایل، وقتی نرخ
  // مرحلهٔ جاری هنوز قابل استخراج نیست.
  const priorRunEta = usePriorRunEta(
    snapshot,
    items,
    etaSeconds,
    runActive,
    waiting,
  );
  // مدت نهایی فقط از summary.durationMs پس از پایان run نمایش داده می‌شود؛
  // حین اجرا هیچ زمان سپری‌شدهٔ زنده‌ای نشان داده نمی‌شود.
  // عنوان/پوستر زودهنگام — مسیرهای کامل ورودی از همان لحظهٔ شروع (پیش از
  // تکمیل اسکن/آیتم‌ها) پایدار می‌مانند تا عنوان بین آیتم‌های در حال ورود
  // نوسان نکند. در اجراهای بازیابی‌شده/تاریخچه که مسیر ورودی نداریم از
  // آیتم‌های snapshot استفاده می‌شود.
  const metadataPaths = useMemo(
    () =>
      activePaths && activePaths.length > 0
        ? activePaths
        : items.map((item) => item.videoPath),
    [items, activePaths],
  );
  const { identity, poster, loadingPoster } = useMediaMetadata(metadataPaths);
  // خطای reset که داخل thread بک‌اند رخ داده (تا موفقیت دانلود هیچ چیز
  // خراب نمی‌شود) — از رویداد ops:done همان‌جا به کاربر نشان داده می‌شود
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    (async () => {
      const un = await listen<OpsProgress>("ops:done", (event) => {
        const p = event.payload;
        if (p.kind !== "subtitle-reset") return;
        if (p.message.includes("ناموفق")) setRedoError(p.message);
      });
      if (disposed) un();
      else unlisten = un;
    })();
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  // با تصمیم تازه، انتخاب قبلی نباید روی گزینه‌های جدید بماند.
  useEffect(() => {
    setSelectedOption(null);
  }, [decision?.decisionId]);

  // انتخاب گروهی/پیام‌ها به اجرای قبلی تعلق دارند — با run تازه پاک می‌شوند.
  useEffect(() => {
    setChecked(new Set());
    setHardsubSelectMode(false);
    setPlanError(null);
    setRedoError(null);
    setRetryBusy(new Set());
    setExtractMessage(null);
  }, [snapshot?.runId, summary?.runId]);

  if (!snapshot && !summary) return null;

  const importTarget =
    importSession?.mode === "single" ? (importSession.targets[0] ?? null) : null;

  const eligiblePaths = items.filter(isHardsubEligible).map((item) => item.videoPath);
  const eligibleCount = eligiblePaths.length;
  const checkedCount = eligiblePaths.filter((p) => checked.has(p)).length;
  const groupProvenanceCount = items.filter(
    (item) => item.outcome?.kind === "hardsubbed" && item.hardsubProvenance === "group",
  ).length;
  const listMeta = [
    items.length > 1 ? `${formatNumber(items.length)} ویدیو` : null,
    !summary && runActive ? "در حال پردازش" : null,
  ]
    .filter(Boolean)
    .join(" — ");

  const toggleChecked = (path: string) => {
    setChecked((prev) => {
      const next = new Set(prev);
      if (next.has(path)) next.delete(path);
      else next.add(path);
      return next;
    });
  };

  const toggleAllChecked = () => {
    setChecked(() =>
      checkedCount === eligibleCount ? new Set() : new Set(eligiblePaths),
    );
  };

  /** پلن هاردساب از بک‌اند (بازبینی تازهٔ فایل‌سیستم) → دیالوگ تأیید */
  const requestHardsub = async (paths: string[]) => {
    setPlanError(null);
    setPlanLoading(true);
    try {
      const fresh = await api.planHardsub(paths);
      setPlan(fresh);
    } catch (e) {
      setPlanError(String(e));
    } finally {
      setPlanLoading(false);
    }
  };

  /** تنظیم دوباره: تأیید → حذف زیرنویس فعلی + دانلود تازه + سینک خودکار از اول */
  const redoSubtitle = async (videoPath: string) => {
    const confirmed = await ask(
      "زیرنویس فعلی این ویدیو حذف می‌شود؛ زیرنویس تازه از SubSource دانلود و از اول سینک می‌شود. ادامه؟",
      { title: "تنظیم دوباره زیرنویس", kind: "warning" },
    );
    if (!confirmed) return;
    setRedoError(null);
    setRedoBusy((prev) => new Set(prev).add(videoPath));
    try {
      await api.resetSubtitle(videoPath);
      // پایان و سینک خودکار از رویدادهای ops (subtitle-reset) و pipeline می‌آید
    } catch (e) {
      setRedoError(String(e));
    } finally {
      setRedoBusy((prev) => {
        const next = new Set(prev);
        next.delete(videoPath);
        return next;
      });
    }
  };

  /** Retry فقط برای همین آیتم ناموفق — بک‌اند اعتبارسنجی fail-closed می‌کند. */
  const retryFailedItemRow = async (videoPath: string) => {
    setRetryBusy((prev) => new Set(prev).add(videoPath));
    try {
      await retryFailedItem(videoPath);
    } finally {
      setRetryBusy((prev) => {
        const next = new Set(prev);
        next.delete(videoPath);
        return next;
      });
    }
  };

  const confirmHardsub = async () => {
    if (!plan || plan.items.length === 0) return;
    setPlanLoading(true);
    const ok = await startHardsub(plan.items.map((item) => item.videoPath));
    setPlanLoading(false);
    if (ok) {
      setPlan(null);
      setChecked(new Set());
      setHardsubSelectMode(false);
    }
  };

  const errorMessage = (error: unknown, fallback: string): string => {
    const text =
      typeof error === "string"
        ? error
        : error instanceof Error
          ? error.message
          : String(error ?? "");
    return text.trim() || fallback;
  };

  const resetImportState = () => {
    setImportError(null);
    setImportAmbiguity(null);
    setSelectedImportSource(null);
    setBatchResult(null);
    setBatchSelections({});
  };

  const openSingleImport = (item: PipelineItemSnapshot) => {
    resetImportState();
    setImportSession({ mode: "single", targets: [item] });
  };

  const openBatchImport = () => {
    if (items.length === 0) return;
    resetImportState();
    setImportSession({ mode: "batch", targets: items });
  };

  const closeImportModal = () => {
    if (importBusy) return;
    setImportSession(null);
    resetImportState();
  };

  const applyAttachedImportItems = (resultItems: SubtitleImportItem[]) => {
    for (const item of resultItems) {
      if (item.status === "attached" && item.placedPath) {
        applyImportedSubtitle(item.videoPath, {
          outputPath: item.placedPath,
          sourceLabel: item.sourceLabel,
        });
      }
    }
  };

  /**
   * افزودن گروهی: یک فراخوانی مستقیم برای همهٔ ویدیوها بدون اجرای pipeline.
   * آیتم‌های مطمئن همان‌جا متصل می‌شوند؛ فقط ابهام‌های واقعی در نتیجه نمایش
   * داده می‌شوند تا کاربر برای هرکدام صریحاً کاندیدا را تأیید کند.
   */
  const beginBatchImport = async (sources: string[]) => {
    if (
      sources.length === 0 ||
      !importSession ||
      importSession.mode !== "batch" ||
      importSession.targets.length === 0
    ) {
      return;
    }
    setImportBusy(true);
    setImportError(null);
    try {
      const result = await api.attachImportedSubtitles(
        importSession.targets.map((target) => target.videoPath),
        sources,
        null,
      );
      const resultItems = Array.isArray(result.items) ? result.items : [];
      if (resultItems.length === 0) {
        setImportError("پاسخی از بک‌اند دریافت نشد؛ دوباره تلاش کنید.");
        return;
      }
      applyAttachedImportItems(resultItems);
      setBatchResult({
        sources,
        items: resultItems,
        warnings: result.warnings ?? [],
      });
      setBatchSelections({});
    } catch (error) {
      setImportError(
        errorMessage(error, "افزودن گروهی زیرنویس ناموفق بود؛ دوباره تلاش کنید."),
      );
    } finally {
      setImportBusy(false);
    }
  };

  const confirmBatchAmbiguous = async () => {
    if (!batchResult || batchResult.sources.length === 0 || importBusy) return;
    const pending = batchResult.items.filter(
      (item) =>
        item.status === "ambiguous" && (item.candidates?.length ?? 0) > 0,
    );
    if (
      pending.length === 0 ||
      pending.some((item) => !batchSelections[item.videoPath])
    ) {
      return;
    }
    setImportBusy(true);
    setImportError(null);
    try {
      const updated = [...batchResult.items];
      for (const entry of pending) {
        const selected = batchSelections[entry.videoPath];
        const index = updated.findIndex(
          (item) => item.videoPath === entry.videoPath,
        );
        try {
          // فقط همین ویدیو با کاندیدای صریح کاربر تأیید می‌شود؛ بقیه دست‌نخورده.
          const response = await api.attachImportedSubtitles(
            [entry.videoPath],
            batchResult.sources,
            selected,
          );
          const resolved =
            response.items.find((item) => item.videoPath === entry.videoPath) ??
            response.items[0];
          if (resolved && index >= 0) {
            updated[index] = resolved;
            if (resolved.status === "attached" && resolved.placedPath) {
              applyImportedSubtitle(entry.videoPath, {
                outputPath: resolved.placedPath,
                sourceLabel: resolved.sourceLabel,
              });
            }
            if (resolved.status === "failed") {
              setImportError(
                importFailureText(resolved.reason, response.warnings),
              );
            }
          }
        } catch (error) {
          if (index >= 0) {
            updated[index] = {
              ...entry,
              status: "failed",
              reason: errorMessage(error, "تأیید زیرنویس ناموفق بود."),
            };
          }
        }
      }
      setBatchResult({ ...batchResult, items: updated });
      setBatchSelections({});
    } finally {
      setImportBusy(false);
    }
  };

  /**
   * زیرنویس جایگزین را مستقیماً به ویدیوی انتخاب‌شده متصل می‌کند — بدون
   * راه‌اندازی دوبارهٔ pipeline، probe، تشخیص هاردساب یا سینک. بک‌اند منبع
   * (فایل/پوشه/ZIP) را امن استخراج/اعتبارسنجی می‌کند و در نبود ابهام
   * `<stem>.srt` نهایی را با no-overwrite کنار ویدیو می‌گذارد. در ابهام،
   * کاربر باید کاندیدای موردنظر را صریحاً تأیید کند.
   */
  const beginImport = async (
    sources: string[],
    selectedSource: string | null = null,
  ) => {
    if (sources.length === 0 || !importSession) return;
    if (importSession.mode === "batch") {
      await beginBatchImport(sources);
      return;
    }
    if (!importTarget) return;
    setImportBusy(true);
    setImportError(null);
    try {
      const result = await api.attachImportedSubtitles(
        [importTarget.videoPath],
        sources,
        selectedSource,
      );
      const item =
        result.items.find((entry) => entry.videoPath === importTarget.videoPath) ??
        result.items[0];
      if (!item) {
        setImportError("پاسخی از بک‌اند دریافت نشد؛ دوباره تلاش کنید.");
        return;
      }
      if (item.status === "attached" && item.placedPath) {
        applyImportedSubtitle(importTarget.videoPath, {
          outputPath: item.placedPath,
          sourceLabel: item.sourceLabel,
        });
        setImportSession(null);
        setImportAmbiguity(null);
        setSelectedImportSource(null);
        setImportError(null);
        return;
      }
      if (item.status === "ambiguous" && (item.candidates?.length ?? 0) > 0) {
        setImportAmbiguity({
          sources,
          candidates: item.candidates ?? [],
          reason: item.reason,
        });
        setSelectedImportSource(item.candidates?.[0] ?? null);
        return;
      }
      setImportError(importFailureText(item.reason, result.warnings));
    } catch (error) {
      setImportError(
        errorMessage(error, "افزودن زیرنویس ناموفق بود؛ دوباره تلاش کنید."),
      );
    } finally {
      setImportBusy(false);
    }
  };

  const importFailureText = (
    reason: string | undefined,
    warnings: string[] | undefined,
  ): string => {
    const detail = warnings && warnings.length > 0 ? warnings.slice(0, 2).join(" — ") : "";
    const base = reason ?? "افزودن زیرنویس ناموفق بود؛ دوباره تلاش کنید.";
    return detail ? `${base} (${detail})` : base;
  };

  const pickImportFiles = async () => {
    const picked = await api.pickSubtitleSources();
    if (picked && picked.length > 0) await beginImport(picked);
  };

  const pickImportFolder = async () => {
    const picked = await api.pickSubtitleFolder();
    if (picked) await beginImport([picked]);
  };

  const counts = summary?.counts ?? snapshot?.counts;
  const stage = snapshot?.stage;
  const active = runActive ? (snapshot?.active ?? 0) : 0;
  const cancelling = Boolean(snapshot?.cancelling);

  // نوار اصلی «پیشرفت مراحل» است: مراحل واقعی طی‌شده + کسر واقعی مرحلهٔ
  // جاری. این عدد زمان نیست، با تغییر مرحله ریست نمی‌شود و تا completed
  // شدن run به ۱۰۰ نمی‌رسد.
  const progress = runProgress(snapshot, status, runActive);
  const overallPct = progress.percent;

  const overview =
    summary && counts ? completionOverview(summary.status, counts) : null;
  const headline = runActive
    ? cancelling
      ? "در حال توقف…"
      : waiting
        ? "منتظر انتخاب شما"
        : "در حال پردازش"
    : (overview?.title ?? "");

  return (
    <div
      data-testid="pipeline-layout"
      className="flex w-full flex-col gap-5 lg:flex-row lg:items-start lg:gap-6"
    >
      {identity && (
        <MediaIdentityCard
          identity={identity}
          poster={poster}
          loadingPoster={loadingPoster}
        />
      )}
      <div className="min-w-0 flex-1 space-y-4 xl:space-y-5">
      {/* ---- وضعیت اصلی: الان چه کار می‌کند؟ ---- */}
      <Card className="space-y-4 p-5 sm:p-6">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div className="flex min-w-0 items-start gap-3">
            {runActive ? (
              <StatusIcon status={status} cancelling={cancelling} />
            ) : overview ? (
              <OverviewIcon tone={overview.tone} />
            ) : null}
            <div className="min-w-0">
              <h2 className="text-base font-bold text-ink-1">{headline}</h2>
              <p className="mt-1 text-xs leading-5 text-ink-3">
                {runActive
                  ? cancelling
                    ? "درخواست توقف ثبت شد؛ فایل‌های اصلی دست‌نخورده می‌مانند."
                    : waiting
                      ? "برای ادامه، یکی از گزینه‌ها را انتخاب کنید."
                      : settings?.processingPreset === "localOnly"
                        ? "فقط زیرنویس‌های محلی بررسی می‌شوند؛ جست‌وجوی آنلاین خاموش است."
                        : settings?.processingPreset === "complete"
                          ? "روش‌های موجود برای همگام‌سازی با دقت بیشتری بررسی می‌شوند."
                          : "زیرنویس‌های محلی و آنلاین با انتخاب خودکار بررسی می‌شوند."
                  : (overview?.description ?? "")}
              </p>
            </div>
          </div>
          {/*
            ترتیب DOM در RTL همان ترتیب بصری راست‌به‌چپ است: توقف اول و
            بازگشت دوم. رفتار هر دو بدون تغییر می‌ماند.
          */}
          <div className="flex shrink-0 items-center gap-2">
            {runActive && (
              <Button
                type="button"
                variant="danger"
                className="h-8 w-8 px-0"
                onClick={() => void cancelPipeline()}
                disabled={busy || cancelling}
                loading={busy}
                aria-label={cancelling ? "در حال توقف" : "توقف"}
                title={
                  cancelling
                    ? "در حال توقف پردازش"
                    : "توقف پردازش — فایل‌های اصلی دست‌نخورده می‌مانند"
                }
              >
                {!busy && <Square className="size-3.5" aria-hidden />}
              </Button>
            )}
            <Button
              type="button"
              className="h-8 w-8 px-0"
              onClick={() => {
                // ترک نمای تسک — کار در پس‌زمینه ادامه می‌یابد و از جعبهٔ
                // اعلان‌ها دوباره باز می‌شود. خلاصهٔ پایان عمداً dismiss
                // نمی‌شود تا «بازگشت» و «بستن» دو رفتار روشن داشته باشند.
                setFocus(null);
                onNavigate("home");
              }}
              aria-label="بازگشت"
              title="بازگشت به خانه — پردازش در پس‌زمینه ادامه می‌یابد"
            >
              <ArrowLeft
                data-testid="back-arrow"
                className="size-3.5"
                aria-hidden
              />
            </Button>
            {summary && !runActive && (
              <Button
                type="button"
                className="h-8 w-8 px-0"
                onClick={() => {
                  dismissSummary();
                  setFocus(null);
                }}
                aria-label="بستن"
                title="بستن خلاصه"
              >
                <X className="size-3.5" aria-hidden />
              </Button>
            )}
          </div>
        </div>

        {actionError && (
          <p className="flex items-start gap-1.5 rounded-lg border border-red-500/20 bg-red-500/8 px-3 py-2 text-xs leading-5 text-red-300">
            <AlertTriangle className="mt-0.5 size-3.5 shrink-0" />
            {actionError}
          </p>
        )}

        {runActive && (
          <div className="space-y-2.5">
            <div className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1">
              <span className="text-sm font-medium text-ink-2">
                {friendlyStageLabel(stage)}
              </span>
              <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                {etaSeconds !== null ? (
                  <span
                    className="inline-flex flex-wrap items-baseline gap-x-1.5 text-ink-1"
                    title="زمان تقریبی باقی‌ماندهٔ همین مرحله"
                  >
                    <Timer className="size-3.5 shrink-0 self-center text-ink-3" aria-hidden />
                    <span className="text-[15px] font-bold tabular-nums">
                      {formatStageEta(etaSeconds)}
                    </span>
                    <span className="text-[10px] font-normal text-ink-3">زمان تقریبی</span>
                  </span>
                ) : priorRunEta !== null ? (
                  <span
                    className="inline-flex flex-wrap items-baseline gap-x-1.5 text-ink-1"
                    title="تخمین کل بر اساس مدت اجرای قبلی همین فایل"
                  >
                    <Timer className="size-3.5 shrink-0 self-center text-ink-3" aria-hidden />
                    <span className="text-[15px] font-bold tabular-nums">
                      {formatStageEta(priorRunEta.seconds)}
                    </span>
                    <span className="text-[10px] font-normal text-ink-3">زمان تقریبی</span>
                    <span className="text-[10px] font-normal text-ink-3">
                      بر اساس اجرای قبلی
                    </span>
                  </span>
                ) : null}
              </div>
            </div>
            <div className="flex items-center gap-1.5">
              <div
                role="progressbar"
                aria-label="پیشرفت مراحل پردازش"
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={overallPct}
                data-stage-measurable={progress.stageMeasurable || undefined}
                title="درصد مراحل تکمیل‌شده — نه تخمین زمان"
                className="h-2 flex-1 overflow-hidden rounded-full bg-zinc-800"
              >
                <div
                  className={`h-full rounded-full transition-all ${
                    cancelling ? "bg-red-400" : "bg-accent"
                  }`}
                  style={{ width: `${overallPct}%` }}
                />
              </div>
              {!cancelling && (
                <span
                  data-testid="progress-percent"
                  className="shrink-0 text-start text-[15px] font-bold tabular-nums text-ink-1"
                >
                  {formatNumber(overallPct)}٪
                </span>
              )}
            </div>
            {active > 1 && (
              <div className="text-[11px] text-ink-3">
                {formatNumber(active)} ویدیو هم‌زمان
              </div>
            )}
          </div>
        )}

      </Card>

      {/* ---- تصمیم باز: مهم‌ترین کنش کاربر ---- */}
      {decision && (
        <Card className="space-y-3 border-amber-500/40 p-5">
          <div className="flex items-start gap-2">
            <AlertTriangle className="mt-0.5 size-4 shrink-0 text-amber-400" />
            <div>
              <div className="text-sm font-bold text-amber-300">
                پردازش متوقف شده — منتظر انتخاب شماست
              </div>
              <div className="mt-1 text-xs text-ink-2">
                {DECISION_KIND_TEXT[decision.kind].title} — {decision.videoFileName}
              </div>
            </div>
          </div>
          <p className="text-xs leading-5 text-ink-2">
            {DECISION_KIND_TEXT[decision.kind].description}
          </p>
          <div className="space-y-1.5">
            {decision.options.map((option) => (
              <button
                key={option.optionId}
                onClick={() => setSelectedOption(option.optionId)}
                className={`flex w-full flex-col gap-0.5 rounded-lg border px-3 py-2.5 text-start transition-colors ${
                  selectedOption === option.optionId
                    ? "border-accent bg-accent-dim"
                    : "border-line bg-surface-2 hover:border-ink-3"
                }`}
              >
                <span
                  dir={option.kind === "archiveCandidate" ? "ltr" : undefined}
                  className={`text-sm text-ink-1 ${option.kind === "archiveCandidate" ? "font-mono text-xs" : ""}`}
                >
                  {optionLabel(option)}
                </span>
                {optionDetail(option) && (
                  <span
                    dir="ltr"
                    className="truncate text-start font-mono text-[11px] text-ink-3"
                  >
                    {optionDetail(option)}
                  </span>
                )}
              </button>
            ))}
          </div>
          <div className="flex items-center justify-end gap-2">
            <Button
              variant="primary"
              disabled={!selectedOption || busy}
              loading={busy}
              onClick={() => {
                if (selectedOption) void resolveDecision(selectedOption);
              }}
            >
              {DECISION_KIND_TEXT[decision.kind].confirm}
            </Button>
          </div>
        </Card>
      )}

      {/* ---- بازیابی سراسری وقتی هیچ ویدیویی زیرنویس قابل‌استفاده ندارد ---- */}
      {!runActive && shouldShowGlobalRecovery(items) && (
        <GlobalRecoveryPanel
          items={items}
          onOpenBatchImport={openBatchImport}
          onOpenSingleImport={openSingleImport}
        />
      )}

      {/* ---- نتایج: محتوای اصلی صفحه ---- */}
      {items.length > 0 ? (
        <Card className="overflow-hidden">
          <div className="border-b border-line px-4 py-4 sm:px-5">
            <div className="flex flex-wrap items-start justify-between gap-3">
              <div className="min-w-0">
                <h3 className="text-base font-semibold text-ink-1">
                  {summary ? "نتایج پردازش" : "ویدیوها"}
                </h3>
                {listMeta && (
                  <p className="mt-0.5 text-xs text-ink-3">{listMeta}</p>
                )}
                {summary && !runActive && <FinalElapsed summary={summary} />}
              </div>

              <div className="flex min-w-0 flex-wrap items-center gap-2">
                {!runActive &&
                  summary?.status === "completed" &&
                  items.length > 0 && (
                    <Button
                      type="button"
                      className="h-8 px-2.5 text-[11px]"
                      onClick={() => {
                        setAppearanceTargetPath(null);
                        setAppearanceOpen(true);
                      }}
                      title="تنظیم ظاهر زیرنویس برای خروجی‌های دارای زیرنویس این اجرا — با پیش‌نمایش زنده"
                      data-testid="open-subtitle-appearance"
                    >
                      <Type className="size-3.5" aria-hidden />
                      ظاهر زیرنویس
                    </Button>
                  )}
                {!runActive && items.length > 1 && (
                  <Button
                    variant="primary"
                    className="h-8 px-2.5 text-[11px]"
                    onClick={openBatchImport}
                    title="اتصال زیرنویس‌های فارسی به همهٔ قسمت‌ها/فایل‌های این فهرست، بدون اجرای دوبارهٔ pipeline"
                  >
                    <Captions className="size-3.5" />
                    افزودن زیرنویس به همه ({formatNumber(items.length)})
                  </Button>
                )}
                {!runActive && eligibleCount > 0 && (
                <details className="group text-xs">
                  <summary className="flex cursor-pointer list-none items-center gap-1.5 rounded-lg border border-line bg-surface-2 px-3 py-1.5 text-ink-2 transition-colors hover:text-ink-1">
                    ابزارهای گروهی
                    <ChevronDown className="size-3.5 transition-transform group-open:rotate-180" />
                  </summary>
                  <div className="mt-2 flex flex-wrap justify-end gap-2 rounded-lg border border-line bg-surface-2/50 p-2">
                    {eligibleCount > 0 && !hardsubSelectMode && (
                      <Button
                        className="h-8 px-2.5 text-[11px]"
                        onClick={() => setHardsubSelectMode(true)}
                      >
                        <Film className="size-3.5" />
                        انتخاب برای هاردساب
                      </Button>
                    )}
                    {eligibleCount > 0 && (
                      <Button
                        className="h-8 px-2.5 text-[11px]"
                        disabled={extractBusy}
                        loading={extractBusy}
                        onClick={() => void extractAllSubtitles()}
                        title="استخراج زیرنویس سینک‌شده برای همهٔ موارد آماده"
                      >
                        <Captions className="size-3.5" />
                        استخراج زیرنویس‌ها ({formatNumber(eligibleCount)})
                      </Button>
                    )}
                  </div>
                </details>
                )}
              </div>
            </div>

            {!runActive && hardsubSelectMode && eligibleCount > 0 && (
              <div className="mt-3 flex flex-wrap items-center gap-2 rounded-lg border border-accent/20 bg-accent/5 px-3 py-2">
                <label className="flex cursor-pointer items-center gap-1.5 text-[11px] text-ink-3">
                  <input
                    type="checkbox"
                    className="size-3.5 accent-emerald-500"
                    checked={checkedCount === eligibleCount}
                    onChange={toggleAllChecked}
                  />
                  انتخاب همه
                </label>
                <span className="text-[11px] text-ink-3">
                  {formatNumber(checkedCount)} مورد انتخاب شده
                </span>
                <Button
                  className="h-8 px-2.5 text-[11px]"
                  disabled={checkedCount === 0 || planLoading}
                  loading={planLoading}
                  onClick={() =>
                    void requestHardsub(eligiblePaths.filter((p) => checked.has(p)))
                  }
                >
                  <Film className="size-3.5" />
                  شروع هاردساب
                </Button>
                <button
                  onClick={() => {
                    setHardsubSelectMode(false);
                    setChecked(new Set());
                  }}
                  className="px-1.5 py-1 text-[11px] text-ink-3 transition-colors hover:text-ink-1"
                >
                  انصراف
                </button>
              </div>
            )}

            {extractMessage && (
              <p className="mt-2 text-[11px] leading-5 text-ink-2">
                {extractMessage}
              </p>
            )}

            {groupProvenanceCount > 0 && (
              <div
                data-testid="hardsub-group-banner"
                className="mt-3 rounded-lg border border-accent/20 bg-accent/5 px-3 py-2 text-[11px] leading-5 text-ink-2"
              >
                <span className="font-medium text-ink-1">تشخیص گروهی هاردساب: </span>
                سه قسمت اول این گروه/نسخهٔ انتشار جداگانه تأیید شدند و{" "}
                {formatNumber(groupProvenanceCount)} قسمت دیگر همان گروه بدون
                تکرار تشخیص تصویری هاردساب شناسایی شدند. هر قسمت در فهرست زیر
                منشأ تشخیص خودش را نشان می‌دهد.
              </div>
            )}
          </div>

          <ResultsList
            items={items}
            runId={snapshot?.runId ?? summary?.runId}
            runActive={runActive}
            hardsubSelectMode={hardsubSelectMode}
            checked={checked}
            onToggleHardsub={toggleChecked}
            onRequestHardsub={(paths) => void requestHardsub(paths)}
            onImport={openSingleImport}
            onRedo={(videoPath) => void redoSubtitle(videoPath)}
            redoBusy={redoBusy}
            onRetry={(videoPath) => void retryFailedItemRow(videoPath)}
            retryBusy={retryBusy}
            onAppearance={(videoPath) => {
              setAppearanceTargetPath(videoPath);
              setAppearanceOpen(true);
            }}
            onPlayInternal={(videoPath) => setInternalPlayPath(videoPath)}
          />

          {planError && (
            <p className="flex items-start gap-1.5 border-t border-line px-5 py-2.5 text-xs leading-5 text-red-300">
              <AlertTriangle className="mt-0.5 size-3.5 shrink-0" />
              {planError}
            </p>
          )}
          {redoError && (
            <p className="flex items-start gap-1.5 border-t border-line px-5 py-2.5 text-xs leading-5 text-red-300">
              <AlertTriangle className="mt-0.5 size-3.5 shrink-0" />
              {redoError}
            </p>
          )}
        </Card>
      ) : runActive ? (
        <Card className="flex items-center justify-center gap-2 p-8 text-xs text-ink-3">
          <Loader2 className="size-4 animate-spin" />
          در حال آماده‌سازی فهرست ویدیوها…
        </Card>
      ) : summary ? (
        <Card className="flex flex-col items-center gap-2 p-10 text-center">
          <Film className="size-6 text-ink-3" />
          <p className="text-sm font-medium text-ink-2">
            نتیجه‌ای برای نمایش نیست
          </p>
          <p className="text-xs text-ink-3">
            از ناحیهٔ بالا ویدیو یا پوشهٔ تازه اضافه کنید.
          </p>
          {!runActive && <FinalElapsed summary={summary} />}
        </Card>
      ) : null}

      {searchHint && (
        <SearchHintBanner
          hint={searchHint}
          onSettings={() => onNavigate("settings")}
        />
      )}

      {/* ---- جزئیات فنی/گزارش‌ها: پنهان ولی در دسترس ---- */}
      {summary && <AdvancedSummary summary={summary} />}

      {/* ---- دیالوگ تأیید هاردساب — پلن تازه از بک‌اند ---- */}
      <Modal
        open={plan !== null}
        title="تأیید هاردساب"
        onClose={() => {
          setPlan(null);
          setPlanError(null);
        }}
        footer={
          plan && plan.items.length > 0 ? (
            <>
              <Button
                onClick={() => {
                  setPlan(null);
                  setPlanError(null);
                }}
              >
                انصراف
              </Button>
              <Button
                variant="primary"
                loading={planLoading}
                onClick={() => void confirmHardsub()}
              >
                شروع ({formatNumber(plan.items.length)} مورد)
              </Button>
            </>
          ) : (
            <Button
              onClick={() => {
                setPlan(null);
                setPlanError(null);
              }}
            >
              بستن
            </Button>
          )
        }
      >
        {plan && (
          <div className="space-y-3 text-sm">
            <div className="flex items-center justify-between rounded-lg border border-line bg-surface-2 px-3 py-2 text-xs">
              <span className="text-ink-3">انکودر تشخیص‌داده‌شده</span>
              <span dir="ltr" className="font-semibold text-ink-1">
                {plan.encoder}
              </span>
            </div>
            <p className="text-xs leading-6 text-ink-2">
              زیرنویس داخل تصویر حک می‌شود؛ خروجی فایل جدید کنار هر ویدیو ساخته
              می‌شود و فایل اصلی دست‌نخورده می‌ماند. انکود ویدیو زمان‌بر است و به
              ازای هر فایل جداگانه اجرا می‌شود.
            </p>
            {plan.items.length > 0 && (
              <div className="space-y-1">
                {plan.items.slice(0, 100).map((item) => (
                  <div
                    key={item.videoPath}
                    className="rounded-lg border border-line bg-surface-2/60 px-3 py-2"
                  >
                    <div dir="ltr" className="truncate font-mono text-xs text-ink-1">
                      {item.videoFileName}
                    </div>
                    <div dir="ltr" className="truncate font-mono text-[11px] text-ink-3">
                      → {fileBaseName(item.outputPath)}
                    </div>
                  </div>
                ))}
                {plan.items.length > 100 && (
                  <p className="text-[11px] text-ink-3">
                    {formatNumber(plan.items.length - 100)} مورد دیگر…
                  </p>
                )}
              </div>
            )}
            {plan.skipped.length > 0 && (
              <div className="space-y-1 rounded-lg border border-amber-500/30 bg-amber-500/5 p-3">
                <div className="text-xs font-semibold text-amber-300">
                  رد شده ({formatNumber(plan.skipped.length)})
                </div>
                {plan.skipped.slice(0, 20).map((skip) => (
                  <div key={skip.path} className="text-[11px] leading-5">
                    <span dir="ltr" className="font-mono text-ink-1">
                      {fileBaseName(skip.path)}
                    </span>
                    <span className="text-ink-3"> — {skip.reason}</span>
                  </div>
                ))}
                {plan.skipped.length > 20 && (
                  <p className="text-[11px] text-ink-3">
                    {formatNumber(plan.skipped.length - 20)} مورد دیگر…
                  </p>
                )}
              </div>
            )}
            {plan.items.length === 0 && (
              <p className="text-xs text-amber-300">
                هیچ موردی قابل انجام نیست — فهرست رد شده را ببینید.
              </p>
            )}
          </div>
        )}
      </Modal>

      {/* ---- ویرایشگر ظاهر زیرنویس — پیش‌نمایش زنده و اعمال امن ---- */}
      {appearanceOpen && (
        <SubtitleAppearanceModal
          open={appearanceOpen}
          items={items}
          initialTargetPath={appearanceTargetPath}
          onClose={() => {
            setAppearanceOpen(false);
            setAppearanceTargetPath(null);
          }}
        />
      )}

      {/* ---- پخش معمولی ویدیو با هستهٔ مشترک پیش‌نمایش داخلی (lazy) ---- */}
      {internalPlayPath && (
        <Suspense fallback={null}>
          <LazyVideoPlayerModal
            open={internalPlayPath !== null}
            item={
              items.find((item) => item.videoPath === internalPlayPath) ?? null
            }
            appearance={normalizeSubtitleAppearance(settings?.subtitleAppearance)}
            onClose={() => setInternalPlayPath(null)}
          />
        </Suspense>
      )}

      {/* ---- افزودن زیرنویس جایگزین — تکی یا گروهی برای همهٔ قسمت‌ها ---- */}
      <Modal
        open={importSession !== null}
        title={
          importSession?.mode === "batch"
            ? "افزودن گروهی زیرنویس"
            : "افزودن زیرنویس فارسی"
        }
        wide={importSession?.mode === "batch"}
        onClose={closeImportModal}
      >
        <div className="space-y-4 text-sm">
          <p className="leading-6 text-ink-2">
            {importSession?.mode === "batch"
              ? "یک فایل زیرنویس، پوشه یا ZIP انتخاب کنید. زیرنویس‌های فارسی معتبر به‌صورت مستقیم به قسمت‌های مطابق متصل می‌شوند؛ فقط ابهام‌های واقعی نیازمند تأیید شما هستند و pipeline، تحلیل یا تشخیص هاردساب دوباره اجرا نمی‌شود."
              : "یک فایل زیرنویس، یک پوشه یا یک ZIP انتخاب کنید. برنامه زیرنویس‌های فارسی معتبر را پیدا می‌کند و مستقیم کنار همین ویدیو قرار می‌دهد؛ پردازش، تحلیل یا تشخیص هاردساب دوباره اجرا نمی‌شود."}
          </p>
          {importTarget && (
            <div className="rounded-lg border border-line bg-surface-2/60 px-3 py-2">
              <div className="text-[11px] text-ink-3">ویدیوی انتخاب‌شده</div>
              <div dir="ltr" className="truncate text-start font-mono text-xs text-ink-1">
                {importTarget.videoFileName}
              </div>
            </div>
          )}
          {importSession?.mode === "batch" && !batchResult && (
            <div className="rounded-lg border border-line bg-surface-2/60 px-3 py-2">
              <div className="text-[11px] text-ink-3">
                {formatNumber(importSession.targets.length)} ویدیو انتخاب شده
              </div>
              <div className="mt-1 space-y-0.5">
                {importSession.targets.slice(0, 5).map((target) => (
                  <div
                    key={target.videoPath}
                    dir="ltr"
                    className="truncate text-start font-mono text-[11px] text-ink-2"
                  >
                    {target.videoFileName}
                  </div>
                ))}
                {importSession.targets.length > 5 && (
                  <div className="text-[10px] text-ink-3">
                    {formatNumber(importSession.targets.length - 5)} مورد دیگر…
                  </div>
                )}
              </div>
            </div>
          )}
          {importAmbiguity ? (
            <div className="space-y-3">
              <p className="text-xs leading-6 text-amber-200/90">
                {importAmbiguity.reason ??
                  "چند زیرنویس فارسی هم‌قسمت پیدا شد؛ برای جلوگیری از انتخاب اشتباه، زیرنویس موردنظر را تأیید کنید."}
              </p>
              <div className="max-h-56 space-y-1.5 overflow-y-auto">
                {importAmbiguity.candidates.map((candidate) => (
                  <label
                    key={candidate}
                    className="flex cursor-pointer items-start gap-2 rounded-lg border border-line bg-surface-2/50 px-3 py-2 transition-colors hover:border-accent/40"
                  >
                    <input
                      type="radio"
                      name="import-subtitle-candidate"
                      className="mt-0.5 size-3.5 shrink-0 accent-emerald-500"
                      checked={selectedImportSource === candidate}
                      onChange={() => setSelectedImportSource(candidate)}
                    />
                    <span dir="ltr" className="min-w-0 break-all text-start font-mono text-[11px] leading-5 text-ink-2">
                      {candidate}
                    </span>
                  </label>
                ))}
              </div>
              <div className="flex flex-wrap items-center gap-2">
                <Button
                  variant="primary"
                  disabled={importBusy || !selectedImportSource}
                  loading={importBusy}
                  onClick={() =>
                    selectedImportSource &&
                    void beginImport(importAmbiguity.sources, selectedImportSource)
                  }
                >
                  افزودن زیرنویس انتخاب‌شده
                </Button>
                <Button
                  disabled={importBusy}
                  onClick={() => {
                    setImportAmbiguity(null);
                    setSelectedImportSource(null);
                    setImportError(null);
                  }}
                >
                  انتخاب دوباره
                </Button>
              </div>
            </div>
          ) : batchResult ? (
            <div className="space-y-3" data-testid="batch-import-results">
              <div className="flex flex-wrap items-center gap-2 text-[11px]">
                <span className="rounded-md bg-emerald-500/10 px-2 py-1 text-emerald-300">
                  متصل: {formatNumber(batchResult.items.filter((entry) => entry.status === "attached").length)}
                </span>
                <span className="rounded-md bg-amber-500/10 px-2 py-1 text-amber-300">
                  مبهم: {formatNumber(batchResult.items.filter((entry) => entry.status === "ambiguous").length)}
                </span>
                <span className="rounded-md bg-zinc-800 px-2 py-1 text-ink-2">
                  بدون تطبیق: {formatNumber(batchResult.items.filter((entry) => entry.status === "noMatch").length)}
                </span>
                <span className="rounded-md bg-red-500/10 px-2 py-1 text-red-300">
                  تعارض/ناموفق: {formatNumber(batchResult.items.filter((entry) => entry.status === "conflict" || entry.status === "failed").length)}
                </span>
              </div>
              <div className="max-h-72 space-y-2 overflow-y-auto pe-1">
                {batchResult.items.map((entry) => {
                  const candidates =
                    entry.status === "ambiguous" ? (entry.candidates ?? []) : [];
                  return (
                    <div
                      key={entry.videoPath}
                      data-testid="batch-import-item"
                      data-status={entry.status}
                      className="rounded-lg border border-line bg-surface-2/45 px-3 py-2"
                    >
                      <div className="flex items-start justify-between gap-2">
                        <div dir="ltr" className="min-w-0 flex-1 truncate text-start font-mono text-[11px] text-ink-1" title={entry.videoPath}>
                          {entry.videoFileName}
                        </div>
                        <span className={`shrink-0 rounded-md px-2 py-0.5 text-[10px] ${batchStatusTone(entry.status)}`}>
                          {batchStatusLabel(entry.status)}
                        </span>
                      </div>
                      {entry.status === "attached" && entry.sourceLabel && (
                        <p dir="ltr" className="mt-1 truncate text-start font-mono text-[10px] text-emerald-300/80" title={entry.sourceLabel}>
                          {entry.sourceLabel}
                        </p>
                      )}
                      {entry.status === "conflict" && (
                        <p className="mt-1 text-[10px] leading-4 text-ink-3">
                          {entry.reason ?? "فایل موجود حفظ شد؛ بازنویسی نشد."}
                        </p>
                      )}
                      {(entry.status === "noMatch" || entry.status === "failed") && entry.reason && (
                        <p className="mt-1 text-[10px] leading-4 text-ink-3">
                          {entry.reason}
                        </p>
                      )}
                      {candidates.length > 0 && (
                        <div className="mt-2 space-y-1">
                          <p className="text-[10px] leading-4 text-amber-200/80">
                            {entry.reason ?? "چند زیرنویس معتبر هم‌قسمت پیدا شد؛ کاندیدای درست را تأیید کنید."}
                          </p>
                          {candidates.map((candidate) => (
                            <label
                              key={candidate}
                              className="flex cursor-pointer items-start gap-2 rounded-md border border-line/70 bg-surface-2/50 px-2 py-1.5 transition-colors hover:border-accent/40"
                            >
                              <input
                                type="radio"
                                name={`batch-import-candidate-${entry.videoPath}`}
                                className="mt-0.5 size-3.5 shrink-0 accent-emerald-500"
                                checked={batchSelections[entry.videoPath] === candidate}
                                onChange={() =>
                                  setBatchSelections((prev) => ({
                                    ...prev,
                                    [entry.videoPath]: candidate,
                                  }))
                                }
                              />
                              <span dir="ltr" className="min-w-0 break-all text-start font-mono text-[10px] leading-4 text-ink-2">
                                {candidate}
                              </span>
                            </label>
                          ))}
                        </div>
                      )}
                    </div>
                  );
                })}
              </div>
              {batchResult.warnings.length > 0 && (
                <details className="text-[10px] text-ink-3">
                  <summary className="cursor-pointer">
                    هشدارها ({formatNumber(batchResult.warnings.length)})
                  </summary>
                  <ul className="mt-1 space-y-0.5">
                    {batchResult.warnings.slice(0, 8).map((warning, index) => (
                      <li key={index} className="break-all">{warning}</li>
                    ))}
                  </ul>
                </details>
              )}
              <div className="flex flex-wrap items-center gap-2">
                {batchResult.items.some(
                  (entry) =>
                    entry.status === "ambiguous" &&
                    (entry.candidates?.length ?? 0) > 0,
                ) && (
                  <Button
                    variant="primary"
                    disabled={
                      importBusy ||
                      batchResult.items.some(
                        (entry) =>
                          entry.status === "ambiguous" &&
                          (entry.candidates?.length ?? 0) > 0 &&
                          !batchSelections[entry.videoPath],
                      )
                    }
                    loading={importBusy}
                    onClick={() => void confirmBatchAmbiguous()}
                  >
                    تأیید موارد مبهم
                  </Button>
                )}
                <Button
                  disabled={importBusy}
                  onClick={() => {
                    setBatchResult(null);
                    setBatchSelections({});
                    setImportError(null);
                  }}
                >
                  انتخاب منبع دیگر
                </Button>
                <Button disabled={importBusy} onClick={closeImportModal}>
                  بستن
                </Button>
              </div>
            </div>
          ) : (
            <>
              <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                <Button
                  variant="primary"
                  disabled={importBusy}
                  loading={importBusy}
                  onClick={() => void pickImportFiles()}
                >
                  <Captions className="size-4" />
                  انتخاب فایل یا ZIP
                </Button>
                <Button
                  disabled={importBusy}
                  onClick={() => void pickImportFolder()}
                >
                  <FolderOpen className="size-4" />
                  انتخاب پوشه
                </Button>
              </div>
              <p className="text-[11px] leading-5 text-ink-3">
                فقط زیرنویس فارسی معتبر استفاده می‌شود؛ فایل‌های اصلی شما هرگز
                بازنویسی نمی‌شوند و خروجی نهایی دقیقاً هم‌نام ویدیو
                (<span dir="ltr" className="font-mono">&lt;نام&gt;.srt</span>) است.
              </p>
            </>
          )}
          {importError && (
            <p className="flex items-start gap-1.5 text-xs leading-5 text-red-300">
              <AlertTriangle className="mt-0.5 size-3.5 shrink-0" />
              {importError}
            </p>
          )}
        </div>
      </Modal>
      </div>
    </div>
  );
}

/** مدت نهایی اجرا — فقط یک‌بار کنار خلاصهٔ پایان، با برچسب روشن وضعیت توقف. */
function FinalElapsed({ summary }: { summary: PipelineSummary }) {
  const stopped = summary.status === "cancelled" || summary.cancelled;
  return (
    <p data-testid="elapsed-final" className="mt-0.5 text-xs text-ink-3">
      <span className="font-medium text-ink-2">زمان کل:</span>{" "}
      <span className="tabular-nums">{formatDuration(summary.durationMs)}</span>
      {stopped && " (متوقف شد)"}
    </p>
  );
}

function batchStatusLabel(status: SubtitleImportItem["status"]): string {
  switch (status) {
    case "attached":
      return "متصل شد";
    case "ambiguous":
      return "نیازمند تأیید";
    case "conflict":
      return "تعارض";
    case "noMatch":
      return "تطبیق پیدا نشد";
    case "failed":
      return "ناموفق";
  }
}

function batchStatusTone(status: SubtitleImportItem["status"]): string {
  switch (status) {
    case "attached":
      return "bg-emerald-500/10 text-emerald-300";
    case "ambiguous":
      return "bg-amber-500/10 text-amber-300";
    case "conflict":
    case "failed":
      return "bg-red-500/10 text-red-300";
    default:
      return "bg-zinc-800/70 text-ink-3";
  }
}

/** راهنمای کوتاه پایان جست‌وجو — پیام + اقدام مستقیم به تنظیمات کلیدها. */
function SearchHintBanner({
  hint,
  onSettings,
}: {
  hint: SearchHint;
  onSettings: () => void;
}) {
  const tone =
    hint.kind === "network" ||
    hint.kind === "rateLimited" ||
    hint.kind === "noAutomaticSource"
      ? "border-sky-500/30 bg-sky-500/10 text-sky-200/90"
      : "border-amber-500/30 bg-amber-500/10 text-amber-200/90";
  return (
    <div
      className={`flex flex-wrap items-start gap-2 rounded-xl border px-3.5 py-2.5 text-xs leading-5 ${tone}`}
    >
      <AlertTriangle className="mt-0.5 size-3.5 shrink-0" />
      <span className="min-w-0 flex-1">{hint.message}</span>
      {hint.openSettings && (
        <Button className="h-7 px-2 text-[11px]" onClick={onSettings}>
          تنظیمات منبع
        </Button>
      )}
    </div>
  );
}

function StatusIcon({
  status,
  cancelling,
}: {
  status?: PipelineStatus;
  cancelling: boolean;
}) {
  if (cancelling) {
    return <Loader2 className="mt-0.5 size-5 shrink-0 animate-spin text-red-400" />;
  }
  switch (status) {
    case "completed":
      return <CheckCircle2 className="mt-0.5 size-5 shrink-0 text-emerald-400" />;
    case "cancelled":
      return <Info className="mt-0.5 size-5 shrink-0 text-ink-2" />;
    case "failed":
      return <XCircle className="mt-0.5 size-5 shrink-0 text-red-400" />;
    default:
      return (
        <span className="mt-1.5 size-2.5 shrink-0 animate-pulse rounded-full bg-accent" />
      );
  }
}

function OverviewIcon({ tone }: { tone: CompletionTone }) {
  if (tone === "success") {
    return <CheckCircle2 className="mt-0.5 size-5 shrink-0 text-emerald-400" />;
  }
  if (tone === "warn") {
    return <AlertTriangle className="mt-0.5 size-5 shrink-0 text-amber-400" />;
  }
  if (tone === "danger") {
    return <XCircle className="mt-0.5 size-5 shrink-0 text-red-400" />;
  }
  return <Info className="mt-0.5 size-5 shrink-0 text-ink-2" />;
}

function AdvancedSummary({ summary }: { summary: PipelineSummary }) {
  const hasDetails =
    Boolean(summary.keyStoreError) ||
    summary.invalidSelections.length > 0 ||
    summary.warnings.length > 0 ||
    summary.stagedPaths.length > 0;
  if (!hasDetails) return null;
  return (
    <Card className="px-4 py-3 text-xs">
      <details className="group">
        <summary className="flex cursor-pointer items-center justify-between text-ink-3 transition-colors hover:text-ink-2">
          <span>جزئیات فنی و گزارش اجرا</span>
          <ChevronDown className="size-3.5 transition-transform group-open:rotate-180" />
        </summary>
        <div className="mt-2 space-y-2 leading-5 text-ink-3">
          {summary.keyStoreError && (
            <p className="text-red-300/90">خطای مخزن کلید: {summary.keyStoreError}</p>
          )}
          {summary.invalidSelections.length > 0 && (
            <div className="space-y-1">
              {summary.invalidSelections.map((issue, i) => (
                <p key={i}>
                  «{fileBaseName(issue.path)}» انتخاب معتبری نبود: {issue.detail}
                </p>
              ))}
            </div>
          )}
          {summary.warnings.length > 0 && (
            <div className="space-y-1">
              <div className="font-semibold text-ink-2">
                هشدارها ({formatNumber(summary.warnings.length)})
              </div>
              {summary.warnings.map((warning, i) => (
                <p key={i}>{warning}</p>
              ))}
            </div>
          )}
          {summary.stagedPaths.length > 0 && (
            <p>
              {formatNumber(summary.stagedPaths.length)} پوشهٔ موقت دانلود حفظ شده است؛
              محتوای آن دست‌نخورده مانده و تا بازبینی شما پاک نمی‌شود.
            </p>
          )}
        </div>
      </details>
    </Card>
  );
}
