import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  AlertTriangle,
  ArrowLeft,
  CheckCircle2,
  Info,
  X,
} from "lucide-react";
import { useAppData } from "../hooks/useAppData";
import { usePipeline } from "../hooks/usePipeline";
import { useHardsub } from "../hooks/useHardsub";
import { HardsubPanel } from "../components/hardsub/HardsubPanel";
import { useTaskFocus } from "../hooks/useTaskFocus";
import { PipelinePanel } from "../components/pipeline/PipelinePanel";
import { CinemaCorner } from "../components/cinema/CinemaCorner";
import { DropZone } from "../components/home/DropZone";
import { useNativeFileDrop } from "../hooks/useNativeFileDrop";
import {
  folderBaseName,
  isPathInside,
  isSupportedVideoFile,
} from "../lib/videoFiles";
import { api } from "../lib/api";
import type { DroppedPathIssue } from "../lib/api";
import { describeRejectedItems, dedupePaths } from "../lib/home";
import { formatNumber } from "../lib/format";
import type { PageId, ProcessingPreset, ScanSummary } from "../types";
import { PrecheckModal } from "../components/history/PrecheckModal";
import type { HistoryPrecheckMatch } from "../types/history";

type NoticeTone = "success" | "info" | "warning" | "error";

interface HomeNotice {
  tone: NoticeTone;
  text: string;
  details?: string[];
}

interface IntakeState {
  folderName: string;
  index: number;
  total: number;
}

interface PrecheckState {
  paths: string[];
  matches: HistoryPrecheckMatch[];
  details: string[];
}

/**
 * صفحهٔ خانه — «فایل‌ها را رها کن، بقیه با SubSync».
 *
 * دو حالت دارد: نمای خالی که تمام تمرکزش روی ناحیهٔ رها کردن است، و نمای
 * پردازش که ناحیه را به یک نوار فشرده تبدیل می‌کند تا فهرست ویدیوها محتوای
 * اصلی باشد. همهٔ داده‌ها از بک‌اند می‌آید؛ هیچ پیشرفت یا نتیجه‌ای ساختگی نیست.
 */
