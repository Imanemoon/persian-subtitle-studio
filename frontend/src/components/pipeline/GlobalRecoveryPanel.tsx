import { useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  AlertTriangle,
  Captions,
  CheckCircle2,
  ChevronDown,
  Loader2,
  Search,
  Settings2,
  X,
} from "lucide-react";
import { Button, Card } from "../ui";
import { api } from "../../lib/api";
import { fileBaseName } from "../../lib/videoFiles";
import { formatNumber } from "../../lib/format";
import type { PipelineItemSnapshot } from "../../types/pipeline";
import type {
  BatchSearchCandidate,
  BatchSearchItemEvent,
  BatchSearchItemResult,
  BatchSearchPlan,
  BatchSearchResult,
} from "../../types/batchSearch";

function errorText(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return String(error ?? "");
}

const ITEM_STATUS_LABEL: Record<BatchSearchItemResult["status"], string> = {
  pending: "در انتظار",
  matched: "نتیجهٔ مطمئن",
  ambiguous: "نیازمند انتخاب",
  needsReview: "نیازمند بررسی",
  noResults: "بدون نتیجه",
  failed: "ناموفق",
  cancelled: "لغو شد",
};

function statusTone(status: BatchSearchItemResult["status"]): string {
  switch (status) {
    case "matched":
      return "border-emerald-500/25 bg-emerald-500/10 text-emerald-300";
    case "ambiguous":
    case "needsReview":
      return "border-amber-500/25 bg-amber-500/10 text-amber-200";
    case "failed":
      return "border-red-500/25 bg-red-500/10 text-red-300";
    case "cancelled":
    case "noResults":
      return "border-line bg-surface-2/60 text-ink-3";
    default:
      return "border-line bg-surface-2/60 text-ink-3";
  }
}

function providerLabel(provider: string): string {
  switch (provider) {
    case "opensubtitles":
      return "OpenSubtitles";
    case "subdl":
      return "SubDL";
    case "podnapisi":
      return "Podnapisi";
    case "subsource":
      return "SubSource";
    default:
      return provider;
  }
}

function episodeBadge(item: {
  season?: number | null;
  episode?: number | null;
}): string | null {
  if (item.episode == null) return null;
  const season =
    item.season != null ? `S${String(item.season).padStart(2, "0")}` : "S?";
  return `${season}E${String(item.episode).padStart(2, "0")}`;
}

function candidateSummary(candidate: BatchSearchCandidate): string {
  const release = candidate.release?.trim();
  if (release) return release;
  if (candidate.title?.trim()) return candidate.title.trim();
  return `${candidate.provider}:${candidate.resultId}`;
}

function newSearchId(): string {
  const random =
    typeof crypto !== "undefined" && typeof crypto.randomUUID === "function"
      ? crypto.randomUUID()
      : Math.random().toString(36).slice(2, 10);
  return `search-${Date.now()}-${random}`;
}

type ApplyMessage = { tone: "success" | "warning" | "danger"; text: string };

