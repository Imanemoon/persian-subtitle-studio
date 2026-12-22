import { useEffect, useMemo, useState } from "react";
import {
  AlertTriangle,
  Captions,
  CheckCircle2,
  ChevronDown,
  Search,
} from "lucide-react";
import { Button, Card } from "../ui";
import { api } from "../../lib/api";
import { formatNumber } from "../../lib/format";
import type { PipelineItemSnapshot } from "../../types/pipeline";
import type { GroupSearchPlan } from "../../types/batchSearch";

function errorText(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return String(error ?? "");
}

/**
 * بازیابی سراسری وقتی هیچ ویدیویی زیرنویس قابل‌استفاده ندارد:
 * یک عبارت خوانا برای کل سریال/مجموعه ساخته می‌شود و کاربر با یک کلیک
 * همان جست‌وجو را در مرورگر باز می‌کند. هیچ جست‌وجوی تک‌قسمتی خودکار یا
 * دانلود ناشناس انجام نمی‌شود؛ افزودن دستی/فایل/ZIP همچنان در دسترس است.
 */
export function GlobalRecoveryPanel({
  items,
  onOpenBatchImport,
  onOpenSingleImport,
}: {
  items: PipelineItemSnapshot[];
  onOpenBatchImport: () => void;
  onOpenSingleImport: (item: PipelineItemSnapshot) => void;
}) {
  const itemPaths = useMemo(() => items.map((item) => item.videoPath), [items]);
  const pathsKey = useMemo(() => itemPaths.join("\n"), [itemPaths]);

  const [plan, setPlan] = useState<GroupSearchPlan | null>(null);
  const [planLoading, setPlanLoading] = useState(true);
  const [planError, setPlanError] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [busy, setBusy] = useState(false);
  const [singleBusy, setSingleBusy] = useState(false);
  const [message, setMessage] = useState<{
    tone: "success" | "danger";
    text: string;
  } | null>(null);
  const [selectedPath, setSelectedPath] = useState("");

  useEffect(() => {
    let disposed = false;
    setPlanLoading(true);
    setPlanError(null);
    if (typeof api.buildGroupSearchPlan !== "function" || !pathsKey) {
      setPlan(null);
      setPlanLoading(false);
      return;
    }
    api
      .buildGroupSearchPlan(itemPaths)
      .then((value) => {
        if (disposed) return;
        setPlan(value);
        setQuery(value.query ?? "");
        setPlanLoading(false);
      })
      .catch((error) => {
        if (disposed) return;
        setPlan(null);
        setQuery("");
        setPlanError(errorText(error));
        setPlanLoading(false);
      });
    return () => {
      disposed = true;
    };
  }, [pathsKey, itemPaths]);

  const activePath = itemPaths.includes(selectedPath)
    ? selectedPath
    : (itemPaths[0] ?? "");
  const activeItem =
    items.find((item) => item.videoPath === activePath) ?? null;

  const openGroupSearch = async () => {
    if (busy) return;
    setBusy(true);
    setMessage(null);
    try {
      const outcome = await api.openGroupSubtitleSearch(itemPaths, query.trim());
      if (outcome.launched) {
        setMessage({
          tone: "success",
          text: outcome.query
            ? `جست‌وجوی «${outcome.query}» در مرورگر باز شد.`
            : "مرورگر باز شد؛ عنوان دلخواه را در گوگل جست‌وجو کنید.",
        });
      } else {
        setMessage({
          tone: "danger",
          text: outcome.message || "باز کردن مرورگر ممکن نشد.",
        });
      }
    } catch (error) {
      setMessage({
        tone: "danger",
        text: `باز کردن جست‌وجو ناموفق بود: ${errorText(error)}`,
      });
    } finally {
      setBusy(false);
    }
  };

  const openSingleSearch = async () => {
    if (!activePath || singleBusy) return;
    setSingleBusy(true);
    setMessage(null);
    try {
      const outcome = await api.openInternetSearch(activePath);
      setMessage({
        tone: outcome.launched ? "success" : "danger",
        text: outcome.launched
          ? `جست‌وجوی «${outcome.query}» در مرورگر باز شد.`
          : outcome.message || "باز کردن مرورگر ممکن نشد.",
      });
    } catch (error) {
      setMessage({
        tone: "danger",
        text: `باز کردن جست‌وجو ناموفق بود: ${errorText(error)}`,
      });
    } finally {
      setSingleBusy(false);
    }
  };

  const summary = (() => {
    if (planLoading) return "در حال شناسایی ویدیوها…";
    if (planError || !plan) {
      return "شناسایی خودکار ممکن نشد؛ عنوان را دستی وارد کنید.";
    }
    switch (plan.kind) {
      case "series":
        return `سریال شناسایی شد: «${plan.title}»${
          plan.seasons.length > 1
            ? ` — ${formatNumber(plan.total)} قسمت · فصل‌های ${plan.seasons
                .map((season) => formatNumber(season))
                .join("، ")}`
            : ` — ${formatNumber(plan.total)} قسمت`
        }`;
      case "movieCollection":
        return `مجموعه شناسایی شد: «${plan.title}» — ${formatNumber(plan.total)} ویدیو`;
      default:
        return "این ویدیوها یک سریال/مجموعهٔ واحد نیستند؛ می‌توانید عنوان را دستی وارد کنید.";
    }
  })();

  return (
    <div data-testid="global-recovery-panel">
      <Card className="border-amber-500/25 bg-amber-500/[0.03] p-4 sm:p-5">
        <div className="flex flex-wrap items-start gap-3">
          <span className="mt-0.5 flex size-9 shrink-0 items-center justify-center rounded-lg bg-amber-500/10 text-amber-300">
            <AlertTriangle className="size-4.5" aria-hidden />
          </span>
          <div className="min-w-0 flex-1">
            <h3 className="text-sm font-semibold text-ink-1">
              زیرنویس پیدا نشد
            </h3>
            <p className="mt-1 text-xs leading-6 text-ink-2">
              برای این ویدیوها یک عبارت جست‌وجو آماده کرده‌ایم؛ با یک کلیک در
              مرورگر جست‌وجو کنید یا زیرنویس دلخواه را اضافه کنید.
            </p>
            <p
              data-testid="global-recovery-series-summary"
              className="mt-2 text-[11px] leading-5 text-ink-2"
            >
              {summary}
            </p>
          </div>
        </div>

        <div className="mt-4 space-y-3 border-t border-line/60 pt-4">
          <div className="space-y-1.5">
            <label
              htmlFor="group-search-query"
              className="block text-[11px] font-medium text-ink-2"
            >
              عبارت جست‌وجو برای همهٔ قسمت‌ها
            </label>
            <input
              id="group-search-query"
              data-testid="group-search-query"
              type="text"
              dir="auto"
              value={query}
              onChange={(event) => {
                setQuery(event.target.value);
                setMessage(null);
              }}
              placeholder="عنوان سریال یا فیلم را وارد کنید…"
              className="h-10 w-full rounded-lg border border-line bg-surface-2 px-3 text-sm text-ink-1 outline-none placeholder:text-ink-3 focus:border-accent"
            />
            <p className="text-[10px] leading-5 text-ink-3">
              {plan?.confident
                ? "این عبارت از عنوان و قسمت‌های شناسایی‌شده ساخته شده و قابل ویرایش است."
                : "عنوان به‌طور مطمئن شناسایی نشد؛ می‌توانید آن را خودتان وارد کنید یا خالی بگذارید."}
            </p>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <Button
              type="button"
              variant="primary"
              className="h-9 px-3.5 text-xs"
              loading={busy}
              disabled={busy || planLoading}
              onClick={() => void openGroupSearch()}
              data-testid="global-recovery-search-all"
            >
              <Search className="size-3.5" aria-hidden />
              {plan?.kind === "series"
                ? "جست‌وجوی زیرنویس برای همه قسمت‌ها"
                : plan?.kind === "movieCollection"
                  ? "جست‌وجوی زیرنویس برای همه فیلم‌ها"
                  : "جست‌وجو در گوگل"}
            </Button>
            <Button
              type="button"
              className="h-9 px-3.5 text-xs"
              onClick={() => {
                if (items.length === 1) {
                  onOpenSingleImport(items[0]);
                } else {
                  onOpenBatchImport();
                }
              }}
              title="افزودن زیرنویس فارسی معتبر از فایل، پوشه یا ZIP"
              data-testid="global-recovery-import"
            >
              <Captions className="size-3.5" aria-hidden />
              افزودن زیرنویس از فایل یا ZIP
            </Button>
          </div>

          {message && (
            <p
              data-testid="global-recovery-message"
              role={message.tone === "danger" ? "alert" : "status"}
              className={`flex items-start gap-1.5 rounded-lg border px-3 py-2 text-[11px] leading-5 ${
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

          {items.length > 0 && (
            <details
              className="rounded-lg border border-line/70 bg-surface-2/30 px-3 py-2 text-[11px] text-ink-2"
              data-testid="global-recovery-advanced-single"
            >
              <summary className="flex cursor-pointer list-none items-center gap-1.5 text-ink-2 hover:text-ink-1">
                <ChevronDown className="size-3.5" aria-hidden />
                گزینه‌های یک قسمت خاص
              </summary>
              <div className="mt-2 flex flex-wrap items-end gap-2">
                <div className="min-w-0 flex-1 basis-56 space-y-1">
                  <label
                    htmlFor="global-recovery-search-target"
                    className="block text-[10px] text-ink-3"
                  >
                    انتخاب قسمت
                  </label>
                  <select
                    id="global-recovery-search-target"
                    data-testid="global-recovery-search-target"
                    value={activePath}
                    disabled={singleBusy || busy}
                    onChange={(event) => {
                      setSelectedPath(event.target.value);
                      setMessage(null);
                    }}
                    className="h-8 w-full rounded-lg border border-line bg-surface-2 px-2 text-[11px] text-ink-1 outline-none focus:border-accent disabled:opacity-50"
                    title={activePath}
                  >
                    {items.map((item) => (
                      <option key={item.videoPath} value={item.videoPath}>
                        {item.videoFileName}
                      </option>
                    ))}
                  </select>
                </div>
                <Button
                  type="button"
                  className="h-8 px-3 text-[11px]"
                  disabled={!activePath || singleBusy}
                  loading={singleBusy}
                  onClick={() => void openSingleSearch()}
                  data-testid="global-recovery-search"
                >
                  <Search className="size-3.5" aria-hidden />
                  جست‌وجوی همین قسمت
                </Button>
                {activeItem && (
                  <Button
                    type="button"
                    className="h-8 px-3 text-[11px]"
                    onClick={() => onOpenSingleImport(activeItem)}
                    data-testid="global-recovery-single-import"
                  >
                    <Captions className="size-3.5" aria-hidden />
                    افزودن زیرنویس به این قسمت
                  </Button>
                )}
              </div>
            </details>
          )}
        </div>
      </Card>
    </div>
  );
}
