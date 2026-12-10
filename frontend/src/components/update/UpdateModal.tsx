import { AlertTriangle, ArrowUpCircle, CheckCircle2, ExternalLink, Loader2 } from "lucide-react";
import { Button, Modal } from "../ui";
import { formatNumber, formatTimestamp } from "../../lib/format";
import type { UpdateState } from "../../types/update";

/**
 * مودال به‌روزرسانی — فقط اطلاع‌رسانی و پیوند صفحهٔ انتشار؛ یادداشت انتشار
 * **متن ساده** است (هرگز HTML رندر نمی‌شود) و پیوند از allowlist بک‌اند می‌آید.
 */
export function UpdateModal({
  open,
  state,
  checking,
  actionError,
  onManualCheck,
  onOpenReleasePage,
  onClose,
}: {
  open: boolean;
  state: UpdateState | null;
  checking: boolean;
  actionError: string | null;
  onManualCheck: () => void;
  onOpenReleasePage: () => void;
  onClose: () => void;
}) {
  return (
    <Modal
      open={open}
      title="بروزرسانی SubSync Studio"
      onClose={onClose}
      footer={
        <>
          {/* بستن فقط با آیکون X در سربرگ مودال انجام می‌شود. */}
          <Button variant="ghost" loading={checking} onClick={onManualCheck}>
            بررسی دوباره
          </Button>
          {state?.status === "updateAvailable" && state.releasePageUrl && (
            <Button variant="primary" onClick={onOpenReleasePage}>
              <ExternalLink className="size-3.5" />
              صفحهٔ دانلود نسخهٔ {state.latestVersion}
            </Button>
          )}
        </>
      }
    >
      <div className="space-y-3 text-sm">
        {checking && !state && (
          <p className="flex items-center gap-2 text-xs text-ink-2">
            <Loader2 className="size-4 animate-spin" />
            در حال بررسی نسخهٔ جدید…
          </p>
        )}

        {state?.status === "updateAvailable" && (
          <div className="space-y-3">
            <p className="flex items-center gap-2 text-sm font-semibold text-amber-300">
              <ArrowUpCircle className="size-4" />
              نسخهٔ جدیدی منتشر شده است
            </p>
            <div className="flex flex-wrap gap-x-6 gap-y-1 text-xs leading-6 text-ink-2">
              <span>
                نسخهٔ نصب‌شده: <span dir="ltr" className="font-mono text-ink-1">{state.currentVersion}</span>
              </span>
              <span>
                نسخهٔ جدید: <span dir="ltr" className="font-mono text-ink-1">{state.latestVersion}</span>
              </span>
              {state.publishedAtMs !== undefined && (
                <span>تاریخ انتشار: {formatTimestamp(state.publishedAtMs)}</span>
              )}
            </div>
            {state.releaseNotes && (
              <div className="rounded-lg border border-line bg-surface-2/60 px-3 py-2">
                <div className="mb-1 text-[11px] font-semibold text-ink-2">یادداشت انتشار:</div>
                {/* متن ساده — هرگز HTML رندر نمی‌شود */}
                <p className="max-h-32 overflow-y-auto whitespace-pre-wrap text-[11px] leading-5 text-ink-3">
                  {state.releaseNotes}
                </p>
              </div>
            )}
            <p className="text-[11px] leading-5 text-ink-3">
              این برنامه هیچ چیزی را خودش دانلود یا نصب نمی‌کند — با دکمهٔ بالا به
              صفحهٔ رسمی GitHub می‌روید و نصب با شماست.
            </p>
          </div>
        )}

        {state?.status === "upToDate" && (
          <p className="flex items-center gap-2 text-sm text-emerald-300">
            <CheckCircle2 className="size-4" />
            برنامه به‌روز است — نسخهٔ نصب‌شده
            <span dir="ltr" className="font-mono">{state.currentVersion}</span>
            همان جدیدترین نسخهٔ stable است.
          </p>
        )}

        {state?.status === "noReleases" && (
          <p className="text-xs leading-6 text-ink-2">
            هنوز هیچ نسخهٔ stable ای منتشر نشده است.
          </p>
        )}

        {state?.status === "failed" && (
          <p className="flex items-start gap-2 text-xs leading-6 text-amber-300">
            <AlertTriangle className="mt-0.5 size-3.5 shrink-0" />
            بررسی به‌روزرسانی ناموفق بود: {state.error ?? "خطای نامشخص"} — با
            «بررسی دوباره» می‌توانید تلاش کنید. این شکست هیچ چیز دیگری را در
            برنامه مختل نمی‌کند.
          </p>
        )}

        {actionError && (
          <p className="flex items-start gap-2 text-xs leading-5 text-red-300">
            <AlertTriangle className="mt-0.5 size-3.5 shrink-0" />
            {actionError}
          </p>
        )}

        {state?.lastCheckedMs !== undefined && state.status !== "failed" && (
          <p className="text-[11px] text-ink-3">
            آخرین بررسی: {formatTimestamp(state.lastCheckedMs)} — بررسی خودکار
            حداکثر {formatNumber(1)} بار در روز انجام می‌شود.
          </p>
        )}
      </div>
    </Modal>
  );
}
