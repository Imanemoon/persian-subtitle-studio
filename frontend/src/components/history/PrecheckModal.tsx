import { AlertTriangle, CheckCircle2, Search } from "lucide-react";
import { Button, Modal } from "../ui";
import { fileBaseName } from "../../lib/videoFiles";
import { faNum, formatTimestamp } from "../../lib/format";
import { HISTORY_STATUS_LABELS } from "../../types/history";
import type { HistoryPrecheckMatch } from "../../types/history";

/**
 * هشدار مشاوره‌ای «قبلاً پردازش‌شده» — پیش از شروع پردازش جدید؛ هرگز
 * پردازش را نمی‌بندد و نمی‌پرد: کاربر با «ادامه» صریحاً می‌گذرد.
 * مبنای تطبیق در خود مودال توضیح داده می‌شود (مسیر کامل + حجم یکسان).
 */
export function PrecheckModal({
  open,
  matches,
  busy,
  onContinue,
  onClose,
}: {
  open: boolean;
  matches: HistoryPrecheckMatch[];
  busy: boolean;
  onContinue: () => void;
  onClose: () => void;
}) {
  return (
    <Modal
      open={open}
      title="این فایل‌ها قبلاً پردازش شده‌اند"
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose} disabled={busy}>
            انصراف
          </Button>
          <Button variant="primary" loading={busy} onClick={onContinue}>
            ادامهٔ پردازش
          </Button>
        </>
      }
    >
      <div className="space-y-3 text-sm">
        <p className="text-xs leading-6 text-ink-2">
          مبنای تطبیق: مسیر کامل فایل + حجم یکسان (حجم متفاوت یعنی فایل
          جایگزین شده و هشدار نمی‌گیرد). این فقط هشدار است — پردازش مجدد هیچ
          فایل اصلی‌ای بازنویسی نمی‌کند و خروجی جدید کنار همان‌ها می‌نشیند.
        </p>
        <div className="max-h-56 space-y-1 overflow-y-auto">
          {matches.map((match) => {
            const entry = match.entry;
            return (
              <div
                key={match.videoPath}
                className="rounded-lg border border-line bg-surface-2/60 px-3 py-2"
              >
                <div className="flex items-center justify-between gap-2">
                  <span dir="ltr" className="truncate font-mono text-xs text-ink-1">
                    {fileBaseName(entry.videoFileName)}
                  </span>
                  <span className="shrink-0 text-[11px] text-ink-3">
                    {HISTORY_STATUS_LABELS[entry.status]}
                  </span>
                </div>
                <div className="mt-0.5 flex items-center gap-1.5 text-[11px] leading-5 text-ink-3">
                  <Search className="size-3 shrink-0" />
                  {match.sizeVerified
                    ? "مسیر و حجم یکسان — تطبیق قطعی"
                    : "فقط مسیر یکسان (حجم آن زمان معلوم نبود)"}
                  <span className="mx-1">•</span>
                  {formatTimestamp(entry.completedAtMs)}
                  {entry.profileName && (
                    <>
                      <span className="mx-1">•</span>
                      پروفایل: {entry.profileName}
                    </>
                  )}
                </div>
                {entry.outputPath && (
                  <div className="mt-0.5 flex items-center gap-1.5 text-[11px] text-emerald-300/80">
                    <CheckCircle2 className="size-3 shrink-0" />
                    <span dir="ltr" className="truncate font-mono">
                      {entry.outputPath}
                    </span>
                  </div>
                )}
                {entry.reason && (
                  <div className="mt-0.5 flex items-start gap-1.5 text-[11px] text-amber-300/80">
                    <AlertTriangle className="mt-0.5 size-3 shrink-0" />
                    {entry.reason}
                  </div>
                )}
              </div>
            );
          })}
        </div>
        <p className="text-[11px] leading-5 text-ink-3">
          {faNum(matches.length)} مورد قبلاً پردازش شده است. اگر ادامه بدهید،
          پردازش همان‌طور که الان تنظیم کرده‌اید اجرا می‌شود.
        </p>
      </div>
    </Modal>
  );
}
