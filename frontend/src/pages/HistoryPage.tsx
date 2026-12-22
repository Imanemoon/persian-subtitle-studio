import { useEffect, useMemo, useState } from "react";
import {
  AlertTriangle,
  ChevronDown,
  History as HistoryIcon,
  Loader2,
  RotateCcw,
  Search,
} from "lucide-react";
import { api } from "../lib/api";
import { Badge, Button, EmptyState } from "../components/ui";
import { usePipeline } from "../hooks/usePipeline";
import { useTaskFocus } from "../hooks/useTaskFocus";
import { formatNumber, formatDuration, formatTimestamp } from "../lib/format";
import { PIPELINE_STAGE_LABELS } from "../lib/pipeline";
import {
  HISTORY_STATUS_LABELS,
  type HistoryEntry,
  type HistoryStatus,
} from "../types/history";
import type { PipelineStage } from "../types/pipeline";
import type { PageId } from "../types";

/** tone رنگ badge هر وضعیت — هم‌سو با زبان صادقانهٔ وضعیت‌ها */
const STATUS_TONES: Record<HistoryStatus, "success" | "warn" | "danger" | "info" | "neutral"> = {
  success: "success",
  needsReview: "warn",
  failed: "danger",
  conflict: "warn",
  unchanged: "neutral",
  cancelled: "info",
  skipped: "neutral",
};

/**
 * تاریخچهٔ پردازش — رکوردهای ماندگار همهٔ اجراهای تمام‌شده.
 * بک‌اند مالک ثبت/اعتبارسنجی/تلاش دوباره است؛ فرانت فقط فیلتر/نمایش می‌کند.
 * تلاش دوباره فقط برای «ناموفق»‌هاست و از همان pipeline موجود اجرا می‌شود.
 */
