import {
  AlertTriangle,
  ArrowUpCircle,
  CheckCircle2,
  Download,
  Loader2,
  RefreshCw,
  ShieldCheck,
  X,
} from "lucide-react";
import { Button, Modal } from "../ui";
import { formatNumber } from "../../lib/format";
import type { UpdateInstallState, UpdateState } from "../../types/update";

function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 MB";
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${Math.max(1, Math.round(bytes / 1024))} KB`;
}

function progressLabel(status: UpdateInstallState["status"]): string {
  switch (status) {
    case "downloading":
      return "در حال دریافت نسخهٔ جدید…";
    case "verifying":
      return "در حال بررسی سلامت فایل نصب…";
    case "launching":
      return "در حال باز کردن نصب‌کنندهٔ ویندوز…";
    case "launched":
      return "نصب‌کننده باز شد";
    case "cancelled":
      return "دریافت لغو شد";
    case "failed":
      return "نصب به‌روزرسانی انجام نشد";
    default:
      return "";
  }
}

/**
 * پنجرهٔ برجستهٔ به‌روزرسانی — نسخهٔ فعلی/جدید، خلاصهٔ تغییرات و دو انتخاب
 * روشن: «همین الان نصب می‌کنم» یا «بعداً». نصب فقط پس از تأیید checksum رسمی.
 */
export function UpdateModal({
  open,
  state,
  checking,
  actionError,
  installState,
  installError,
  onManualCheck,
  onOpenReleasePage,
  onInstallNow,
  onCancelInstall,
  onLater,
  onClose,
}: {
  open: boolean;
  state: UpdateState | null;
  checking: boolean;
  actionError: string | null;
  installState?: UpdateInstallState | null;
  installError?: string | null;
  onManualCheck: () => void;
  onOpenReleasePage: () => void;
  onInstallNow?: () => void;
  onCancelInstall?: () => void;
  onLater?: () => void;
  onClose: () => void;
}) {
  const available = state?.status === "updateAvailable";
  const installActive =
    installState?.status === "downloading" ||
    installState?.status === "verifying" ||
    installState?.status === "launching";
  const installDone = installState?.status === "launched";
  const installFailed =
    installState?.status === "failed" || installState?.status === "cancelled";
  const later = onLater ?? onClose;
  const canInstall = available && Boolean(state?.installer);

  return (
    <Modal
      open={open}
      title="به‌روزرسانی SubSync Studio"
      wide
      onClose={installActive ? () => {} : onClose}
      footer={
        <>
          <Button
            variant="ghost"
            className="h-9 px-3 text-xs"
            loading={checking}
            disabled={installActive}
            onClick={onManualCheck}
            data-testid="update-recheck"
          >
            <RefreshCw className="size-3.5" aria-hidden />
            بررسی دوباره
          </Button>
          {available && !installDone && onLater && (
            <Button
              variant="ghost"
              className="h-9 px-3 text-xs"
              disabled={installActive}
              onClick={later}
              data-testid="update-later-footer"
            >
              بعداً
            </Button>
          )}
        </>
      }
    >
      <div data-testid="update-modal" className="space-y-4 text-sm">
        {available && state && (
          <>
            <div className="flex items-start gap-3 rounded-2xl border border-accent/25 bg-gradient-to-l from-accent/12 via-surface-2/40 to-surface-2/20 p-4">
              <span className="flex size-11 shrink-0 items-center justify-center rounded-2xl bg-accent/20 text-accent-strong">
                <ArrowUpCircle className="size-6" aria-hidden />
              </span>
              <div className="min-w-0">
                <h3 className="text-base font-bold text-ink-1">
                  نسخهٔ جدید SubSync Studio آماده است
                </h3>
                <p className="mt-1 text-xs leading-6 text-ink-2">
                  نسخهٔ تازه‌تر و پایدار برای ویندوز منتشر شده است. می‌توانید
                  همین حالا نصب کنید یا آن را به اجرای بعدی موکول کنید.
                </p>
              </div>
            </div>

            <div className="grid grid-cols-2 gap-2 text-center">
              <div className="rounded-xl border border-line bg-surface-2/40 px-3 py-2.5">
                <div className="text-[10px] text-ink-3">نسخهٔ فعلی</div>
                <div
                  data-testid="update-current-version"
                  dir="ltr"
                  className="mt-0.5 font-mono text-sm font-semibold text-ink-2"
                >
                  {state.currentVersion}
                </div>
              </div>
              <div className="rounded-xl border border-accent/35 bg-accent/10 px-3 py-2.5">
                <div className="text-[10px] text-accent-strong">نسخهٔ جدید</div>
                <div
                  data-testid="update-latest-version"
                  dir="ltr"
                  className="mt-0.5 font-mono text-sm font-bold text-accent-strong"
                >
                  {state.latestVersion}
                </div>
              </div>
            </div>

            {state.releaseNotes && (
              <div
                data-testid="update-release-notes"
                className="rounded-xl border border-line bg-surface-2/35 px-3.5 py-3"
              >
                <div className="mb-1.5 text-[11px] font-semibold text-ink-2">
                  نکته‌های این نسخه
                </div>
                <p className="max-h-36 overflow-y-auto whitespace-pre-wrap text-[11px] leading-6 text-ink-3">
                  {state.releaseNotes}
                </p>
              </div>
            )}

            {installState && installState.status !== "idle" && (
              <div
                data-testid="update-install-section"
                className="space-y-2.5 rounded-xl border border-line bg-surface-2/40 p-3.5"
              >
                <div className="flex items-center justify-between gap-2 text-xs">
                  <span className="flex items-center gap-1.5 font-medium text-ink-1">
                    {installActive && (
                      <Loader2 className="size-3.5 animate-spin text-accent" aria-hidden />
                    )}
                    {installDone && (
                      <CheckCircle2 className="size-4 text-emerald-400" aria-hidden />
                    )}
                    {installFailed && (
                      <AlertTriangle className="size-4 text-amber-300" aria-hidden />
                    )}
                    {progressLabel(installState.status)}
                  </span>
                  {installState.status === "downloading" && (
                    <span
                      data-testid="update-progress-percent"
                      dir="ltr"
                      className="font-mono text-[11px] text-ink-2"
                    >
                      {formatNumber(installState.percent)}٪
                    </span>
                  )}
                </div>
                {installActive && (
                  <div
                    data-testid="update-progress"
                    role="progressbar"
                    aria-valuemin={0}
                    aria-valuemax={100}
                    aria-valuenow={
                      installState.status === "downloading"
                        ? installState.percent
                        : 100
                    }
                    className="h-2 overflow-hidden rounded-full bg-surface-2"
                  >
                    <div
                      className="h-full rounded-full bg-accent transition-[width] duration-200"
                      style={{
                        width: `${
                          installState.status === "downloading"
                            ? Math.max(2, installState.percent)
                            : 100
                        }%`,
                      }}
                    />
                  </div>
                )}
                {installState.status === "downloading" && (
                  <div
                    data-testid="update-progress-bytes"
                    className="text-[10px] text-ink-3"
                  >
                    {formatBytes(installState.downloadedBytes)}
                    {installState.totalBytes
                      ? ` از ${formatBytes(installState.totalBytes)}`
                      : ""}
                  </div>
                )}
                <p
                  data-testid="update-install-message"
                  className={`text-[11px] leading-5 ${
                    installFailed ? "text-amber-200" : "text-ink-2"
                  }`}
                >
                  {installState.message}
                </p>
                {installActive && installState.status !== "launching" && onCancelInstall && (
                  <Button
                    type="button"
                    variant="ghost"
                    className="h-8 px-3 text-[11px]"
                    onClick={onCancelInstall}
                    data-testid="update-install-cancel"
                  >
                    لغو دریافت
                  </Button>
                )}
                {installDone && (
                  <div className="flex items-start gap-1.5 text-[11px] leading-5 text-emerald-300">
                    <ShieldCheck className="mt-0.5 size-3.5 shrink-0" aria-hidden />
                    سلامت فایل نصب پیش از اجرا تأیید شد.
                  </div>
                )}
              </div>
            )}

            {installError && (
              <p
                role="alert"
                className="flex items-start gap-1.5 rounded-lg border border-red-500/25 bg-red-500/10 px-3 py-2 text-[11px] leading-5 text-red-200"
              >
                <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
                {installError}
              </p>
            )}

            {!state.installer && (
              <p className="text-[11px] leading-5 text-amber-200/90">
                فایل نصب رسمی برای این نسخه پیدا نشد؛ می‌توانید صفحهٔ انتشار را
                باز کنید.
              </p>
            )}

            {!installDone && (
              <div className="flex flex-wrap items-center gap-2 pt-1">
                <Button
                  type="button"
                  variant="primary"
                  className="h-10 flex-1 px-4 text-sm"
                  disabled={!canInstall || installActive}
                  loading={installActive}
                  onClick={onInstallNow}
                  data-testid="update-install-now"
                >
                  <Download className="size-4" aria-hidden />
                  همین الان نصب می‌کنم
                </Button>
                <Button
                  type="button"
                  className="h-10 flex-1 px-4 text-sm"
                  disabled={installActive}
                  onClick={later}
                  data-testid="update-later"
                >
                  <X className="size-4" aria-hidden />
                  بعداً
                </Button>
              </div>
            )}
            {installDone && (
              <Button
                type="button"
                variant="primary"
                className="h-10 w-full px-4 text-sm"
                onClick={onClose}
                data-testid="update-close-launched"
              >
                بستن
              </Button>
            )}

            {!installActive && !installDone && state.releasePageUrl && (
              <button
                type="button"
                onClick={onOpenReleasePage}
                className="mx-auto block text-[10px] text-ink-3 underline-offset-2 hover:text-ink-1 hover:underline"
              >
                مشاهدهٔ صفحهٔ انتشار در GitHub
              </button>
            )}
          </>
        )}

        {!state && checking && (
          <p className="flex items-center gap-2 text-xs text-ink-2">
            <Loader2 className="size-4 animate-spin" />
            در حال بررسی نسخهٔ جدید…
          </p>
        )}

        {state?.status === "upToDate" && (
          <div className="flex items-center gap-2 rounded-xl border border-emerald-500/25 bg-emerald-500/8 px-3 py-3 text-xs text-emerald-300">
            <CheckCircle2 className="size-4 shrink-0" aria-hidden />
            <span>
              همه‌چیز به‌روز است — نسخهٔ{" "}
              <span dir="ltr" className="font-mono">{state.currentVersion}</span>{" "}
              جدیدترین نسخهٔ پایدار است.
            </span>
          </div>
        )}

        {state?.status === "noReleases" && (
          <p className="text-xs leading-6 text-ink-2">
            هنوز نسخهٔ پایداری منتشر نشده است.
          </p>
        )}

        {state?.status === "failed" && (
          <p className="flex items-start gap-2 rounded-lg border border-amber-500/25 bg-amber-500/8 px-3 py-2 text-xs leading-6 text-amber-200">
            <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
            بررسی به‌روزرسانی ممکن نشد. اتصال اینترنت را بررسی کنید و دوباره
            تلاش کنید.
          </p>
        )}

        {actionError && (
          <p
            role="alert"
            className="flex items-start gap-2 text-xs leading-5 text-red-300"
          >
            <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
            {actionError}
          </p>
        )}
      </div>
    </Modal>
  );
}
