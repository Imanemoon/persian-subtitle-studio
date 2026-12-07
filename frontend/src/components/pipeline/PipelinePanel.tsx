import { useEffect, useRef, useState } from "react";
import {
  AlertTriangle,
  Captions,
  CheckCircle2,
  ChevronDown,
  Circle,
  Film,
  FolderOpen,
  Home,
  Info,
  Loader2,
  Play,
  RotateCcw,
  Search,
  Square,
  XCircle,
} from "lucide-react";
import { Button, Card, Modal } from "../ui";
import { usePipeline } from "../../hooks/usePipeline";
import { useHardsub } from "../../hooks/useHardsub";
import { ask } from "@tauri-apps/plugin-dialog";
import { listen } from "@tauri-apps/api/event";
import { useTaskFocus } from "../../hooks/useTaskFocus";
import { api } from "../../lib/api";
import {
  DECISION_KIND_TEXT,
  PIPELINE_STAGES,
  friendlyStageLabel,
  optionDetail,
  optionLabel,
  outcomeDetail,
} from "../../lib/pipeline";
import {
  isHardsubEligible,
  isHardsubbedItem,
  isPlayableItem,
  isRedoEligible,
  itemProcessingState,
  recoveryActions,
  type ProcessingTone,
} from "../../lib/processing";
import { faNum, formatDuration } from "../../lib/format";
import { fileBaseName } from "../../lib/videoFiles";
import type {
  PipelineCounts,
  PipelineItemSnapshot,
  PipelineStatus,
  PipelineSummary,
  SearchHint,
} from "../../types/pipeline";
import type { HardsubPlan } from "../../types/hardsub";
import type { OpsProgress, PageId } from "../../types";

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
    startPipeline,
    resolveDecision,
    cancelPipeline,
    dismissSummary,
  } = usePipeline();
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
  const { setFocus, openSoftsub } = useTaskFocus();
  // ---- لیست بلند سریالی: ابتدا ۵ مورد، «نمایش همه» بقیه را باز می‌کند ----
  const [filesExpanded, setFilesExpanded] = useState(false);
  // ---- تنظیم دوباره زیرنویس ----
  const [redoBusy, setRedoBusy] = useState<Set<string>>(new Set());
  const [redoError, setRedoError] = useState<string | null>(null);
  // ---- افزودن زیرنویس جایگزین پس از ناکامی مسیر خودکار ----
  const [importTarget, setImportTarget] = useState<PipelineItemSnapshot | null>(null);
  const [importBusy, setImportBusy] = useState(false);
  const [importError, setImportError] = useState<string | null>(null);
  // ---- استخراج زیرنویس سینک‌شده (تکی و گروهی) ----
  const [extractBusy, setExtractBusy] = useState(false);
  const [extractMessage, setExtractMessage] = useState<string | null>(null);
  const extractSubtitle = async (videoPath: string) => {
    setExtractBusy(true);
    setExtractMessage(null);
    try {
      setExtractMessage(await api.extractSyncedSubtitle(videoPath));
    } catch (e) {
      setExtractMessage(`استخراج ناموفق: ${errorText(e)}`);
    } finally {
      setExtractBusy(false);
    }
  };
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
        ? `استخراج شد: ${faNum(ok)} — ناموفق: ${failed.join("، ")}`
        : `${faNum(ok)} زیرنویس استخراج و به <base>.fa.srt جایگزین شد.`,
    );
  };
  // ---- ETA اجرا: شروع run + تیک یک‌ثانیه‌ای برای به‌روزرسانی تقریب ----
  const runStartedAt = useRef<number | null>(null);
  const [, setEtaTick] = useState(0);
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

  useEffect(() => {
    runStartedAt.current = runActive ? (runStartedAt.current ?? Date.now()) : null;
    if (!runActive) return;
    const timer = setInterval(() => setEtaTick((x) => x + 1), 1000);
    return () => clearInterval(timer);
  }, [runActive]);

  // با تصمیم تازه، انتخاب قبلی نباید روی گزینه‌های جدید بماند.
  useEffect(() => {
    setSelectedOption(null);
  }, [decision?.decisionId]);

  // انتخاب گروهی/پیام‌ها به اجرای قبلی تعلق دارند — با run تازه پاک می‌شوند.
  useEffect(() => {
    setChecked(new Set());
    setFilesExpanded(false);
    setPlanError(null);
    setRedoError(null);
    setExtractMessage(null);
  }, [snapshot?.runId, summary?.runId]);

  if (!snapshot && !summary) return null;

  const eligiblePaths = items.filter(isHardsubEligible).map((item) => item.videoPath);
  const eligibleCount = eligiblePaths.length;
  const checkedCount = eligiblePaths.filter((p) => checked.has(p)).length;
  const hardsubbedPaths = items.filter(isHardsubbedItem).map((item) => item.videoPath);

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

  const confirmHardsub = async () => {
    if (!plan || plan.items.length === 0) return;
    setPlanLoading(true);
    const ok = await startHardsub(plan.items.map((item) => item.videoPath));
    setPlanLoading(false);
    if (ok) {
      setPlan(null);
      setChecked(new Set());
    }
  };

  /**
   * زیرنویس جایگزین برای همهٔ مواردی که مسیر خودکارشان ناکام مانده است.
   * انتخاب یک ZIP فصل، همهٔ قسمت‌های نیازمند را پوشش می‌دهد؛ تطبیق هر عضو
   * با قسمت خودش در بک‌اند انجام می‌شود و هیچ عضوی به زور به قسمت اول نمی‌رود.
   */
  const beginImport = async (sources: string[]) => {
    if (sources.length === 0 || !importTarget) return;
    setImportBusy(true);
    setImportError(null);
    const targets = items
      .filter((item) => item.recovery?.importSubtitle)
      .map((item) => item.videoPath);
    const scopedTargets = targets.length > 0 ? targets : [importTarget.videoPath];
    const ok = await startPipeline(scopedTargets, sources);
    setImportBusy(false);
    if (ok) {
      setImportTarget(null);
    } else {
      setImportError("شروع پردازش زیرنویس جایگزین ناموفق بود؛ دوباره تلاش کنید.");
    }
  };

  const pickImportFiles = async () => {
    const picked = await api.pickSubtitleSources();
    if (picked && picked.length > 0) await beginImport(picked);
  };

  const pickImportFolder = async () => {
    const picked = await api.pickSubtitleFolder();
    if (picked) await beginImport([picked]);
  };

  const status: PipelineStatus | undefined = summary?.status ?? snapshot?.status;
  const counts = summary?.counts ?? snapshot?.counts;
  const message = snapshot?.message;
  const currentFile = snapshot?.currentFile ?? null;
  const stage = snapshot?.stage;
  const total = summary?.items.length ?? snapshot?.total ?? 0;
  const completed = summary
    ? summary.items.filter((item) => item.outcome !== null).length
    : (snapshot?.completed ?? 0);
  const active = runActive ? (snapshot?.active ?? 0) : 0;
  const cancelling = Boolean(snapshot?.cancelling);
  const stageIndex = stage ? PIPELINE_STAGES.indexOf(stage) : -1;
  const waiting = status === "awaitingDecision" || decision !== null;

  // ---- یک عدد برای کل پیشرفت: (اندیس مرحله + کسر درون‌مرحله‌ای) / کل مراحل ----
  const stageInnerFrac =
    runActive && snapshot?.stageProgress && snapshot.stageProgress.total > 0
      ? Math.min(1, snapshot.stageProgress.completed / snapshot.stageProgress.total)
      : 0;
  const finishedAll = total > 0 && completed >= total && !runActive;
  const overall = finishedAll
    ? 1
    : stage && stageIndex >= 0
      ? Math.min(0.99, (stageIndex + stageInnerFrac) / PIPELINE_STAGES.length)
      : total > 0
        ? Math.min(0.99, completed / total)
        : 0;
  const overallPct = Math.round(overall * 100);
  const etaSeconds =
    runActive && runStartedAt.current !== null && overall >= 0.05 && !waiting
      ? Math.max(
          0,
          Math.round(((Date.now() - runStartedAt.current) * (1 - overall)) / overall / 1000),
        )
      : null;
  const playablePath = items.find(isPlayableItem)?.videoPath ?? null;
  const summaryHeadline = summary
    ? summary.status === "cancelled"
      ? "پردازش متوقف شد"
      : summary.status === "failed"
        ? "پردازش کامل نشد"
        : counts && counts.synced + counts.softsubbed + counts.alreadySynced > 0
          ? "ویدیوها آماده‌اند"
          : counts && counts.unchangedLowQuality > 0
            ? "نیازمند بررسی کیفیت"
            : "پایان پردازش"
    : "";
  const headline = runActive
    ? cancelling
      ? "در حال توقف…"
      : waiting
        ? "منتظر انتخاب شما"
        : "در حال پردازش"
    : summaryHeadline;
  const flaggedCount = summary
    ? summary.items.filter((item) => isFlaggedOutcome(item.outcome)).length
    : 0;

  return (
    <div className="w-full space-y-4">
      {/* ---- وضعیت اصلی: الان چه کار می‌کند؟ ---- */}
      <Card className="space-y-4 p-5 sm:p-6">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div className="flex min-w-0 items-start gap-3">
            <StatusIcon status={status} cancelling={cancelling} />
            <div className="min-w-0">
              <h2 className="text-base font-bold text-ink-1">{headline}</h2>
              <p className="mt-1 text-xs leading-5 text-ink-3">
                {runActive
                  ? cancelling
                    ? "درخواست توقف ثبت شد؛ فایل‌های اصلی دست‌نخورده می‌مانند."
                    : waiting
                      ? "برای ادامه، یکی از گزینه‌ها را انتخاب کنید."
                      : "SubSync خودش بررسی، جست‌وجو و هم‌زمان‌سازی را انجام می‌دهد."
                  : summary
                    ? summarySubline(summary, total)
                    : ""}
              </p>
            </div>
          </div>
          <div className="flex shrink-0 items-center gap-2">
            <Button
              className="h-8 px-2.5 text-xs"
              onClick={() => {
                // ترک نمای تسک — کار در پس‌زمینه ادامه می‌یابد و از جعبهٔ
                // تسک‌ها (کنار برنامه) دوباره باز می‌شود
                setFocus(null);
                onNavigate("home");
              }}
              title="بازگشت به خانه — در پس‌زمینه ادامه می‌یابد"
            >
              <Home className="size-3.5" />
              خانه
            </Button>
            {runActive && (
              <Button
                variant="danger"
                className="h-8 px-2.5 text-xs"
                onClick={() => void cancelPipeline()}
                disabled={busy || cancelling}
                loading={busy}
                title="توقف پردازش — فایل‌های اصلی دست‌نخورده می‌مانند"
              >
                <Square className="size-3.5" />
                {cancelling ? "در حال توقف" : "توقف"}
              </Button>
            )}
            {summary && !runActive && (
              <Button className="h-8 px-2.5 text-xs" onClick={dismissSummary}>
                بستن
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
            <div className="flex items-baseline justify-between gap-3">
              <span className="text-xs font-medium text-ink-2">
                {friendlyStageLabel(stage)}
              </span>
              {etaSeconds !== null && (
                <span className="text-[11px] text-ink-3">
                  حدوداً {formatEta(etaSeconds)} دیگر
                </span>
              )}
            </div>
            <div className="flex items-center gap-3">
              <div className="h-2 flex-1 overflow-hidden rounded-full bg-zinc-800">
                <div
                  className={`h-full rounded-full transition-all ${
                    cancelling ? "bg-red-400" : "bg-accent"
                  }`}
                  style={{ width: `${overallPct}%` }}
                />
              </div>
              <span className="min-w-12 text-end text-sm font-bold text-ink-1">
                {faNum(overallPct)}٪
              </span>
            </div>
            <div className="flex flex-wrap items-center justify-between gap-2 text-[11px] text-ink-3">
              <span>
                {faNum(completed)} از {faNum(total)} ویدیو
              </span>
              {active > 1 && <span>{faNum(active)} ویدیو هم‌زمان</span>}
            </div>
            {currentFile && (
              <div className="flex items-center gap-2 border-t border-line/60 pt-2.5">
                <span className="shrink-0 text-[11px] text-ink-3">در حال کار روی</span>
                <span
                  dir="ltr"
                  className="min-w-0 flex-1 truncate text-start font-mono text-xs text-ink-2"
                  title={currentFile}
                >
                  {fileBaseName(currentFile)}
                </span>
              </div>
            )}
            {message && (
              <p className="text-[11px] leading-5 text-ink-3">{message}</p>
            )}
          </div>
        )}

        {summary && counts && !runActive && (
          <div className="space-y-3">
            <ResultChips counts={counts} />
            {flaggedCount > 0 && (
              <p className="text-xs leading-5 text-amber-300/90">
                {faNum(flaggedCount)} مورد نیاز به بررسی دارد — از فهرست پایین اقدام
                کنید.
              </p>
            )}
            <p className="text-xs leading-5 text-ink-2">
              {summary.status === "cancelled"
                ? "پردازش با درخواست شما متوقف شد؛ فایل‌های اصلی دست‌نخورده ماندند."
                : summary.status === "failed"
                  ? "همهٔ ویدیوها به نتیجه نرسیدند؛ موارد باقی‌مانده در فهرست مشخص‌اند."
                  : "همهٔ ویدیوها به نتیجهٔ نهایی رسیدند."}
            </p>

            {(playablePath || eligibleCount > 0) && (
              <div className="flex flex-wrap items-center gap-2 border-t border-line/60 pt-3">
                {playablePath && (
                  <>
                    <Button
                      variant="primary"
                      className="h-9 px-3.5 text-xs"
                      onClick={() => void api.playVideo(playablePath)}
                      title="پخش با پخش‌کنندهٔ پیش‌فرض ویندوز"
                    >
                      <Play className="size-3.5" />
                      پخش ویدیو
                    </Button>
                    <Button
                      className="h-9 px-3 text-xs"
                      onClick={() => void api.revealInStorage(playablePath)}
                      title="باز کردن پوشهٔ محل ذخیره در Explorer"
                    >
                      <FolderOpen className="size-3.5" />
                      محل ذخیره
                    </Button>
                  </>
                )}
                {eligibleCount > 0 && (
                  <Button
                    className="h-9 px-3 text-xs"
                    disabled={planLoading}
                    loading={planLoading}
                    onClick={() => void requestHardsub(eligiblePaths)}
                    title="حک کردن زیرنویس داخل تصویر برای همهٔ موارد آماده"
                  >
                    <Film className="size-3.5" />
                    زیرنویس روی تصویر ({faNum(eligibleCount)})
                  </Button>
                )}
              </div>
            )}

            {(playablePath || eligibleCount > 0) && (
              <details className="group text-xs">
                <summary className="cursor-pointer text-ink-3 transition-colors hover:text-ink-2">
                  ابزارهای بیشتر
                </summary>
                <div className="mt-2 flex flex-wrap gap-2">
                  {playablePath && (
                    <>
                      <Button
                        className="h-8 px-2.5 text-[11px]"
                        disabled={redoBusy.has(playablePath)}
                        loading={redoBusy.has(playablePath)}
                        onClick={() => void redoSubtitle(playablePath)}
                        title="دانلود تازه + سینک با روش متفاوت"
                      >
                        <RotateCcw className="size-3.5" />
                        تنظیم دوباره
                      </Button>
                      <Button
                        className="h-8 px-2.5 text-[11px]"
                        disabled={extractBusy}
                        loading={extractBusy}
                        onClick={() => void extractSubtitle(playablePath)}
                        title="زیرنویس سینک‌شدهٔ نهایی را کنار ویدیو می‌گذارد"
                      >
                        <Captions className="size-3.5" />
                        استخراج زیرنویس
                      </Button>
                    </>
                  )}
                  {eligibleCount > 0 && (
                    <Button
                      className="h-8 px-2.5 text-[11px]"
                      disabled={extractBusy}
                      loading={extractBusy}
                      onClick={() => void extractAllSubtitles()}
                    >
                      <Captions className="size-3.5" />
                      استخراج همه ({faNum(eligibleCount)})
                    </Button>
                  )}
                </div>
                <p className="mt-1.5 text-[11px] leading-5 text-ink-3">
                  سینک درست نیست؟ «تنظیم دوباره» این بار با روش دیگری سینک می‌کند.
                </p>
              </details>
            )}

            {extractMessage && (
              <p className="text-[11px] leading-5 text-ink-2">{extractMessage}</p>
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

      {/* ---- زیرنویس روی تصویر: افزودن زیرنویس همراه ---- */}
      {!runActive && hardsubbedPaths.length > 0 && (
        <Card className="flex flex-wrap items-center justify-between gap-3 border-accent/30 p-4">
          <div className="min-w-0">
            <div className="text-sm font-semibold text-ink-1">
              {faNum(hardsubbedPaths.length)} ویدیو زیرنویس روی تصویر دارد
            </div>
            <p className="mt-0.5 text-[11px] leading-5 text-ink-3">
              برای همه‌شان زیرنویس جداگانه کنار فایل اضافه کنید؛ سپس با اجرای
              دوباره، هم‌تراز و آماده می‌شود.
            </p>
          </div>
          <Button
            className="h-9 shrink-0 px-3 text-xs"
            disabled={planLoading}
            onClick={() => openSoftsub(hardsubbedPaths)}
          >
            <Captions className="size-3.5" />
            افزودن زیرنویس همراه ({faNum(hardsubbedPaths.length)})
          </Button>
        </Card>
      )}

      {/* ---- فهرست ویدیوها ---- */}
      {items.length > 0 ? (
        <Card className="overflow-hidden">
          <div className="flex flex-wrap items-center justify-between gap-2 border-b border-line px-4 py-3">
            <div>
              <div className="text-sm font-semibold text-ink-1">ویدیوها</div>
              <div className="text-[11px] text-ink-3">
                {faNum(items.length)} مورد
                {summary ? " — نتیجهٔ نهایی" : " — در حال پردازش"}
              </div>
            </div>
            {!runActive && eligibleCount > 0 && (
              <div className="flex flex-wrap items-center gap-2">
                <label className="flex cursor-pointer items-center gap-1.5 text-[11px] text-ink-3">
                  <input
                    type="checkbox"
                    className="size-3.5 accent-emerald-500"
                    checked={eligibleCount > 0 && checkedCount === eligibleCount}
                    onChange={toggleAllChecked}
                  />
                  انتخاب همه
                </label>
                <Button
                  className="h-8 px-2.5 text-[11px]"
                  disabled={checkedCount === 0 || planLoading}
                  loading={planLoading}
                  onClick={() =>
                    void requestHardsub(eligiblePaths.filter((p) => checked.has(p)))
                  }
                >
                  <Film className="size-3.5" />
                  زیرنویس روی تصویر ({faNum(checkedCount)})
                </Button>
              </div>
            )}
          </div>
          <div>
            {(filesExpanded ? items.slice(0, 300) : items.slice(0, 5)).map((item) => (
              <ItemRow
                key={item.videoPath}
                item={item}
                showActions={!runActive && eligibleCount > 0}
                checked={checked.has(item.videoPath)}
                onToggle={() => toggleChecked(item.videoPath)}
                onHardsub={() => void requestHardsub([item.videoPath])}
                showSoftsub={!runActive && isHardsubbedItem(item)}
                onSoftsub={() => openSoftsub([item.videoPath])}
                showRedo={!runActive && isRedoEligible(item)}
                redoBusy={redoBusy.has(item.videoPath)}
                onRedo={() => void redoSubtitle(item.videoPath)}
                onImport={() => setImportTarget(item)}
              />
            ))}
          </div>
          {items.length > 5 && (
            <button
              onClick={() => setFilesExpanded((prev) => !prev)}
              className="w-full border-t border-line px-4 py-2.5 text-center text-xs text-ink-3 transition-colors hover:bg-surface-2/40 hover:text-ink-1"
            >
              {filesExpanded
                ? "نمایش کمتر"
                : `نمایش همهٔ ${faNum(items.length)} مورد`}
            </button>
          )}
          {planError && (
            <p className="flex items-start gap-1.5 border-t border-line px-4 py-2.5 text-xs leading-5 text-red-300">
              <AlertTriangle className="mt-0.5 size-3.5 shrink-0" />
              {planError}
            </p>
          )}
          {redoError && (
            <p className="flex items-start gap-1.5 border-t border-line px-4 py-2.5 text-xs leading-5 text-red-300">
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
        <Card className="p-8 text-center text-xs text-ink-3">
          این اجرا ویدیویی برای نمایش ندارد.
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
        title="تأیید زیرنویس روی تصویر"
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
                شروع ({faNum(plan.items.length)} مورد)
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
                    {faNum(plan.items.length - 100)} مورد دیگر…
                  </p>
                )}
              </div>
            )}
            {plan.skipped.length > 0 && (
              <div className="space-y-1 rounded-lg border border-amber-500/30 bg-amber-500/5 p-3">
                <div className="text-xs font-semibold text-amber-300">
                  رد شده ({faNum(plan.skipped.length)})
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
                    {faNum(plan.skipped.length - 20)} مورد دیگر…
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

      {/* ---- افزودن زیرنویس جایگزین — فقط برای موارد بدون نتیجهٔ خودکار ---- */}
      <Modal
        open={importTarget !== null}
        title="افزودن زیرنویس فارسی"
        onClose={() => {
          if (importBusy) return;
          setImportTarget(null);
          setImportError(null);
        }}
      >
        <div className="space-y-4 text-sm">
          <p className="leading-6 text-ink-2">
            یک فایل زیرنویس، یک پوشه یا یک ZIP انتخاب کنید. برنامه خودش
            زیرنویس‌های فارسی معتبر را پیدا می‌کند، هر فایل را به قسمت خودش
            نسبت می‌دهد و سپس سینک و خروجی را ادامه می‌دهد.
          </p>
          {importTarget && (
            <div className="rounded-lg border border-line bg-surface-2/60 px-3 py-2">
              <div className="text-[11px] text-ink-3">ویدیوی نیازمند زیرنویس</div>
              <div dir="ltr" className="truncate text-start font-mono text-xs text-ink-1">
                {importTarget.videoFileName}
              </div>
            </div>
          )}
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
            بازنویسی نمی‌شوند.
          </p>
          {importError && (
            <p className="flex items-start gap-1.5 text-xs leading-5 text-red-300">
              <AlertTriangle className="mt-0.5 size-3.5 shrink-0" />
              {importError}
            </p>
          )}
        </div>
      </Modal>
    </div>
  );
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

const ROW_CHIP: Record<ProcessingTone, string> = {
  success: "bg-emerald-500/10 text-emerald-400",
  warn: "bg-amber-500/10 text-amber-400",
  danger: "bg-red-500/10 text-red-400",
  info: "bg-sky-500/10 text-sky-400",
  neutral: "bg-zinc-800/60 text-ink-3",
};

const ROW_ICON_COLOR: Record<ProcessingTone, string> = {
  success: "text-emerald-400",
  warn: "text-amber-400",
  danger: "text-red-400",
  info: "text-sky-400",
  neutral: "text-ink-3",
};

function RowStatusIcon({
  tone,
  active,
}: {
  tone: ProcessingTone;
  active: boolean;
}) {
  if (active) {
    return <Loader2 className={`size-4 shrink-0 animate-spin ${ROW_ICON_COLOR[tone]}`} />;
  }
  if (tone === "success") {
    return <CheckCircle2 className={`size-4 shrink-0 ${ROW_ICON_COLOR[tone]}`} />;
  }
  if (tone === "warn") {
    return <AlertTriangle className={`size-4 shrink-0 ${ROW_ICON_COLOR[tone]}`} />;
  }
  if (tone === "danger") {
    return <XCircle className={`size-4 shrink-0 ${ROW_ICON_COLOR[tone]}`} />;
  }
  if (tone === "info") {
    return <Info className={`size-4 shrink-0 ${ROW_ICON_COLOR[tone]}`} />;
  }
  return <Circle className={`size-3.5 shrink-0 ${ROW_ICON_COLOR[tone]}`} />;
}

function ItemRow({
  item,
  showActions,
  checked,
  onToggle,
  onHardsub,
  showSoftsub,
  onSoftsub,
  showRedo,
  redoBusy,
  onRedo,
  onImport,
}: {
  item: PipelineItemSnapshot;
  showActions: boolean;
  checked: boolean;
  onToggle: () => void;
  onHardsub: () => void;
  showSoftsub: boolean;
  onSoftsub: () => void;
  showRedo: boolean;
  redoBusy: boolean;
  onRedo: () => void;
  onImport: () => void;
}) {
  const [searchMessage, setSearchMessage] = useState<string | null>(null);
  const openInternetSearch = async () => {
    setSearchMessage("در حال آماده‌سازی جست‌وجو…");
    try {
      const outcome = await api.openInternetSearch(item.videoPath);
      setSearchMessage(`${outcome.message} — «${outcome.query}»`);
    } catch (e) {
      setSearchMessage(`آماده‌سازی جست‌وجو ناموفق بود: ${String(e)}`);
    }
  };
  const state = itemProcessingState(item);
  const detail = item.outcome ? outcomeDetail(item.outcome) : null;
  const reason =
    item.stageStatus.kind === "failed" || item.stageStatus.kind === "skipped"
      ? item.stageStatus.reason
      : null;
  const active = item.stageStatus.kind === "inProgress";
  const playable = isPlayableItem(item);
  const hardsubbable = isHardsubEligible(item);
  const actions = recoveryActions(item.recovery);
  const hasDetails =
    Boolean(detail) ||
    Boolean(reason) ||
    playable ||
    (showActions && hardsubbable) ||
    showSoftsub ||
    showRedo ||
    item.importedSubtitle != null ||
    (item.sidecarConflicts?.length ?? 0) > 0;

  return (
    <details className="group border-b border-line/60 last:border-0">
      <summary className="flex cursor-pointer list-none items-center gap-2.5 px-4 py-3 transition-colors hover:bg-surface-2/40">
        {showActions && hardsubbable && (
          // داخل summary است — toggle جزئیات با stop/prevent خنثی می‌شود
          <input
            type="checkbox"
            className="size-3.5 shrink-0 accent-emerald-500"
            checked={checked}
            onClick={(e) => {
              e.stopPropagation();
              e.preventDefault();
            }}
            onChange={onToggle}
            aria-label={`انتخاب ${item.videoFileName} برای زیرنویس روی تصویر`}
          />
        )}
        <RowStatusIcon tone={state.tone} active={active} />
        <span className="min-w-0 flex-1">
          <span
            dir="ltr"
            className="block truncate text-start text-sm text-ink-1"
            title={item.videoPath}
          >
            {item.videoFileName}
          </span>
          {active && (
            <span className="mt-1.5 block h-0.5 overflow-hidden rounded-full bg-zinc-800">
              <span className="block h-full w-1/3 animate-progress rounded-full bg-sky-400/70" />
            </span>
          )}
        </span>
        {playable && (
          <Button
            variant="ghost"
            className="h-7 w-7 shrink-0 p-0"
            onClick={(e) => {
              e.stopPropagation();
              e.preventDefault();
              void api.playVideo(item.videoPath);
            }}
            title="پخش با پخش‌کنندهٔ پیش‌فرض ویندوز"
          >
            <Play className="size-3.5" />
          </Button>
        )}
        <span
          className={`max-w-44 shrink-0 truncate rounded-md px-2 py-1 text-[11px] ${ROW_CHIP[state.tone]}`}
          title={state.label}
        >
          {state.label}
        </span>
        {hasDetails && (
          <ChevronDown className="size-3.5 shrink-0 text-ink-3 transition-transform group-open:rotate-180" />
        )}
      </summary>

      {/* اقدام‌های بازیابی — فقط وقتی بک‌اند همین‌ها را مجاز کرده است */}
      {actions.length > 0 && (
        <div className="flex flex-wrap items-center gap-2 border-t border-line/40 bg-amber-500/5 px-4 py-2 ps-10">
          <p className="min-w-0 flex-1 text-[11px] leading-5 text-ink-2">
            {item.recovery?.message}
          </p>
          {actions.includes("internetSearch") && (
            <Button
              className="h-7 shrink-0 px-2.5 text-[11px]"
              onClick={(e) => {
                e.stopPropagation();
                void openInternetSearch();
              }}
              title="پرس‌وجوی آماده در Chrome — جست‌وجو خودکار ارسال نمی‌شود"
            >
              <Search className="size-3.5" />
              جست‌وجو در اینترنت
            </Button>
          )}
          {actions.includes("importSubtitle") && (
            <Button
              variant="primary"
              className="h-7 shrink-0 px-2.5 text-[11px]"
              onClick={(e) => {
                e.stopPropagation();
                onImport();
              }}
              title="افزودن فایل، پوشه یا ZIP زیرنویس برای همین قسمت"
            >
              <Captions className="size-3.5" />
              افزودن زیرنویس
            </Button>
          )}
          {searchMessage && (
            <p className="w-full text-[11px] leading-5 text-ink-3">{searchMessage}</p>
          )}
        </div>
      )}

      {hasDetails && (
        <div className="space-y-2 border-t border-line/40 bg-surface-2/20 px-4 py-3 ps-10">
          <div className="flex flex-wrap gap-1.5">
            {showActions && hardsubbable && (
              <Button
                className="h-7 px-2.5 text-[11px]"
                onClick={(e) => {
                  e.stopPropagation();
                  onHardsub();
                }}
                title="حک کردن زیرنویس داخل تصویر — خروجی فایل جدید کنار ویدیو"
              >
                <Film className="size-3.5" />
                زیرنویس روی تصویر
              </Button>
            )}
            {showSoftsub && (
              <Button
                className="h-7 px-2.5 text-[11px]"
                onClick={(e) => {
                  e.stopPropagation();
                  onSoftsub();
                }}
                title="دانلود یا انتخاب فایل زیرنویس همراه — هم‌نام کنار ویدیو"
              >
                <Captions className="size-3.5" />
                زیرنویس همراه
              </Button>
            )}
            {showRedo && (
              <Button
                className="h-7 px-2.5 text-[11px]"
                disabled={redoBusy}
                loading={redoBusy}
                onClick={(e) => {
                  e.stopPropagation();
                  onRedo();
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

function summarySubline(summary: PipelineSummary, total: number): string {
  if (summary.status === "cancelled") {
    return `${faNum(total)} ویدیو — پردازش پیش از تکمیل متوقف شد.`;
  }
  if (summary.status === "failed") {
    return `${faNum(total)} ویدیو — جزئیات موارد باقی‌مانده در فهرست آمده است.`;
  }
  return `${faNum(total)} ویدیو — ${formatDuration(summary.durationMs)}`;
}

function isFlaggedOutcome(outcome: PipelineItemSnapshot["outcome"]): boolean {
  switch (outcome?.kind) {
    case "failed":
    case "outputConflict":
    case "unchangedLowQuality":
    case "needsReview":
    case "needsApiKey":
    case "keyStoreUnavailable":
      return true;
    default:
      return false;
  }
}

const RESULT_CHIPS: Array<{
  key: keyof PipelineCounts;
  label: string;
  tone: ProcessingTone;
}> = [
  { key: "synced", label: "سینک شد", tone: "success" },
  { key: "softsubbed", label: "زیرنویس کنار فایل", tone: "success" },
  { key: "hardsubbed", label: "زیرنویس روی تصویر", tone: "info" },
  { key: "alreadySynced", label: "از قبل آماده", tone: "success" },
  { key: "unchangedLowQuality", label: "کیفیت پایین", tone: "warn" },
  { key: "needsReview", label: "نیازمند بررسی", tone: "warn" },
  { key: "conflicts", label: "خروجی موجود", tone: "warn" },
  { key: "needsApiKey", label: "نیازمند تنظیم منبع", tone: "warn" },
  { key: "keyStoreUnavailable", label: "خطای دسترسی", tone: "danger" },
  { key: "skipped", label: "انجام نشد", tone: "neutral" },
  { key: "failed", label: "ناموفق", tone: "danger" },
];

function ResultChips({ counts }: { counts: PipelineCounts }) {
  const visible = RESULT_CHIPS.filter(({ key }) => counts[key] > 0);
  if (visible.length === 0) return null;
  return (
    <div className="flex flex-wrap gap-1.5">
      {visible.map(({ key, label, tone }) => (
        <span
          key={key}
          className={`inline-flex items-center gap-1 rounded-full px-2.5 py-1 text-[11px] ${ROW_CHIP[tone]}`}
        >
          <span>{label}</span>
          <span className="font-bold">{faNum(counts[key])}</span>
        </span>
      ))}
    </div>
  );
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
                هشدارها ({faNum(summary.warnings.length)})
              </div>
              {summary.warnings.map((warning, i) => (
                <p key={i}>{warning}</p>
              ))}
            </div>
          )}
          {summary.stagedPaths.length > 0 && (
            <p>
              {faNum(summary.stagedPaths.length)} پوشهٔ موقت دانلود حفظ شده است؛
              محتوای آن دست‌نخورده مانده و تا بازبینی شما پاک نمی‌شود.
            </p>
          )}
        </div>
      </details>
    </Card>
  );
}

/** نمایش تقریبی زمان باقی‌مانده — از نسبت elapsed/progress واقعی، بدون دقت کاذب. */
function formatEta(seconds: number): string {
  const s = Math.max(0, Math.round(seconds));
  if (s < 60) return `${faNum(s)} ثانیه`;
  const m = Math.round(s / 60);
  if (m < 60) return `${faNum(m)} دقیقه`;
  const h = Math.floor(m / 60);
  return `${faNum(h)} ساعت و ${faNum(m % 60)} دقیقه`;
}

function errorText(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return String(error);
}