export function GlobalRecoveryPanel({
  items,
  onOpenBatchImport,
  onOpenSingleImport,
  onSubtitleImported,
  onOpenSettings,
  onSearchSessionChange,
}: {
  items: PipelineItemSnapshot[];
  onOpenBatchImport: () => void;
  onOpenSingleImport: (item: PipelineItemSnapshot) => void;
  onSubtitleImported?: (
    videoPath: string,
    placement: { outputPath: string; sourceLabel?: string },
  ) => void;
  onOpenSettings?: () => void;
  onSearchSessionChange?: (active: boolean) => void;
}) {
  const searchable = useMemo(
    () => items.filter((item) => item.recovery?.internetSearch),
    [items],
  );
  const importable = useMemo(
    () => items.filter((item) => item.recovery?.importSubtitle),
    [items],
  );
  const allMissing = useMemo(
    () =>
      items.length > 0 &&
      items.every((item) => {
        const kind = item.outcome?.kind;
        const usable =
          kind === "alreadySynced" ||
          kind === "synced" ||
          kind === "softSubbed" ||
          kind === "subtitleImported";
        return !usable;
      }),
    [items],
  );
  const itemPaths = useMemo(() => items.map((item) => item.videoPath), [items]);
  const pathsKey = useMemo(() => itemPaths.join("\n"), [itemPaths]);

  const [plan, setPlan] = useState<BatchSearchPlan | null>(null);
  const [planLoading, setPlanLoading] = useState(true);
  const [planError, setPlanError] = useState<string | null>(null);
  const [selectedPath, setSelectedPath] = useState("");
  const [searchBusy, setSearchBusy] = useState(false);
  const [message, setMessage] = useState<{
    tone: "success" | "danger";
    text: string;
  } | null>(null);

  // ---- جست‌وجوی گروهی Provider (سریال/مجموعهٔ فیلم) ----
  const [searchResult, setSearchResult] = useState<BatchSearchResult | null>(
    null,
  );
  const [searchError, setSearchError] = useState<string | null>(null);
  const [searchRunning, setSearchRunning] = useState(false);
  const [activeSearchId, setActiveSearchId] = useState<string | null>(null);
  const [cancelBusy, setCancelBusy] = useState(false);
  const [selectedCandidates, setSelectedCandidates] = useState<
    Record<string, number>
  >({});
  const [applyingPath, setApplyingPath] = useState<string | null>(null);
  const [appliedByPath, setAppliedByPath] = useState<
    Record<string, { outputPath: string; sourceLabel?: string }>
  >({});
  const [applyMessages, setApplyMessages] = useState<
    Record<string, ApplyMessage | undefined>
  >({});
  const unlistenersRef = useRef<Array<() => void>>([]);
  const activeSearchIdRef = useRef<string | null>(null);

  const cleanupListeners = () => {
    unlistenersRef.current.forEach((unlisten) => {
      try {
        unlisten();
      } catch {
        // listener ممکن است قبلاً آزاد شده باشد
      }
    });
    unlistenersRef.current = [];
  };

  // تشخیص نوع دسته (سریال/فیلم/نامرتبط) از بک‌اند — سریع و محلی.
  useEffect(() => {
    let disposed = false;
    setPlanLoading(true);
    setPlanError(null);
    if (typeof api.classifySubtitleSearch !== "function" || !pathsKey) {
      setPlan(null);
      setPlanLoading(false);
      return;
    }
    api
      .classifySubtitleSearch(itemPaths)
      .then((value) => {
        if (disposed) return;
        setPlan(value);
        setPlanLoading(false);
      })
      .catch((error) => {
        if (disposed) return;
        setPlan(null);
        setPlanError(errorText(error));
        setPlanLoading(false);
      });
    return () => {
      disposed = true;
    };
  }, [pathsKey, itemPaths]);

  useEffect(() => {
    onSearchSessionChange?.(searchRunning || searchResult !== null);
  }, [searchRunning, searchResult, onSearchSessionChange]);

  useEffect(
    () => () => {
      cleanupListeners();
      const id = activeSearchIdRef.current;
      if (id) {
        void api.cancelBatchSubtitleSearch?.(id).catch(() => {});
        activeSearchIdRef.current = null;
      }
    },
    [],
  );

  const searchablePaths = useMemo(() => {
    const paths = new Set(searchable.map((item) => item.videoPath));
    if (plan?.canBatchSearch) {
      return plan.targets
        .map((target) => target.videoPath)
        .filter((path) => paths.has(path));
    }
    return searchable.map((item) => item.videoPath);
  }, [plan, searchable]);

  const activePath = searchable.some((item) => item.videoPath === selectedPath)
    ? selectedPath
    : (searchable[0]?.videoPath ?? "");
  const activeItem =
    searchable.find((item) => item.videoPath === activePath) ?? null;

  const runInternetSearch = async (videoPath = activePath) => {
    if (!videoPath || searchBusy) return;
    setSearchBusy(true);
    setMessage(null);
    try {
      const outcome = await api.openInternetSearch(videoPath);
      setMessage({
        tone: "success",
        text: `${outcome.message} — «${outcome.query}»`,
      });
    } catch (error) {
      setMessage({
        tone: "danger",
        text: `آماده‌سازی جست‌وجو ناموفق بود: ${errorText(error)}`,
      });
    } finally {
      setSearchBusy(false);
    }
  };

  const startBatchSearch = async () => {
    if (searchRunning || searchablePaths.length === 0) return;
    cleanupListeners();
    const id = newSearchId();
    let finalized = false;
    setSearchResult(null);
    setSearchError(null);
    setAppliedByPath({});
    setApplyMessages({});
    setSelectedCandidates({});
    setApplyingPath(null);
    setCancelBusy(false);
    setSearchRunning(true);
    setActiveSearchId(id);
    activeSearchIdRef.current = id;
    try {
      const unItem = await listen<BatchSearchItemEvent>(
        "batch-search:item",
        (event) => {
          if (event.payload.searchId !== id) return;
          const update = event.payload;
          setSearchResult((previous) => {
            if (!previous || previous.searchId !== id) return previous;
            return {
              ...previous,
              completed: update.completed,
              items: previous.items.map((item) =>
                item.videoPath === update.item.videoPath ? update.item : item,
              ),
            };
          });
        },
      );
      const unDone = await listen<BatchSearchResult>(
        "batch-search:done",
        (event) => {
          if (event.payload.searchId !== id) return;
          finalized = true;
          setSearchResult({ ...event.payload, running: false });
          setSearchRunning(false);
          setActiveSearchId(null);
          activeSearchIdRef.current = null;
          cleanupListeners();
        },
      );
      unlistenersRef.current = [unItem, unDone];
      const initial = await api.startBatchSubtitleSearch(
        id,
        searchablePaths,
      );
      if (!finalized) {
        setSearchResult(initial);
      }
    } catch (error) {
      cleanupListeners();
      activeSearchIdRef.current = null;
      setActiveSearchId(null);
      setSearchRunning(false);
      setSearchError(errorText(error));
    }
  };

  const cancelBatchSearch = async () => {
    const id = activeSearchIdRef.current ?? activeSearchId;
    if (!id || cancelBusy) return;
    setCancelBusy(true);
    try {
      await api.cancelBatchSubtitleSearch(id);
    } catch (error) {
      setSearchError(errorText(error));
    } finally {
      setCancelBusy(false);
    }
  };

  const clearSearchResults = () => {
    const id = searchResult?.searchId ?? activeSearchIdRef.current;
    if (searchRunning && activeSearchIdRef.current) {
      void api.cancelBatchSubtitleSearch?.(activeSearchIdRef.current).catch(
        () => {},
      );
    }
    cleanupListeners();
    activeSearchIdRef.current = null;
    setActiveSearchId(null);
    setSearchRunning(false);
    if (id) {
      void api.clearBatchSubtitleSearch?.(id).catch(() => {});
    }
    setSearchResult(null);
    setSearchError(null);
    setAppliedByPath({});
    setApplyMessages({});
    setSelectedCandidates({});
  };

  const applyCandidate = async (
    item: BatchSearchItemResult,
    candidate: BatchSearchCandidate,
  ) => {
    if (applyingPath || appliedByPath[item.videoPath]) return;
    setApplyingPath(item.videoPath);
    setApplyMessages((previous) => ({
      ...previous,
      [item.videoPath]: undefined,
    }));
    try {
      const result = await api.applyBatchSearchCandidate(
        item.videoPath,
        candidate,
      );
      if (result.status === "attached" && result.outputPath) {
        const placement = {
          outputPath: result.outputPath,
          sourceLabel: result.sourceLabel ?? undefined,
        };
        setAppliedByPath((previous) => ({
          ...previous,
          [item.videoPath]: placement,
        }));
        onSubtitleImported?.(item.videoPath, placement);
        setApplyMessages((previous) => ({
          ...previous,
          [item.videoPath]: {
            tone: "success",
            text: `زیرنویس فارسی اعمال شد: ${fileBaseName(result.outputPath ?? "")}`,
          },
        }));
      } else if (result.status === "conflict") {
        setApplyMessages((previous) => ({
          ...previous,
          [item.videoPath]: {
            tone: "warning",
            text:
              result.reason ??
              "فایل زیرنویس موجود حفظ شد؛ بازنویسی انجام نشد.",
          },
        }));
      } else {
        setApplyMessages((previous) => ({
          ...previous,
          [item.videoPath]: {
            tone: "danger",
            text: result.reason ?? "اعمال زیرنویس روی این قسمت ناموفق بود.",
          },
        }));
      }
    } catch (error) {
      setApplyMessages((previous) => ({
        ...previous,
        [item.videoPath]: {
          tone: "danger",
          text: `اعمال زیرنویس ناموفق بود: ${errorText(error)}`,
        },
      }));
    } finally {
      setApplyingPath(null);
    }
  };

  const batchSearchable =
    plan?.canBatchSearch === true && searchablePaths.length > 0;
  const noProviders =
    batchSearchable && (plan?.availableProviders.length ?? 0) === 0;
  const showGlobalActions = allMissing;
  const resultTitle = searchResult?.title || plan?.title || "دستهٔ ویدیوها";

  return (
    <div data-testid="global-recovery-panel">
      <Card className="border-amber-500/30 bg-amber-500/[0.03] p-4 sm:p-5">
        <div className="flex flex-wrap items-start gap-3">
          <span className="mt-0.5 flex size-9 shrink-0 items-center justify-center rounded-lg bg-amber-500/10 text-amber-300">
            <AlertTriangle className="size-4.5" aria-hidden />
          </span>
          <div className="min-w-0 flex-1">
            {searchResult ? (
              <>
                <h3 className="text-sm font-semibold text-ink-1">
                  جست‌وجوی گروهی زیرنویس — «{resultTitle}»
                </h3>
                <p className="mt-1 text-xs leading-6 text-ink-2">
                  {searchResult.running
                    ? `در حال جست‌وجو برای ${formatNumber(
                        searchResult.total,
                      )} ویدیو با هویت مستقل هر قسمت…`
                    : allMissing
                      ? `نتیجهٔ جست‌وجو برای ${formatNumber(
                          searchResult.total,
                        )} ویدیو آماده است؛ نتیجهٔ درست را برای همان قسمت اعمال کنید.`
                      : "نتیجهٔ جست‌وجو همچنان باز است؛ می‌توانید زیرنویس قسمت‌های دیگر را هم اعمال کنید."}
                </p>
              </>
            ) : (
              <>
                <h3 className="text-sm font-semibold text-ink-1">
                  زیرنویس فارسی قابل‌استفاده‌ای پیدا نشد
                </h3>
                <p className="mt-1 text-xs leading-6 text-ink-2">
                  {allMissing
                    ? `هر ${formatNumber(
                        items.length,
                      )} ویدیوی این دسته بدون زیرنویس فارسی قابل‌استفاده ماندند. لازم نیست هر قسمت را جداگانه باز کنید — از همین‌جا برای همهٔ قسمت‌ها زیرنویس اضافه کنید یا جست‌وجوی اینترنتی را اجرا کنید.`
                    : "برای باقی قسمت‌ها از اقدام‌های کنار هر ردیف استفاده کنید یا زیرنویس فایل/ZIP اضافه کنید."}
                </p>
              </>
            )}

            {showGlobalActions && plan && (
              <div className="mt-2 space-y-1 text-[11px] leading-5 text-ink-2">
                {plan.kind === "series" && (
                  <p data-testid="global-recovery-series-summary">
                    سریال شناسایی شد:{" "}
                    <span className="font-semibold text-ink-1">
                      «{plan.title}»
                    </span>{" "}
                    — {formatNumber(plan.total)} قسمت
                    {plan.seasons.length > 1
                      ? ` · فصل‌های ${plan.seasons
                          .map((season) => formatNumber(season))
                          .join("، ")}`
                      : ""}
                  </p>
                )}
                {plan.kind === "movieCollection" && (
                  <p data-testid="global-recovery-series-summary">
                    مجموعهٔ فیلم شناسایی شد:{" "}
                    <span className="font-semibold text-ink-1">
                      «{plan.title}»
                    </span>{" "}
                    — {formatNumber(plan.total)} فیلم
                  </p>
                )}
                {plan.kind === "unrelated" && items.length > 1 && (
                  <p data-testid="global-recovery-series-summary">
                    این ویدیوها یک سریال/مجموعهٔ واحد نیستند؛ هر ویدیو را جداگانه
                    جست‌وجو کنید.
                  </p>
                )}
                {planLoading && (
                  <p className="text-ink-3">در حال تشخیص سریال یا دستهٔ ویدیوها…</p>
                )}
                {planError && (
                  <p className="text-amber-300/90">
                    تشخیص خودکار دسته ممکن نشد؛ جست‌وجوی تک‌ویدیویی در دسترس است ({planError}).
                  </p>
                )}
              </div>
            )}
          </div>
        </div>

        {searchResult && (
          <div className="mt-3 flex flex-wrap items-center gap-2 border-t border-line/60 pt-3 text-[11px]">
            <span data-testid="batch-search-progress" className="text-ink-2">
              {formatNumber(searchResult.completed)} از{" "}
              {formatNumber(searchResult.total)} قسمت
            </span>
            {searchResult.running && (
              <span className="inline-flex items-center gap-1 text-accent-strong">
                <Loader2 className="size-3 animate-spin" aria-hidden />
                در حال جست‌وجو…
              </span>
            )}
            {searchResult.running && (
              <Button
                type="button"
                className="h-7 px-2.5 text-[11px]"
                loading={cancelBusy}
                disabled={cancelBusy}
                onClick={() => void cancelBatchSearch()}
                data-testid="global-recovery-cancel"
              >
                لغو جست‌وجو
              </Button>
            )}
            <Button
              type="button"
              className="ms-auto h-7 px-2.5 text-[11px]"
              onClick={clearSearchResults}
              data-testid="global-recovery-clear-results"
            >
              <X className="size-3.5" aria-hidden />
              بستن نتایج
            </Button>
          </div>
        )}

        {showGlobalActions && (
          <div className="mt-3 flex flex-wrap items-end gap-3 border-t border-line/60 pt-3">
            {batchSearchable ? (
              <>
                <div className="flex min-w-0 flex-1 basis-60 flex-col gap-1.5">
                  <Button
                    type="button"
                    variant="primary"
                    className="h-9 w-fit px-3.5 text-xs"
                    disabled={searchRunning}
                    loading={searchRunning}
                    onClick={() => void startBatchSearch()}
                    title={
                      noProviders
                        ? "پس از ذخیرهٔ کلید API OpenSubtitles یا SubDL در تنظیمات، همین دکمه جست‌وجوی همهٔ قسمت‌ها را اجرا می‌کند"
                        : "هر قسمت با فصل/قسمت خودش در منابع فعال جست‌وجو می‌شود"
                    }
                    data-testid="global-recovery-search-all"
                  >
                    <Search className="size-3.5" aria-hidden />
                    {plan?.kind === "series"
                      ? "جست‌وجوی زیرنویس برای همه قسمت‌ها"
                      : "جست‌وجوی زیرنویس برای همه فیلم‌ها"}
                  </Button>
                  {noProviders && (
                    <p
                      data-testid="global-recovery-no-providers"
                      className="text-[11px] leading-5 text-amber-300/90"
                    >
                      برای جست‌وجوی خودکار همهٔ قسمت‌ها، کلید API OpenSubtitles یا
                      SubDL را در تنظیمات ذخیره کنید. تا آن زمان می‌توانید زیرنویس
                      فایل/ZIP اضافه کنید یا از جست‌وجوی مرورگری یک قسمت استفاده
                      کنید.
                      {onOpenSettings && (
                        <button
                          type="button"
                          onClick={onOpenSettings}
                          className="ms-1 inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-accent-strong underline-offset-2 hover:underline"
                          data-testid="global-recovery-open-settings"
                        >
                          <Settings2 className="size-3" aria-hidden />
                          رفتن به تنظیمات
                        </button>
                      )}
                    </p>
                  )}
                </div>

                {searchable.length > 0 && (
                  <details
                    className="w-full rounded-lg border border-line/70 bg-surface-2/30 px-3 py-2 text-[11px] text-ink-2"
                    data-testid="global-recovery-advanced-single"
                  >
                    <summary className="flex cursor-pointer list-none items-center gap-1.5 text-ink-2 hover:text-ink-1">
                      <ChevronDown className="size-3.5" aria-hidden />
                      جست‌وجوی پیشرفته برای یک قسمت (بازکردن فرم در مرورگر)
                    </summary>
                    <div className="mt-2 flex flex-wrap items-end gap-2">
                      <div className="min-w-0 flex-1 basis-56 space-y-1">
                        <label
                          htmlFor="global-recovery-search-target"
                          className="block text-[10px] text-ink-3"
                        >
                          قسمت برای جست‌وجوی اینترنتی
                        </label>
                        <select
                          id="global-recovery-search-target"
                          data-testid="global-recovery-search-target"
                          value={activePath}
                          disabled={searchRunning || searchBusy}
                          onChange={(event) => {
                            setSelectedPath(event.target.value);
                            setMessage(null);
                          }}
                          className="h-8 w-full rounded-lg border border-line bg-surface-2 px-2 text-[11px] text-ink-1 outline-none focus:border-accent disabled:opacity-50"
                          title={activePath}
                        >
                          {searchable.map((item) => (
                            <option key={item.videoPath} value={item.videoPath}>
                              {item.videoFileName}
                            </option>
                          ))}
                        </select>
                      </div>
                      <Button
                        type="button"
                        className="h-8 px-3 text-[11px]"
                        disabled={!activePath || searchBusy}
                        loading={searchBusy}
                        onClick={() => void runInternetSearch(activePath)}
                        title="بازکردن فرم محلی قابل‌ویرایش جست‌وجو در Chrome برای همین قسمت — بدون ارسال خودکار"
                        data-testid="global-recovery-search"
                      >
                        <Search className="size-3.5" aria-hidden />
                        جست‌وجوی همین قسمت در مرورگر
                      </Button>
                    </div>
                  </details>
                )}
              </>
            ) : (
              <>
                {searchable.length > 0 && (
                  <div className="min-w-0 flex-1 basis-60 space-y-1">
                    <label
                      htmlFor="global-recovery-search-target"
                      className="block text-[11px] text-ink-3"
                    >
                      قسمت برای جست‌وجوی اینترنتی
                    </label>
                    {searchable.length > 1 ? (
                      <select
                        id="global-recovery-search-target"
                        data-testid="global-recovery-search-target"
                        value={activePath}
                        disabled={searchBusy}
                        onChange={(event) => {
                          setSelectedPath(event.target.value);
                          setMessage(null);
                        }}
                        className="h-9 w-full rounded-lg border border-line bg-surface-2 px-3 text-xs text-ink-1 outline-none focus:border-accent disabled:opacity-50"
                        title={activePath}
                      >
                        {searchable.map((item) => (
                          <option key={item.videoPath} value={item.videoPath}>
                            {item.videoFileName}
                          </option>
                        ))}
                      </select>
                    ) : (
                      <div
                        data-testid="global-recovery-search-target"
                        dir="ltr"
                        title={activePath}
                        className="flex h-9 items-center truncate rounded-lg border border-line bg-surface-2/60 px-3 text-start font-mono text-[11px] text-ink-2"
                      >
                        {activeItem?.videoFileName ?? activePath}
                      </div>
                    )}
                  </div>
                )}
                <div className="flex flex-wrap items-center gap-2">
                  {searchable.length > 0 && (
                    <Button
                      type="button"
                      variant="primary"
                      className="h-9 px-3.5 text-xs"
                      disabled={!activePath || searchBusy}
                      loading={searchBusy}
                      onClick={() => void runInternetSearch(activePath)}
                      title="بازکردن فرم محلی قابل‌ویرایش جست‌وجو در Chrome برای همین قسمت — بدون ارسال خودکار"
                      data-testid="global-recovery-search"
                    >
                      <Search className="size-3.5" aria-hidden />
                      جست‌وجوی زیرنویس در اینترنت
                    </Button>
                  )}
                </div>
              </>
            )}

            {importable.length > 0 && (
              <Button
                type="button"
                className="h-9 px-3.5 text-xs"
                onClick={() => {
                  if (items.length === 1) {
                    onOpenSingleImport(importable[0]);
                  } else {
                    onOpenBatchImport();
                  }
                }}
                title="افزودن فایل، پوشه یا ZIP زیرنویس برای همهٔ قسمت‌های این دسته، بدون اجرای دوبارهٔ تحلیل، تشخیص هاردساب یا سینک"
                data-testid="global-recovery-import"
              >
                <Captions className="size-3.5" aria-hidden />
                افزودن زیرنویس از فایل یا ZIP
              </Button>
            )}
          </div>
        )}

        {message && (
          <p
            data-testid="global-recovery-message"
            role={message.tone === "danger" ? "alert" : "status"}
            className={`mt-3 flex items-start gap-1.5 rounded-lg border px-3 py-2 text-[11px] leading-5 ${
              message.tone === "success"
                ? "border-emerald-500/25 bg-emerald-500/8 text-emerald-200"
                : "border-red-500/25 bg-red-500/8 text-red-200"
            }`}
          >
            {message.tone === "success" ? (
              <CheckCircle2 className="mt-0.5 size-3.5 shrink-0" aria-hidden />
            ) : (
              <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
            )}
            <span>{message.text}</span>
          </p>
        )}

        {searchError && (
          <p
            data-testid="batch-search-error"
            role="alert"
            className="mt-3 flex items-start gap-1.5 rounded-lg border border-red-500/25 bg-red-500/8 px-3 py-2 text-[11px] leading-5 text-red-200"
          >
            <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
            <span>
              جست‌وجوی گروهی ناموفق بود: {searchError}
              {onOpenSettings && (
                <button
                  type="button"
                  onClick={onOpenSettings}
                  className="ms-2 inline-flex items-center gap-1 text-accent-strong underline-offset-2 hover:underline"
                >
                  <Settings2 className="size-3" aria-hidden />
                  تنظیمات کلید API
                </button>
              )}
            </span>
          </p>
        )}

        {searchResult && (
          <div
            data-testid="batch-search-results"
            className="mt-3 space-y-2 border-t border-line/60 pt-3"
          >
            {searchResult.cancelled && (
              <p
                data-testid="batch-search-cancelled"
                className="rounded-lg border border-amber-500/25 bg-amber-500/10 px-3 py-2 text-[11px] text-amber-200"
              >
                جست‌وجو لغو شد؛ نتایج قسمت‌های انجام‌شده و نتیجه‌های یافته‌شده حفظ
                شدند.
              </p>
            )}
            <div className="space-y-2" data-testid="batch-search-items">
              {searchResult.items.map((item) => {
                const badge = episodeBadge(item);
                const applied = appliedByPath[item.videoPath];
                const applyMessage = applyMessages[item.videoPath];
                const selectedIndex =
                  selectedCandidates[item.videoPath] ??
                  (item.candidates.length === 1 ? 0 : undefined);
                const selectedCandidate =
                  selectedIndex !== undefined
                    ? item.candidates[selectedIndex]
                    : undefined;
                const applying = applyingPath === item.videoPath;
                const canApply =
                  item.candidates.length > 0 &&
                  selectedCandidate !== undefined &&
                  !applied &&
                  applyingPath === null &&
                  item.status !== "pending" &&
                  item.status !== "cancelled";
                return (
                  <div
                    key={item.videoPath}
                    data-testid="batch-search-item"
                    data-status={item.status}
                    data-video-path={item.videoPath}
                    className="rounded-xl border border-line/70 bg-surface-2/30 p-3"
                  >
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <div className="flex min-w-0 flex-wrap items-center gap-2">
                        {badge && (
                          <span className="rounded-md bg-surface-2 px-2 py-0.5 font-mono text-[10px] text-accent-strong">
                            {badge}
                          </span>
                        )}
                        <span
                          dir="ltr"
                          className="min-w-0 truncate font-mono text-[11px] text-ink-1"
                          title={item.videoPath}
                        >
                          {item.videoFileName}
                        </span>
                      </div>
                      <span
                        className={`shrink-0 rounded-md border px-2 py-0.5 text-[10px] ${statusTone(
                          item.status,
                        )}`}
                      >
                        {item.status === "pending" && (
                          <Loader2
                            className="me-1 inline size-3 animate-spin"
                            aria-hidden
                          />
                        )}
                        {ITEM_STATUS_LABEL[item.status]}
                      </span>
                    </div>

                    {item.status === "pending" ? (
                      <p className="mt-1.5 text-[10px] text-ink-3">
                        در صف جست‌وجو با هویت {badge ?? item.title}…
                      </p>
                    ) : (
                      <>
                        {item.message && (
                          <p className="mt-1.5 text-[11px] leading-5 text-ink-2">
                            {item.message}
                          </p>
                        )}
                        {item.providerReports.length > 0 && (
                          <div className="mt-1 flex flex-wrap gap-x-3 gap-y-1 text-[10px] text-ink-3">
                            {item.providerReports.map((report) => (
                              <span key={report.provider}>
                                {providerLabel(report.provider)}:{" "}
                                {report.error
                                  ? `خطا — ${report.error}`
                                  : `${formatNumber(report.resultsCount)} نتیجه`}
                              </span>
                            ))}
                          </div>
                        )}

                        {item.candidates.length > 0 && (
                          <div className="mt-2 space-y-1.5">
                            {item.candidates.length > 1 && (
                              <p className="text-[10px] leading-5 text-amber-200/90">
                                چند نتیجهٔ هم‌قسمت پیدا شد؛ یکی از گزینه‌ها را
                                انتخاب و سپس اعمال را تأیید کنید.
                              </p>
                            )}
                            {item.candidates.map((candidate, index) => {
                              const selected = selectedIndex === index;
                              const radioName = `batch-candidate-${item.videoPath}`;
                              return (
                                <label
                                  key={`${candidate.provider}-${candidate.resultId}-${index}`}
                                  data-testid="batch-search-candidate"
                                  className={`flex cursor-pointer items-start gap-2 rounded-lg border px-2.5 py-2 text-[11px] leading-5 transition-colors ${
                                    selected
                                      ? "border-accent/60 bg-accent/10"
                                      : "border-line/70 bg-surface-2/35 hover:border-line"
                                  } ${
                                    applied ? "cursor-default opacity-70" : ""
                                  }`}
                                >
                                  <input
                                    type="radio"
                                    name={radioName}
                                    value={index}
                                    checked={selected}
                                    disabled={Boolean(applied) || applyingPath !== null}
                                    onChange={() =>
                                      setSelectedCandidates((previous) => ({
                                        ...previous,
                                        [item.videoPath]: index,
                                      }))
                                    }
                                    className="mt-0.5 accent-emerald-500"
                                  />
                                  <span className="min-w-0 flex-1">
                                    <span className="flex flex-wrap items-center gap-1.5">
                                      <span className="font-medium text-ink-1">
                                        {providerLabel(candidate.provider)}
                                      </span>
                                      {candidate.confident ? (
                                        <span className="rounded bg-emerald-500/10 px-1.5 py-0.5 text-[9px] text-emerald-300">
                                          مطمئن
                                        </span>
                                      ) : (
                                        <span className="rounded bg-amber-500/10 px-1.5 py-0.5 text-[9px] text-amber-300">
                                          نیازمند بررسی
                                        </span>
                                      )}
                                      {episodeBadge(candidate) && (
                                        <span className="font-mono text-[10px] text-ink-3">
                                          {episodeBadge(candidate)}
                                        </span>
                                      )}
                                      <span className="text-[10px] text-ink-3">
                                        امتیاز {formatNumber(Math.round(candidate.score * 100))}٪
                                      </span>
                                    </span>
                                    <span
                                      dir="ltr"
                                      className="mt-0.5 block break-words font-mono text-[10px] text-ink-2"
                                    >
                                      {candidateSummary(candidate)}
                                    </span>
                                    {(candidate.format || candidate.notes) && (
                                      <span className="mt-0.5 block text-[10px] text-ink-3">
                                        {[
                                          candidate.format
                                            ? candidate.format.toUpperCase()
                                            : null,
                                          candidate.notes,
                                        ]
                                          .filter(Boolean)
                                          .join(" · ")}
                                      </span>
                                    )}
                                  </span>
                                </label>
                              );
                            })}
                            <div className="flex flex-wrap items-center gap-2 pt-0.5">
                              <Button
                                type="button"
                                variant="primary"
                                className="h-8 px-3 text-[11px]"
                                disabled={!canApply}
                                loading={applying}
                                onClick={() => {
                                  if (selectedCandidate) {
                                    void applyCandidate(item, selectedCandidate);
                                  }
                                }}
                                data-testid="batch-search-apply"
                              >
                                {applied
                                  ? "اعمال شد"
                                  : item.candidates.length > 1
                                    ? "تأیید و اعمال روی این قسمت"
                                    : "اعمال روی این قسمت"}
                              </Button>
                              {applied && (
                                <span
                                  dir="ltr"
                                  className="min-w-0 truncate font-mono text-[10px] text-emerald-300/80"
                                  title={applied.outputPath}
                                >
                                  {fileBaseName(applied.outputPath)}
                                </span>
                              )}
                            </div>
                          </div>
                        )}

                        {applyMessage && (
                          <p
                            role={
                              applyMessage.tone === "success"
                                ? "status"
                                : "alert"
                            }
                            className={`mt-2 rounded-lg border px-2.5 py-2 text-[10px] leading-5 ${
                              applyMessage.tone === "success"
                                ? "border-emerald-500/25 bg-emerald-500/10 text-emerald-200"
                                : applyMessage.tone === "warning"
                                  ? "border-amber-500/25 bg-amber-500/10 text-amber-200"
                                  : "border-red-500/25 bg-red-500/10 text-red-200"
                            }`}
                          >
                            {applyMessage.text}
                          </p>
                        )}
                      </>
                    )}
                  </div>
                );
              })}
            </div>
          </div>
        )}
      </Card>
    </div>
  );
}