export function HistoryPage({ onNavigate }: { onNavigate: (page: PageId) => void }) {
  const [entries, setEntries] = useState<HistoryEntry[]>([]);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [statusFilter, setStatusFilter] = useState<HistoryStatus | "all">("all");
  const [search, setSearch] = useState("");
  const [expandedId, setExpandedId] = useState<string | null>(null);
  const [retryError, setRetryError] = useState<string | null>(null);
  const [retryingId, setRetryingId] = useState<string | null>(null);
  const { retryPipeline, busy } = usePipeline();
  const { setFocus } = useTaskFocus();

  useEffect(() => {
    let disposed = false;
    (async () => {
      try {
        const list = await api.getHistory();
        if (!disposed) setEntries(list);
      } catch (e) {
        if (!disposed) setLoadError(String(e));
      } finally {
        if (!disposed) setLoading(false);
      }
    })();
    return () => {
      disposed = true;
    };
  }, []);

  const statusCounts = useMemo(() => {
    const counts = new Map<HistoryStatus, number>();
    for (const entry of entries) {
      counts.set(entry.status, (counts.get(entry.status) ?? 0) + 1);
    }
    return counts;
  }, [entries]);

  const filtered = useMemo(() => {
    const needle = search.trim().toLowerCase();
    return entries.filter((entry) => {
      if (statusFilter !== "all" && entry.status !== statusFilter) return false;
      if (needle === "") return true;
      return (
        entry.videoFileName.toLowerCase().includes(needle) ||
        entry.videoPath.toLowerCase().includes(needle)
      );
    });
  }, [entries, statusFilter, search]);

  const startRetry = async (entry: HistoryEntry) => {
    setRetryError(null);
    setRetryingId(entry.id);
    try {
      // اول اعتبارسنجی نمایشی — پیام دقیق «چه باید اصلاح شود»
      const validation = await api.validateHistoryRetry(entry.id);
      if (!validation.ok) {
        setRetryError(validation.error ?? "تلاش دوباره مجاز نیست.");
        return;
      }
      const started = await retryPipeline(entry.id);
      if (started) {
        // دید زندهٔ اجرا — همان پنل pipeline خانه
        setFocus("pipeline");
        onNavigate("home");
      } else {
        setRetryError("شروع تلاش دوباره ناموفق بود — پیام خطا در جعبهٔ تسک‌ها/صفحهٔ اصلی.");
      }
    } catch (e) {
      setRetryError(String(e));
    } finally {
      setRetryingId(null);
    }
  };

  if (loading) {
    return (
      <div className="flex h-full items-center justify-center gap-2 text-sm text-ink-3">
        <Loader2 className="size-4 animate-spin" />
        بارگذاری تاریخچه…
      </div>
    );
  }

  return (
    <div className="mx-auto max-w-5xl px-6 py-8">
      <div className="mb-4 flex items-center justify-between gap-3">
        <div className="flex items-center gap-2">
          <HistoryIcon className="size-5 text-accent" />
          <h1 className="text-lg font-bold text-ink-1">تاریخچهٔ پردازش</h1>
        </div>
        <span className="text-xs text-ink-3">
          {formatNumber(entries.length)} رکورد — ماندگار پس از بستن برنامه
        </span>
      </div>

      {loadError && (
        <div className="mb-4 rounded-lg border border-red-500/30 bg-red-500/10 px-4 py-3 text-sm text-red-300">
          بارگذاری تاریخچه ناموفق بود: {loadError}
        </div>
      )}

      {/* فیلتر وضعیت + جست‌وجو */}
      <div className="mb-4 flex flex-wrap items-center gap-2">
        <button
          onClick={() => setStatusFilter("all")}
          className={`rounded-lg border px-3 py-1.5 text-xs transition-colors ${
            statusFilter === "all"
              ? "border-accent/50 bg-accent/10 text-ink-1"
              : "border-line bg-surface-2 text-ink-2 hover:text-ink-1"
          }`}
        >
          همه ({formatNumber(entries.length)})
        </button>
        {(Object.keys(HISTORY_STATUS_LABELS) as HistoryStatus[])
          .filter((status) => (statusCounts.get(status) ?? 0) > 0)
          .map((status) => (
            <button
              key={status}
              onClick={() => setStatusFilter(status)}
              className={`rounded-lg border px-3 py-1.5 text-xs transition-colors ${
                statusFilter === status
                  ? "border-accent/50 bg-accent/10 text-ink-1"
                  : "border-line bg-surface-2 text-ink-2 hover:text-ink-1"
              }`}
            >
              {HISTORY_STATUS_LABELS[status]} ({formatNumber(statusCounts.get(status) ?? 0)})
            </button>
          ))}
        <div className="relative ms-auto">
          <Search className="pointer-events-none absolute end-2.5 top-1/2 size-3.5 -translate-y-1/2 text-ink-3" />
          <input
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder="جست‌وجوی نام فایل…"
            className="h-9 w-56 rounded-lg border border-line bg-surface-2 pe-8 ps-3 text-xs text-ink-1 placeholder:text-ink-3 focus:outline-none focus:ring-1 focus:ring-accent/50"
          />
        </div>
      </div>

      {retryError && (
        <div className="mb-4 flex items-start gap-2 rounded-lg border border-amber-500/30 bg-amber-500/10 px-4 py-3 text-xs leading-6 text-amber-200">
          <AlertTriangle className="mt-0.5 size-3.5 shrink-0" />
          {retryError}
        </div>
      )}

      {filtered.length === 0 ? (
        <EmptyState
          icon={HistoryIcon}
          title={entries.length === 0 ? "تاریخچه خالی است" : "چیزی مطابق فیلتر پیدا نشد"}
          description={
            entries.length === 0
              ? "هر پردازشی که از صفحهٔ خانه شروع کنید پس از پایان این‌جا ثبت می‌شود — موفق، ناموفق یا نیازمند بررسی."
              : "فیلتر وضعیت یا عبارت جست‌وجو را تغییر دهید."
          }
        />
      ) : (
        <div className="space-y-2">
          {filtered.map((entry) => {
            const expanded = expandedId === entry.id;
            const canRetry = entry.status === "failed";
            return (
              <div
                key={entry.id}
                className="rounded-xl border border-line bg-surface-1"
              >
                <button
                  onClick={() => setExpandedId(expanded ? null : entry.id)}
                  className="flex w-full items-center justify-between gap-3 px-4 py-3 text-start"
                >
                  <div className="flex min-w-0 items-center gap-3">
                    <Badge tone={STATUS_TONES[entry.status]}>
                      {HISTORY_STATUS_LABELS[entry.status]}
                    </Badge>
                    <div className="min-w-0">
                      <div dir="ltr" className="truncate text-start font-mono text-xs text-ink-1">
                        {entry.videoFileName}
                      </div>
                      <div className="text-start text-[11px] text-ink-3">
                        {formatTimestamp(entry.completedAtMs)}
                        {entry.retryOf && <> • تلاش دوباره</>}
                      </div>
                    </div>
                  </div>
                  <ChevronDown
                    className={`size-4 shrink-0 text-ink-3 transition-transform ${expanded ? "rotate-180" : ""}`}
                  />
                </button>

                {expanded && (
                  <div className="space-y-2 border-t border-line px-4 py-3 text-xs leading-6 text-ink-2">
                    <DetailRow label="مسیر ویدیو">
                      <span dir="ltr" className="break-all font-mono">{entry.videoPath}</span>
                    </DetailRow>
                    {entry.outputPath && (
                      <DetailRow label="خروجی">
                        <span dir="ltr" className="break-all font-mono">{entry.outputPath}</span>
                      </DetailRow>
                    )}
                    {entry.reason && (
                      <DetailRow label="دلیل">{entry.reason}</DetailRow>
                    )}
                    {entry.hardsubProvenance && (
                      <DetailRow label="شاهد هاردساب">
                        {entry.hardsubProvenance === "group"
                          ? "تأیید گروهی سه نمونهٔ مستقل"
                          : entry.hardsubProvenance === "filename"
                            ? "نشانهٔ نام فایل"
                            : "تشخیص مستقل همین ویدیو"}
                      </DetailRow>
                    )}
                    {entry.failureStage && (
                      <DetailRow label="مرحله">
                        {PIPELINE_STAGE_LABELS[entry.failureStage as PipelineStage] ??
                          entry.failureStage}
                      </DetailRow>
                    )}
                    <div className="flex flex-wrap gap-x-6">
                      <DetailRow label="شروع">{formatTimestamp(entry.startedAtMs)}</DetailRow>
                      <DetailRow label="مدت">{formatDuration(entry.durationMs)}</DetailRow>
                      {entry.offsetSeconds !== undefined && entry.offsetSeconds !== null && (
                        <DetailRow label="آفست سینک">
                          <span dir="ltr">{entry.offsetSeconds.toFixed(3)}s</span>
                        </DetailRow>
                      )}
                      {entry.syncStrategy && (
                        <DetailRow label="روش سینک">{entry.syncStrategy}</DetailRow>
                      )}
                    </div>
                    {entry.retryOf && (
                      <DetailRow label="تلاش دوبارهٔ رکورد">
                        <span dir="ltr" className="font-mono">{entry.retryOf}</span>
                      </DetailRow>
                    )}
                    {canRetry && (
                      <div className="pt-1">
                        <Button
                          variant="ghost"
                          loading={retryingId === entry.id}
                          disabled={busy || retryingId !== null}
                          onClick={() => void startRetry(entry)}
                        >
                          <RotateCcw className="size-3.5" />
                          تلاش دوباره
                        </Button>
                      </div>
                    )}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}

function DetailRow({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="flex gap-2">
      <span className="shrink-0 text-ink-3">{label}:</span>
      <span className="min-w-0 text-ink-1">{children}</span>
    </div>
  );
}
