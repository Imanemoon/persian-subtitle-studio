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
import { formatNumber } from "../../lib/format";
import type { PageId } from "../../types";

type DockTone = "running" | "success" | "warning" | "danger";

interface DockItem {
  key: string;
  icon: React.ReactNode;
  title: string;
  detail: string;
  tone: DockTone;
  running: boolean;
  /** همهٔ اعلان‌های غیردرحال‌اجرا خودکار بسته می‌شوند؛ مهم‌ها مهلت بیشتری دارند. */
  autoDismiss: boolean;
  onClick: () => void;
}

const SUCCESS_DISMISS_MS = 5_000;
const WARNING_DISMISS_MS = 10_000;
const DANGER_DISMISS_MS = 15_000;
const EXIT_ANIMATION_MS = 180;
/** سقف Toastهای هم‌زمان — نه یک نوار تمام‌عرض و نه چند لایه روی هم. */
const MAX_VISIBLE_TOASTS = 3;

function dismissDelayMs(tone: DockTone): number {
  switch (tone) {
    case "warning":
      return WARNING_DISMISS_MS;
    case "danger":
      return DANGER_DISMISS_MS;
    default:
      return SUCCESS_DISMISS_MS;
  }
}

/**
 * مرکز اعلان‌ها و تسک‌ها — پشتهٔ Toast کوچک و شناور در پایین‌راست صفحه:
 * - بیرون از جریان محتوا؛ هیچ دکمه یا کنترلی را نمی‌پوشاند و layout را جابه‌جا نمی‌کند.
 * - حداکثر ۳ اعلان هم‌زمان؛ اعلان‌های بعدی در صف می‌مانند.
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
  /**
   * فقط زمانی که کاربر واقعاً روی یک Toast مشخص است خواندنش متوقف می‌شود.
   * با حذف/جابه‌جایی آیتم‌ها این حالت پاک می‌شود تا تایمر هرگز برای همیشه
   * معلق نماند (باگ اعلان‌های چسبیده به صفحه).
   */
  const [hoveredKey, setHoveredKey] = useState<string | null>(null);
  const hoveredKeyRef = useRef<string | null>(null);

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
            ? `${formatNumber(snapshot.completed)} از ${formatNumber(snapshot.total)} — ${formatNumber(percent)}٪`
            : friendlyStageLabel(snapshot.stage),
        tone: "running",
        running: true,
        autoDismiss: false,
        onClick: openPipeline,
      });
    } else if (summary && !viewingPipelineView) {
      const c = summary.counts;
      const ready = c.synced + c.softsubbed + c.alreadySynced;
      const hardsub = c.hardsubbed;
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
            : hardsub > 0 && ready === 0 && attention === 0
              ? "زیرنویس در تصویر پیدا شد"
              : hardsub > 0 && attention > 0
                ? "پردازش با چند مورد تمام شد"
                : attention > 0
                  ? "پردازش با چند مورد نیازمند بررسی تمام شد"
                  : "پردازش کامل شد";
      result.push({
        key: `pipeline-summary:${summary.runId}`,
        icon: <NotificationIcon tone={tone} fallback="pipeline" />,
        title,
        detail:
          hardsub > 0
            ? `${formatNumber(hardsub)} ویدیو زیرنویس چسبیده به تصویر دارد${attention > 0 ? ` و ${formatNumber(attention)} مورد نیازمند بررسی` : ""}؛ فایل اصلی دست‌نخورده است.`
            : tone === "success"
              ? "همهٔ ویدیوها بدون خطا آماده یا سینک شدند."
              : attention > 0
                ? `${formatNumber(attention)} مورد نیازمند بررسی — فایل اصلی دست‌نخورده است.`
                : "همهٔ ویدیوها بدون خطا آماده یا سینک شدند.",
        tone,
        running: false,
        autoDismiss: true,
        onClick: openPipeline,
      });
    }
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
        detail: `${formatNumber(hardsub.snapshot.completed)} از ${formatNumber(hardsub.snapshot.total)} — ${formatNumber(percent)}٪`,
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
        autoDismiss: true,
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
        autoDismiss: !resetTask.active,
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
            ? `${formatNumber(softsubTask.current)} از ${formatNumber(softsubTask.total)}`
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
        autoDismiss: true,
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

    // اگر Toast زیر نشانگر حذف شد، حالت hover نباید روی اعلان بعدی بماند.
    if (hoveredKeyRef.current && !currentKeys.has(hoveredKeyRef.current)) {
      hoveredKeyRef.current = null;
      setHoveredKey(null);
    }

    const visibleKeys = new Set(
      items
        .filter((item) => !dismissed.has(item.key))
        .slice(0, MAX_VISIBLE_TOASTS)
        .map((item) => item.key),
    );
    for (const [key, timer] of autoTimers.current) {
      if (
        !currentKeys.has(key) ||
        dismissed.has(key) ||
        !visibleKeys.has(key) ||
        hoveredKeyRef.current === key
      ) {
        window.clearTimeout(timer);
        autoTimers.current.delete(key);
      }
    }

    for (const item of items) {
      if (
        !visibleKeys.has(item.key) ||
        !item.autoDismiss ||
        item.running ||
        dismissed.has(item.key) ||
        hoveredKeyRef.current === item.key ||
        autoTimers.current.has(item.key)
      ) {
        continue;
      }
      const delay = dismissDelayMs(item.tone);
      const timer = window.setTimeout(() => {
        autoTimers.current.delete(item.key);
        if (hoveredKeyRef.current === item.key) return;
        beginDismiss(item.key);
      }, delay);
      autoTimers.current.set(item.key, timer);
    }
  }, [signature, dismissed, beginDismiss, items, hoveredKey]);

  useEffect(() => {
    return () => {
      for (const timer of autoTimers.current.values()) window.clearTimeout(timer);
      for (const timer of exitTimers.current.values()) window.clearTimeout(timer);
      autoTimers.current.clear();
      exitTimers.current.clear();
    };
  }, []);

  const visible = items
    .filter((item) => !dismissed.has(item.key))
    .slice(0, MAX_VISIBLE_TOASTS);
  if (visible.length === 0) return null;

  return (
    <div
      data-testid="toast-stack"
      className="pointer-events-none fixed bottom-4 right-4 z-40 flex max-h-[60vh] w-[min(26rem,calc(100vw-2rem))] flex-col gap-2.5 overflow-y-auto"
      role="region"
      aria-label="اعلان‌ها"
      aria-live="polite"
    >
      {visible.map((item) => {
        const leaving = exiting.has(item.key);
        return (
          <div
            key={item.key}
            role={item.tone === "danger" ? "alert" : "status"}
            onPointerEnter={() => {
              hoveredKeyRef.current = item.key;
              setHoveredKey(item.key);
            }}
            onPointerLeave={() => {
              if (hoveredKeyRef.current === item.key) {
                hoveredKeyRef.current = null;
                setHoveredKey(null);
              }
            }}
            className={`pointer-events-auto relative flex w-full items-start rounded-xl border border-line/80 bg-surface-1/95 shadow-lg shadow-black/30 transition-colors ${
              leaving ? "animate-toast-out" : "animate-toast-in"
            }`}
          >
            <button
              type="button"
              onClick={item.onClick}
              className={`flex min-w-0 flex-1 items-start gap-3 rounded-xl px-3.5 py-3 text-start transition-colors hover:bg-surface-2 ${
                item.running ? "pe-3.5" : "pe-10"
              }`}
              title={`${item.title} — ${item.detail}`}
            >
              <span className="mt-0.5 shrink-0">{item.icon}</span>
              <span className="min-w-0 flex-1">
                <span className="flex items-center gap-1.5">
                  <span className="line-clamp-2 text-[13px] font-semibold leading-5 text-ink-1">
                    {item.title}
                  </span>
                  {item.running && (
                    <Loader2 className="size-3.5 shrink-0 animate-spin text-ink-3" />
                  )}
                </span>
                <span className="mt-0.5 block line-clamp-2 text-xs leading-5 text-ink-2">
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
                className="absolute end-1.5 top-2 flex size-7 items-center justify-center rounded-md text-ink-3 transition-colors hover:bg-surface-2 hover:text-ink-1"
              >
                <X className="size-3.5" />
              </button>
            )}
          </div>
        );
      })}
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