export function Home({ onNavigate }: { onNavigate: (page: PageId) => void }) {
  const {
    settings,
    reloadSettings,
    setFolderSelection,
    setFileSelection,
    clearSelection,
    scanning,
    progress,
    startScan,
    stopScan,
  } = useAppData();
  const {
    runActive,
    summary,
    busy,
    startPipeline,
    actionError,
    clearActionError,
  } = usePipeline();
  const { focus, setFocus } = useTaskFocus();
  const hardsub = useHardsub();

  const [notice, setNotice] = useState<HomeNotice | null>(null);
  const [precheck, setPrecheck] = useState<PrecheckState | null>(null);
  const [classifying, setClassifying] = useState(false);
  const [intake, setIntake] = useState<IntakeState | null>(null);
  const [presetSaving, setPresetSaving] = useState(false);

  /** قفل همگام برای جلوگیری از دو شروع/دو ورودی موازی */
  const intakeLockRef = useRef(false);
  const classifyLockRef = useRef(false);
  const startingRef = useRef(false);
  const mountedRef = useRef(true);
  const scanWaiterRef = useRef<((summary: ScanSummary | null) => void) | null>(null);

  // هوک فقط توسعه (DEV) برای اعتبارسنجی واقعی وضعیت‌ها از طریق CDP —
  // در بیلد نهایی حذف می‌شود و هیچ دسترسی‌ای به کاربر نمی‌دهد.
  useEffect(() => {
    if (import.meta.env.DEV) {
      (window as unknown as Record<string, unknown>).__subsync_dev = {
        setFolderSelection,
        setFileSelection,
        clearSelection,
        startPipeline,
      };
    }
  }, [setFolderSelection, setFileSelection, clearSelection, startPipeline]);

  // پایان اسکن از رویداد واقعی بک‌اند — همان اسکنی که همین صفحه شروع کرده.
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    (async () => {
      const un = await listen<ScanSummary>("scan:done", (event) => {
        const waiter = scanWaiterRef.current;
        scanWaiterRef.current = null;
        waiter?.(event.payload);
      });
      if (disposed) un();
      else unlisten = un;
    })().catch(() => {
      // بدون شنونده، مسیر انتخاب پوشه فقط پیام خطا می‌دهد؛ بقیهٔ برنامه مستقل است.
    });

    return () => {
      disposed = true;
      unlisten?.();
      scanWaiterRef.current?.(null);
      scanWaiterRef.current = null;
    };
  }, []);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  // پیام موفقیت کوتاه است؛ هشدارها تا اقدام بعدی می‌مانند.
  useEffect(() => {
    if (notice?.tone !== "success") return;
    const timer = window.setTimeout(() => setNotice(null), 5_000);
    return () => window.clearTimeout(timer);
  }, [notice]);

  const scanFolderAndWait = useCallback(
    (root: string) =>
      new Promise<ScanSummary | null>((resolve, reject) => {
        scanWaiterRef.current = resolve;
        startScan(root).catch((error) => {
          if (scanWaiterRef.current === resolve) scanWaiterRef.current = null;
          reject(error);
        });
      }),
    [startScan],
  );

  const startNow = useCallback(
    async (rawPaths: string[], details: string[] = []) => {
      if (!mountedRef.current || startingRef.current) return;
      if (runActive) {
        setNotice({
          tone: "warning",
          text: "یک پردازش در جریان است؛ پس از پایان دوباره تلاش کنید.",
        });
        return;
      }
      if (busy) {
        setNotice({ tone: "info", text: "درخواست شروع در جریان است…" });
        return;
      }
      const { unique, duplicates } = dedupePaths(rawPaths);
      const allDetails = [...details];
      if (duplicates > 0) {
        allDetails.push(`${formatNumber(duplicates)} مورد تکراری نادیده گرفته شد.`);
      }
      if (unique.length === 0) {
        setNotice({
          tone: "error",
          text: "ویدیوی قابل پردازشی برای شروع پیدا نشد.",
          details: allDetails,
        });
        return;
      }

      startingRef.current = true;
      clearActionError();
      const ok = await startPipeline(unique);
      startingRef.current = false;
      if (!ok || !mountedRef.current) return;

      setFocus("pipeline");
      clearSelection();
      setNotice(
        allDetails.length > 0
          ? {
              tone: "warning",
              text: `${formatNumber(unique.length)} ویدیو شروع شد؛ چند مورد نادیده گرفته شد.`,
              details: allDetails,
            }
          : {
              tone: "success",
              text: `${formatNumber(unique.length)} ویدیو به پردازش اضافه شد.`,
            },
      );
    },
    [busy, clearActionError, clearSelection, runActive, setFocus, startPipeline],
  );

  /**
   * شروع با همان قرارداد فعلی: چند فایل واقعی به pipeline می‌روند. هشدار
   * «قبلاً پردازش‌شده» مشاوره‌ای است؛ فقط با ادامهٔ صریح کاربر رد می‌شود.
   */
  const beginPipeline = useCallback(
    async (rawPaths: string[], details: string[] = []) => {
      if (!mountedRef.current || startingRef.current) return;
      const { unique, duplicates } = dedupePaths(rawPaths);
      const allDetails = [...details];
      if (duplicates > 0) {
        allDetails.push(`${formatNumber(duplicates)} مورد تکراری نادیده گرفته شد.`);
      }
      if (unique.length === 0) {
        setNotice({
          tone: "error",
          text: "ویدیوی قابل پردازشی پیدا نشد.",
          details: allDetails,
        });
        return;
      }

      startingRef.current = true;
      clearActionError();
      try {
        const matches = await api.checkHistoryPrecheck(unique);
        if (matches.length > 0) {
          setPrecheck({ paths: unique, matches, details: allDetails });
          return;
        }
      } catch {
        // precheck مشاوره‌ای است — خطای آن پردازش را نمی‌بندد.
      } finally {
        startingRef.current = false;
      }
      if (!mountedRef.current) return;
      await startNow(unique, allDetails);
    },
    [clearActionError, startNow],
  );

  const scanActive = intake !== null;

  /**
   * اسکن پوشه‌ها یکی‌یکی با Scanner واقعی، سپس شروع خودکار با همهٔ
   * ویدیوهای پیدا‌شده. هیچ مسیر یا تعدادی حدس زده نمی‌شود.
   */
  const runIntake = useCallback(
    async (
      directVideos: string[],
      folders: string[],
      rejected: DroppedPathIssue[] = [],
    ) => {
      if (!mountedRef.current) return;
      if (intakeLockRef.current) {
        setNotice({
          tone: "info",
          text: "در حال شناسایی موارد قبلی هستم؛ چند لحظه صبر کنید.",
        });
        return;
      }
      if (runActive) {
        setNotice({
          tone: "warning",
          text: "یک پردازش در جریان است؛ پس از پایان می‌توانید ویدیوی تازه اضافه کنید.",
        });
        return;
      }
      if (busy) {
        setNotice({ tone: "info", text: "در حال شروع پردازش…" });
        return;
      }
      if (scanning) {
        setNotice({
          tone: "warning",
          text: "یک اسکن در جریان است؛ پس از پایان دوباره تلاش کنید.",
        });
        return;
      }

      intakeLockRef.current = true;
      const collected = [...directVideos];
      const emptyFolders: string[] = [];
      setNotice(null);
      try {
        for (let index = 0; index < folders.length; index += 1) {
          if (!mountedRef.current) return;
          const folder = folders[index];
          setIntake({
            folderName: folderBaseName(folder),
            index: index + 1,
            total: folders.length,
          });
          const scanSummary = await scanFolderAndWait(folder);
          if (!scanSummary || !mountedRef.current) return;
          if (scanSummary.cancelled) {
            setNotice({
              tone: "warning",
              text: "شناسایی متوقف شد؛ پردازشی شروع نشد.",
            });
            return;
          }

          const entries = await api.getLibrary();
          const found = entries
            .filter((entry) => isPathInside(entry.path, folder))
            .map((entry) => entry.path);
          if (found.length === 0) emptyFolders.push(folder);
          collected.push(...found);
        }
        if (!mountedRef.current) return;

        const { unique, duplicates } = dedupePaths(collected);
        const details = describeRejectedItems(rejected);
        if (rejected.length > 3) {
          details.push(`${formatNumber(rejected.length - 3)} موردِ دیگر پذیرفته نشد.`);
        }
        for (const folder of emptyFolders.slice(0, 2)) {
          details.push(`در «${folderBaseName(folder)}» ویدیویی پیدا نشد.`);
        }
        if (emptyFolders.length > 2) {
          details.push(`در ${formatNumber(emptyFolders.length - 2)} پوشهٔ دیگر هم ویدیویی نبود.`);
        }
        if (duplicates > 0) {
          details.push(`${formatNumber(duplicates)} مورد تکراری نادیده گرفته شد.`);
        }

        if (unique.length === 0) {
          setNotice({
            tone: "error",
            text: "ویدیوی پشتیبانی‌شده‌ای پیدا نشد.",
            details,
          });
          return;
        }
        await beginPipeline(unique, details);
      } catch (error) {
        if (mountedRef.current) {
          setNotice({
            tone: "error",
            text: `افزودن ویدیوها ممکن نشد: ${errorText(error)}`,
          });
        }
      } finally {
        intakeLockRef.current = false;
        if (mountedRef.current) setIntake(null);
      }
    },
    [
      beginPipeline,
      busy,
      runActive,
      scanFolderAndWait,
      scanning,
    ],
  );

  const handleDrop = useCallback(
    async (paths: string[]) => {
      if (!mountedRef.current || classifyLockRef.current) return;
      if (precheck !== null) {
        setNotice({
          tone: "info",
          text: "اول تصمیم هشدار پردازش قبلی را مشخص کنید.",
        });
        return;
      }
      if (intakeLockRef.current || scanActive) {
        setNotice({
          tone: "info",
          text: "در حال شناسایی موارد قبلی هستم؛ چند لحظه صبر کنید.",
        });
        return;
      }
      if (runActive) {
        setNotice({
          tone: "warning",
          text: "یک پردازش در جریان است؛ پس از پایان می‌توانید ویدیوی تازه اضافه کنید.",
        });
        return;
      }
      if (busy) {
        setNotice({ tone: "info", text: "در حال شروع پردازش…" });
        return;
      }
      if (scanning) {
        setNotice({
          tone: "warning",
          text: "یک اسکن در جریان است؛ پس از پایان دوباره تلاش کنید.",
        });
        return;
      }

      classifyLockRef.current = true;
      setClassifying(true);
      setNotice(null);
      clearActionError();
      try {
        const dropped = await api.classifyDroppedPaths(paths);
        if (
          dropped.videos.length === 0 &&
          dropped.folders.length === 0
        ) {
          setNotice({
            tone: "error",
            text: "این موارد قابل افزودن نیستند.",
            details: describeRejectedItems(dropped.rejected),
          });
          return;
        }
        await runIntake(dropped.videos, dropped.folders, dropped.rejected);
      } catch (error) {
        if (mountedRef.current) {
          setNotice({
            tone: "error",
            text: `افزودن موارد ممکن نشد: ${errorText(error)}`,
          });
        }
      } finally {
        classifyLockRef.current = false;
        if (mountedRef.current) setClassifying(false);
      }
    },
    [busy, clearActionError, precheck, runActive, runIntake, scanActive, scanning],
  );

  const dragging = useNativeFileDrop(handleDrop);

  const chooseFiles = async () => {
    if (precheck !== null) {
      setNotice({
        tone: "info",
        text: "اول تصمیم هشدار پردازش قبلی را مشخص کنید.",
      });
      return;
    }
    if (intakeLockRef.current || scanning || busy || runActive) {
      setNotice({
        tone: "warning",
        text: runActive
          ? "یک پردازش در جریان است؛ پس از پایان دوباره تلاش کنید."
          : "الان نمی‌توان ویدیوی تازه اضافه کرد؛ چند لحظه صبر کنید.",
      });
      return;
    }
    setNotice(null);
    clearActionError();
    const picked = await api.pickVideos();
    if (!picked || picked.length === 0) return;
    const supported = picked.filter(isSupportedVideoFile);
    const skipped = picked.length - supported.length;
    if (supported.length === 0) {
      setNotice({
        tone: "error",
        text: "فایل ویدیویی پشتیبانی‌شده‌ای انتخاب نشد.",
        details: describeRejectedItems(
          picked.map((path) => ({
            path,
            reason: "فرمت ویدیویی پشتیبانی نمی‌شود",
          })),
        ),
      });
      return;
    }
    setFileSelection(supported);
    await beginPipeline(
      supported,
      skipped > 0
        ? [`${formatNumber(skipped)} فایل غیر ویدیویی نادیده گرفته شد.`]
        : [],
    );
  };

  const chooseFolder = async () => {
    if (precheck !== null) {
      setNotice({
        tone: "info",
        text: "اول تصمیم هشدار پردازش قبلی را مشخص کنید.",
      });
      return;
    }
    if (intakeLockRef.current || scanning || busy || runActive) {
      setNotice({
        tone: "warning",
        text: runActive
          ? "یک پردازش در جریان است؛ پس از پایان دوباره تلاش کنید."
          : "الان نمی‌توان پوشهٔ تازه‌ای اضافه کرد؛ چند لحظه صبر کنید.",
      });
      return;
    }
    setNotice(null);
    clearActionError();
    const picked = await api.pickFolder();
    if (!picked) return;
    setFolderSelection(picked);
    await runIntake([], [picked]);
  };

  const confirmPrecheck = () => {
    if (!precheck) return;
    const { paths, details } = precheck;
    setPrecheck(null);
    void startNow(paths, details);
  };

  const activeScan = intake
    ? {
        folderName: intake.folderName,
        index: intake.index,
        total: intake.total,
        videosFound: progress?.videosFound ?? null,
        onStop: () => void stopScan(),
      }
    : null;

  const intakeBusy = classifying || intake !== null;
  const selectedPreset = settings?.processingPreset ?? "recommended";
  const savePreset = async (processingPreset: ProcessingPreset) => {
    if (!settings || presetSaving || processingPreset === selectedPreset) return;
    setPresetSaving(true);
    setNotice(null);
    try {
      await api.saveSettings({ ...settings, processingPreset });
      await reloadSettings();
      setNotice({ tone: "success", text: "روش پردازش ذخیره شد." });
    } catch (error) {
      setNotice({
        tone: "error",
        text: `ذخیرهٔ روش پردازش ناموفق بود: ${String(error)}`,
      });
    } finally {
      setPresetSaving(false);
    }
  };

  const noticeNode = notice ? (
    <NoticeBanner notice={notice} onDismiss={() => setNotice(null)} />
  ) : actionError ? (
    <NoticeBanner
      notice={{ tone: "error", text: actionError }}
      onDismiss={clearActionError}
    />
  ) : null;

  // نمای تسک — تا وقتی کاربر روی همان تسک فوکوس دارد، حتی در فاصلهٔ کوتاه
  // بین State پایانی و رسیدن Summary، همین نما حفظ می‌شود؛ بازگشت موقت به
  // Home ممنوع است. ترک آن فقط با «خانه»/«بازگشت»/«بستن» انجام می‌شود.
  if (focus === "pipeline") {
    return (
      <div className="flex h-full min-h-0 flex-col overflow-hidden">
        <div
          data-testid="pipeline-scroll"
          className="min-h-0 flex-1 overflow-y-auto px-4 pb-60 pt-5 sm:px-6 lg:px-8"
        >
          <div
            data-testid="pipeline-content"
            className="animate-rise-in mx-auto w-full max-w-6xl space-y-4 sm:space-y-5"
          >
            <DropZone
              variant="compact"
              dragging={dragging}
              busy={intakeBusy}
              blocked={runActive}
              scan={activeScan}
              onChooseFiles={() => void chooseFiles()}
              onChooseFolder={() => void chooseFolder()}
            />
            {noticeNode}
            <PipelinePanel onNavigate={onNavigate} />
          </div>
        </div>
        <CinemaCorner />
        <PrecheckModal
          open={precheck !== null}
          matches={precheck?.matches ?? []}
          busy={busy}
          onContinue={confirmPrecheck}
          onClose={() => setPrecheck(null)}
        />
      </div>
    );
  }

  if (focus === "hardsub" && (hardsub.runActive || hardsub.snapshot || hardsub.summary)) {
    return (
      <div className="flex h-full flex-col items-center overflow-y-auto px-6 py-8">
        <HardsubPanel onNavigate={onNavigate} />
      </div>
    );
  }

  return (
    <div className="flex h-full flex-col items-center overflow-y-auto px-4 py-8 sm:px-6">
      <div className="my-auto w-full max-w-3xl space-y-4">
        <DropZone
          variant="hero"
          dragging={dragging}
          busy={intakeBusy || scanning}
          scan={activeScan}
          onChooseFiles={() => void chooseFiles()}
          onChooseFolder={() => void chooseFolder()}
        />
        {settings && (
          <fieldset
            disabled={presetSaving || runActive || busy || intakeBusy || scanning}
            className="rounded-xl border border-line bg-surface-1 p-3"
          >
            <legend className="px-1 text-xs font-semibold text-ink-2">
              روش پردازش
            </legend>
            <div className="grid grid-cols-3 gap-2">
              {(
                [
                  {
                    value: "localOnly",
                    label: "فقط لوکال",
                    description: "بدون جست‌وجوی آنلاین",
                  },
                  {
                    value: "recommended",
                    label: "پیشنهادی",
                    description: "انتخاب امن و خودکار",
                  },
                  {
                    value: "complete",
                    label: "کامل",
                    description: "تلاش همگام‌سازی بیشتر",
                  },
                ] as const
              ).map((preset) => (
                <label
                  key={preset.value}
                  className={`cursor-pointer rounded-lg border px-2 py-2 text-start transition-colors focus-within:ring-2 focus-within:ring-accent/50 ${
                    selectedPreset === preset.value
                      ? "border-accent/60 bg-accent/10"
                      : "border-line bg-surface-2/30 hover:bg-surface-2/60"
                  }`}
                >
                  <input
                    className="sr-only"
                    type="radio"
                    name="processingPreset"
                    value={preset.value}
                    checked={selectedPreset === preset.value}
                    onChange={() => void savePreset(preset.value)}
                  />
                  <span className="flex items-center justify-between gap-1 text-xs font-semibold text-ink-1">
                    {preset.label}
                    {selectedPreset === preset.value && (
                      <CheckCircle2
                        aria-hidden="true"
                        className="size-3.5 shrink-0 text-accent-strong"
                      />
                    )}
                  </span>
                  <span className="mt-1 block text-[10px] leading-4 text-ink-3">
                    {preset.description}
                  </span>
                </label>
              ))}
            </div>
          </fieldset>
        )}
        {noticeNode}
        {summary && (
          <button
            onClick={() => setFocus("pipeline")}
            className="group flex w-full items-center gap-3 rounded-xl border border-line bg-surface-1 px-4 py-3 text-start transition-colors hover:bg-surface-2/70"
          >
            <span className="flex size-8 shrink-0 items-center justify-center rounded-lg bg-surface-2 text-accent-strong">
              <Info className="size-4" />
            </span>
            <span className="min-w-0 flex-1">
              <span className="block text-xs font-semibold text-ink-1">
                نتیجهٔ آخرین پردازش
              </span>
              <span className="mt-0.5 block text-[11px] text-ink-3">
                برای دیدن فایل‌ها، وضعیت و اقدام‌های بعدی
              </span>
            </span>
            <span className="shrink-0 text-[11px] text-ink-3 transition-colors group-hover:text-ink-1">
              مشاهده
            </span>
            <ArrowLeft className="size-4 shrink-0 text-ink-3 transition-colors group-hover:text-ink-1" />
          </button>
        )}
        <p className="pt-1 text-center text-[11px] leading-5 text-ink-3">
          پردازش کاملاً خودکار است؛ اگر زیرنویس پیدا نشود، گزینه‌های بازیابی
          کنار همان ویدیو ظاهر می‌شوند.
        </p>
      </div>

      <PrecheckModal
        open={precheck !== null}
        matches={precheck?.matches ?? []}
        busy={busy}
        onContinue={confirmPrecheck}
        onClose={() => setPrecheck(null)}
      />
    </div>
  );
}

