import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  Captions,
  CheckCircle2,
  Film,
  Loader2,
  ListTree,
  X,
  XCircle,
} from "lucide-react";
import { usePipeline } from "../../hooks/usePipeline";
import { useHardsub } from "../../hooks/useHardsub";
import { useTaskFocus } from "../../hooks/useTaskFocus";
import { friendlyStageLabel } from "../../lib/pipeline";
import { faNum } from "../../lib/format";
import type { PageId } from "../../types";

type DockTone = "running" | "success" | "warning" | "danger";

interface DockItem {
  key: string;
  icon: React.ReactNode;
  title: string;
  detail: string;
  tone: DockTone;
  running: boolean;
  /** فقط پایان‌های موفق/اطلاع‌رسانی خودکار بسته می‌شوند. */
  autoDismiss: boolean;
  onClick: () => void;
}

const AUTO_DISMISS_MS = 5_000;
const EXIT_ANIMATION_MS = 180;

/**
 * مرکز اعلان‌ها و تسک‌ها — نوار پایین برنامه، خارج از ناحیهٔ اسکرول محتوا:
 * - هیچ دکمه یا کنترلی را نمی‌پوشاند.
 * - تسک در جریان تا پایان می‌ماند و پیشرفتش گم نمی‌شود.
 * - پایان موفق بعد از حدود ۵ ثانیه خودکار محو می‌شود.
 * - خطا/نیازمند بررسی می‌ماند تا کاربر ببندد.
 * بستن اعلان فقط همان اعلان را پنهان می‌کند؛ نتیجهٔ واقعی در Home و
 * تاریخچه دست‌نخورده می‌ماند.
 */
