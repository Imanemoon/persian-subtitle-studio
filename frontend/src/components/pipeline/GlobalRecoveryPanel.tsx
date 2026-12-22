import { useState } from "react";
import { AlertTriangle, Captions, CheckCircle2, Search } from "lucide-react";
import { Button, Card } from "../ui";
import { api } from "../../lib/api";
import { formatNumber } from "../../lib/format";
import type { PipelineItemSnapshot } from "../../types/pipeline";

function errorText(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return String(error ?? "");
}

/**
 * بازیابی سراسری وقتی هیچ‌کدام از ویدیوهای دسته زیرنویس فارسی قابل‌استفاده
 * ندارند — بدون نیاز به بازکردن تکی هر قسمت. جست‌وجوی اینترنتی همان مسیر
 * موجود را برای قسمت انتخاب‌شده اجرا می‌کند و افزودن مستقیم همان مودال امن
 * فایل/پوشه/ZIP را با تطبیق گروهی و تأیید ابهام باز می‌کند.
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
  const searchable = items.filter((item) => item.recovery?.internetSearch);
  const importable = items.filter((item) => item.recovery?.importSubtitle);
  const [selectedPath, setSelectedPath] = useState("");
  const [searchBusy, setSearchBusy] = useState(false);
  const [message, setMessage] = useState<{
    tone: "success" | "danger";
    text: string;
  } | null>(null);

  const activePath = searchable.some((item) => item.videoPath === selectedPath)
    ? selectedPath
    : (searchable[0]?.videoPath ?? "");
  const activeItem =
    searchable.find((item) => item.videoPath === activePath) ?? null;

  const runInternetSearch = async () => {
    if (!activePath || searchBusy) return;
    setSearchBusy(true);
    setMessage(null);
    try {
      const outcome = await api.openInternetSearch(activePath);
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

  return (
    <div data-testid="global-recovery-panel">
      <Card className="border-amber-500/30 bg-amber-500/[0.03] p-4 sm:p-5">
      <div className="flex flex-wrap items-start gap-3">
        <span className="mt-0.5 flex size-9 shrink-0 items-center justify-center rounded-lg bg-amber-500/10 text-amber-300">
          <AlertTriangle className="size-4.5" aria-hidden />
        </span>
        <div className="min-w-0 flex-1">
          <h3 className="text-sm font-semibold text-ink-1">
            زیرنویس فارسی قابل‌استفاده‌ای پیدا نشد
          </h3>
          <p className="mt-1 text-xs leading-6 text-ink-2">
            هر {formatNumber(items.length)} ویدیوی این دسته بدون زیرنویس فارسی
            قابل‌استفاده ماندند. لازم نیست هر قسمت را جداگانه باز کنید — از همین‌جا
            برای همهٔ قسمت‌ها زیرنویس اضافه کنید یا جست‌وجوی اینترنتی را برای قسمت
            موردنظر اجرا کنید.
          </p>
        </div>
      </div>

      <div className="mt-3 flex flex-wrap items-end gap-3 border-t border-line/60 pt-3">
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
              onClick={() => void runInternetSearch()}
              title="بازکردن فرم محلی قابل‌ویرایش جست‌وجو در Chrome برای همین قسمت — بدون ارسال خودکار"
              data-testid="global-recovery-search"
            >
              <Search className="size-3.5" aria-hidden />
              جست‌وجوی زیرنویس در اینترنت
            </Button>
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
      </div>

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
      </Card>
    </div>
  );
}