const NOTICE_STYLES: Record<
  NoticeTone,
  { box: string; icon: string; Icon: typeof Info }
> = {
  success: {
    box: "border-emerald-500/25 bg-emerald-500/8 text-emerald-200",
    icon: "text-emerald-400",
    Icon: CheckCircle2,
  },
  info: {
    box: "border-sky-500/25 bg-sky-500/8 text-sky-200",
    icon: "text-sky-400",
    Icon: Info,
  },
  warning: {
    box: "border-amber-500/25 bg-amber-500/8 text-amber-200",
    icon: "text-amber-400",
    Icon: AlertTriangle,
  },
  error: {
    box: "border-red-500/25 bg-red-500/8 text-red-200",
    icon: "text-red-400",
    Icon: AlertTriangle,
  },
};

function NoticeBanner({
  notice,
  onDismiss,
}: {
  notice: HomeNotice;
  onDismiss: () => void;
}) {
  const { box, icon, Icon } = NOTICE_STYLES[notice.tone];
  return (
    <div
      role={notice.tone === "error" ? "alert" : "status"}
      className={`animate-rise-in flex items-start gap-2.5 rounded-xl border px-4 py-3 text-xs leading-6 ${box}`}
    >
      <Icon className={`mt-0.5 size-4 shrink-0 ${icon}`} />
      <div className="min-w-0 flex-1">
        <div>{notice.text}</div>
        {notice.details && notice.details.length > 0 && (
          <ul className="mt-1 space-y-0.5 text-[11px] opacity-80">
            {notice.details.slice(0, 4).map((detail, index) => (
              <li key={index} className="truncate" title={detail}>
                {detail}
              </li>
            ))}
          </ul>
        )}
      </div>
      <button
        type="button"
        onClick={onDismiss}
        aria-label="بستن پیام"
        title="بستن پیام"
        className="shrink-0 rounded-md p-1 text-current/70 transition-colors hover:bg-white/5 hover:text-current"
      >
        <X className="size-3.5" />
      </button>
    </div>
  );
}

function errorText(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return String(error);
}