export function TaskDock({
  onNavigate,
  page,
}: {
  onNavigate: (page: PageId) => void;
  page: PageId;
}) {
  const { runActive, snapshot, summary } = usePipeline();
  const hardsub = useHardsub();
  const { focus, setFocus, softsubPaths, softsubTask, openSoftsub, resetTask } =
    useTaskFocus();

  const [dismissed, setDismissed] = useState<Set<string>>(new Set());
  const [exiting, setExiting] = useState<Set<string>>(new Set());
  const autoTimers = useRef<Map<string, number>>(new Map());
  const exitTimers = useRef<Map<string, number>>(new Map());
  /** وقتی کاربر روی اعلان‌هاست، خواندن متن قطع نشود. */
  const hoveredRef = useRef(false);

  const viewingPipelineView = page === "home" && focus === "pipeline";
  const viewingHardsubView = page === "home" && focus === "hardsub";

  const openPipeline = () => {
    setFocus("pipeline");
    onNavigate("home");
  };
  const openHardsub = () => {
    setFocus("hardsub");
    onNavigate("home");
  };

  const items = useMemo(() => {
    const result: DockItem[] = [];

    // ---- سینک ----
    if (!viewingPipelineView && runActive && snapshot) {
      const percent =
        snapshot.total > 0
          ? Math.min(100, Math.round((snapshot.completed / snapshot.total) * 100))
          : 0;
      result.push({
        key: `pipeline-run:${snapshot.runId}`,
        icon: <ListTree className="size-4 shrink-0 text-emerald-400" />,
        title: "پردازش در جریان است",
        detail:
          snapshot.total > 1
            ? `${faNum(snapshot.completed)} از ${faNum(snapshot.total)} — ${faNum(percent)}٪`
            : friendlyStageLabel(snapshot.stage),
        tone: "running",
        running: true,
        autoDismiss: false,
        onClick: openPipeline,
      });
    } else if (summary && !viewingPipelineView) {
      const c = summary.counts;
      const attention =
        c.failed +
        c.needsReview +
        c.conflicts +
        c.unchangedLowQuality +
        c.needsApiKey +
        c.keyStoreUnavailable +
        c.skipped;
      const tone: DockTone =
        summary.status === "failed"
          ? "danger"
          : summary.status === "cancelled" || attention > 0
            ? "warning"
            : "success";
      const title =
        summary.status === "failed"
          ? "پردازش ناموفق ماند"
          : summary.status === "cancelled"
            ? "پردازش متوقف شد"
            : attention > 0
              ? "پردازش با چند مورد نیازمند بررسی تمام شد"
              : "پردازش کامل شد";
      result.push({
        key: `pipeline-summary:${summary.runId}`,
        icon: <NotificationIcon tone={tone} fallback="pipeline" />,
        title,
        detail:
          tone === "success"
            ? "برای دیدن نتیجه کلیک کنید"
            : attention > 0
              ? `${faNum(attention)} مورد نیازمند بررسی — برای دیدن فهرست کلیک کنید`
              : "برای دیدن جزئیات کلیک کنید",
        tone,
        running: false,
        autoDismiss: tone === "success",
        onClick: openPipeline,
      });
    }

    // ---- هاردساب ----
    if (!viewingHardsubView && hardsub.runActive && hardsub.snapshot) {
      const percent =
        hardsub.snapshot.total > 0
          ? Math.min(
              100,
              Math.round(
                (hardsub.snapshot.completed / hardsub.snapshot.total) * 100,
              ),
            )
          : 0;
      result.push({
        key: `hardsub-run:${hardsub.snapshot.runId}`,
        icon: <Film className="size-4 shrink-0 text-sky-400" />,
        title: "هاردساب در جریان است",
        detail: `${faNum(hardsub.snapshot.completed)} از ${faNum(hardsub.snapshot.total)} — ${faNum(percent)}٪`,
        tone: "running",
        running: true,
        autoDismiss: false,
        onClick: openHardsub,
      });
    } else if (hardsub.summary && !viewingHardsubView) {
      const c = hardsub.summary.counts;
      const tone: DockTone = hardsub.summary.cancelled
        ? "warning"
        : c.failed + c.conflicts > 0
          ? "warning"
          : "success";
      result.push({
        key: `hardsub-summary:${hardsub.summary.runId}`,
        icon: <NotificationIcon tone={tone} fallback="hardsub" />,
        title:
          tone === "success" ? "هاردساب کامل شد" : "هاردساب با چند مورد تمام شد",
        detail:
          tone === "success"
            ? "برای دیدن نتیجه کلیک کنید"
            : "برای دیدن موارد نیازمند بررسی کلیک کنید",
        tone,
        running: false,
        autoDismiss: tone === "success",
        onClick: openHardsub,
      });
    }

    // ---- تنظیم دوبارهٔ زیرنویس ----
    if (resetTask.active || (resetTask.failed && resetTask.message)) {
      result.push({
        key: "subtitle-reset",
        icon: (
          <Captions
            className={`size-4 shrink-0 ${resetTask.failed ? "text-red-400" : "text-amber-400"}`}
          />
        ),
        title: resetTask.failed
          ? "تنظیم دوباره ناموفق بود"
          : "تنظیم دوبارهٔ زیرنویس",
        detail: resetTask.message || "در جریان…",
        tone: resetTask.failed ? "danger" : "running",
        running: resetTask.active,
        autoDismiss: false,
        onClick: openPipeline,
      });
    } else if (!resetTask.active && resetTask.message) {
      result.push({
        key: "subtitle-reset",
        icon: <CheckCircle2 className="size-4 shrink-0 text-emerald-400" />,
        title: "تنظیم دوباره انجام شد",
        detail: resetTask.message,
        tone: "success",
        running: false,
        autoDismiss: true,
        onClick: openPipeline,
      });
    }

    // ---- افزودن زیرنویس همراه ----
    if (softsubTask.active && softsubPaths === null) {
      result.push({
        key: "softsub",
        icon: <Captions className="size-4 shrink-0 text-amber-400" />,
        title: "افزودن زیرنویس همراه",
        detail:
          softsubTask.total > 0
            ? `${faNum(softsubTask.current)} از ${faNum(softsubTask.total)}`
            : "در جریان…",
        tone: "running",
        running: true,
        autoDismiss: false,
        onClick: () => {
          if (softsubTask.lastPaths.length > 0) {
            openSoftsub(softsubTask.lastPaths);
          } else {
            openPipeline();
          }
        },
      });
    } else if (
      !softsubTask.active &&
      softsubTask.message &&
      softsubPaths === null
    ) {
      const failed = softsubTask.message.includes("ناموفق");
      result.push({
        key: "softsub-summary",
        icon: failed ? (
          <XCircle className="size-4 shrink-0 text-red-400" />
        ) : (
          <CheckCircle2 className="size-4 shrink-0 text-emerald-400" />
        ),
        title: failed
          ? "افزودن زیرنویس همراه ناموفق بود"
          : "زیرنویس همراه اضافه شد",
        detail: softsubTask.message,
        tone: failed ? "danger" : "success",
        running: false,
        autoDismiss: !failed,
        onClick: openPipeline,
      });
    }

    return result;
    // openPipeline/openHardsub are stable enough; state values define items.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [
    hardsub.runActive,
    hardsub.snapshot,
    hardsub.summary,
    focus,
    page,
    resetTask,
    runActive,
    setFocus,
    snapshot,
    softsubPaths,
    softsubTask,
    summary,
    onNavigate,
  ]);

  const signature = items
    .map((item) => `${item.key}:${item.tone}:${item.autoDismiss}`)
    .join("|");

  const beginDismiss = useCallback((key: string) => {
    setExiting((prev) => {
      if (prev.has(key)) return prev;
      const next = new Set(prev);
      next.add(key);
      return next;
    });
    if (exitTimers.current.has(key)) return;
    const timer = window.setTimeout(() => {
      setDismissed((prev) => new Set(prev).add(key));
      setExiting((prev) => {
        if (!prev.has(key)) return prev;
        const next = new Set(prev);
        next.delete(key);
        return next;
      });
      exitTimers.current.delete(key);
    }, EXIT_ANIMATION_MS);
    exitTimers.current.set(key, timer);
  }, []);

  useEffect(() => {
    const currentKeys = new Set(items.map((item) => item.key));

    // اعلان‌های حذف‌شده از state باید از حافظهٔ پنهان هم پاک شوند تا اجرای بعدی
    // با همان شناسه دوباره قابل نمایش باشد.
    setDismissed((prev) => {
      const next = new Set([...prev].filter((key) => currentKeys.has(key)));
      if (
        next.size === prev.size &&
        [...next].every((key) => prev.has(key))
      ) {
        return prev;
      }
      return next;
    });

    for (const [key, timer] of autoTimers.current) {
      if (!currentKeys.has(key) || dismissed.has(key)) {
        window.clearTimeout(timer);
        autoTimers.current.delete(key);
      }
    }
    const schedule = (key: string) => {
      const timer = window.setTimeout(() => {
        if (hoveredRef.current) {
          // تا وقتی کاربر روی اعلان است، زمان‌بندی دوباره ادامه پیدا می‌کند.
          schedule(key);
          return;
        }
        autoTimers.current.delete(key);
        beginDismiss(key);
      }, AUTO_DISMISS_MS);
      autoTimers.current.set(key, timer);
    };

    for (const item of items) {
      if (
        !item.autoDismiss ||
        item.running ||
        dismissed.has(item.key) ||
        autoTimers.current.has(item.key)
      ) {
        continue;
      }
      schedule(item.key);
    }
  }, [signature, dismissed, beginDismiss, items]);

  useEffect(() => {
    return () => {
      for (const timer of autoTimers.current.values()) window.clearTimeout(timer);
      for (const timer of exitTimers.current.values()) window.clearTimeout(timer);
      autoTimers.current.clear();
      exitTimers.current.clear();
    };
  }, []);

  const visible = items.filter((item) => !dismissed.has(item.key));
  if (visible.length === 0) return null;

  return (
    <div
      className="shrink-0 border-t border-line bg-surface-1/95"
      role="region"
      aria-label="اعلان‌ها و تسک‌ها"
      aria-live="polite"
      onPointerEnter={() => {
        hoveredRef.current = true;
      }}
      onPointerLeave={() => {
        hoveredRef.current = false;
      }}
    >
      <div className="mx-auto max-w-6xl px-4 py-2.5">
        <div className="mb-1.5 text-[11px] font-semibold text-ink-3">
          اعلان‌ها و تسک‌ها ({faNum(visible.length)})
        </div>
        <div className="flex max-h-[26vh] flex-wrap gap-2 overflow-y-auto">
          {visible.map((item) => {
            const leaving = exiting.has(item.key);
            return (
              <div
                key={item.key}
                role={item.tone === "danger" ? "alert" : "status"}
                className={`relative flex min-w-[16rem] max-w-[22rem] flex-1 items-start rounded-lg border border-line/70 bg-surface-2/35 transition-colors ${
                  leaving ? "animate-toast-out" : "animate-toast-in"
                }`}
              >
                <button
                  onClick={item.onClick}
                  className={`flex min-w-0 flex-1 items-start gap-2.5 rounded-lg px-2.5 py-2 text-start transition-colors hover:bg-surface-2 ${
                    item.running ? "pe-2.5" : "pe-8"
                  }`}
                  title={`${item.title} — ${item.detail}`}
                >
                  {item.icon}
                  <span className="min-w-0 flex-1">
                    <span className="flex items-center gap-1.5">
                      <span className="truncate text-xs font-semibold text-ink-1">
                        {item.title}
                      </span>
                      {item.running && (
                        <Loader2 className="size-3 shrink-0 animate-spin text-ink-3" />
                      )}
                    </span>
                    <span className="mt-0.5 block truncate text-[11px] text-ink-3">
                      {item.detail}
                    </span>
                  </span>
                </button>
                {!item.running && (
                  <button
                    type="button"
                    onClick={() => beginDismiss(item.key)}
                    aria-label={`بستن اعلان ${item.title}`}
                    title="بستن اعلان"
                    className="absolute end-1 top-1.5 flex size-6 items-center justify-center rounded-md text-ink-3 transition-colors hover:bg-surface-2 hover:text-ink-1"
                  >
                    <X className="size-3.5" />
                  </button>
                )}
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}

function NotificationIcon({
  tone,
  fallback,
}: {
  tone: DockTone;
  fallback: "pipeline" | "hardsub";
}) {
  if (tone === "danger") {
    return <XCircle className="size-4 shrink-0 text-red-400" />;
  }
  if (tone === "warning") {
    return <AlertTriangle className="size-4 shrink-0 text-amber-400" />;
  }
  return fallback === "pipeline" ? (
    <CheckCircle2 className="size-4 shrink-0 text-emerald-400" />
  ) : (
    <Film className="size-4 shrink-0 text-sky-400" />
  );
}
