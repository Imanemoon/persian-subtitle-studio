import {
  FileVideo,
  FolderOpen,
  Loader2,
  Square,
  UploadCloud,
} from "lucide-react";
import { Button } from "../ui";
import { formatNumber } from "../../lib/format";

export interface ActiveScan {
  folderName: string;
  index: number;
  total: number;
  videosFound: number | null;
  onStop: () => void;
}

interface DropZoneProps {
  variant: "hero" | "compact";
  dragging: boolean;
  busy?: boolean;
  /** پردازش دیگری در جریان است — محل افزودن می‌ماند، ولی فعلاً غیرفعال */
  blocked?: boolean;
  scan?: ActiveScan | null;
  onChooseFiles: () => void;
  onChooseFolder: () => void;
}

/**
 * ناحیهٔ اصلی افزودن ویدیو — همان مکانیزم بومی Tauri برای فایل، چند فایل
 * و پوشه. حالت hero فقط وقتی فهرستی در جریان نیست دیده می‌شود؛ پس از شروع
 * پردازش به نوار فشرده تبدیل می‌شود تا فهرست، محتوای اصلی بماند.
 */
export function DropZone({
  variant,
  dragging,
  busy = false,
  blocked = false,
  scan = null,
  onChooseFiles,
  onChooseFolder,
}: DropZoneProps) {
  if (variant === "compact") {
    return (
      <section
        aria-label="افزودن ویدیو یا پوشه"
        data-dragging={dragging || undefined}
        className={`flex flex-wrap items-center gap-3 rounded-2xl border px-4 py-3 transition-all duration-200 ${
          dragging
            ? "border-accent/70 bg-accent-dim shadow-[0_0_0_4px_rgba(16,185,129,0.07)]"
            : "border-line bg-surface-1"
        }`}
      >
        <span
          className={`flex size-10 shrink-0 items-center justify-center rounded-xl transition-colors ${
            dragging
              ? "bg-accent text-zinc-950"
              : "bg-surface-2 text-ink-2"
          }`}
          aria-hidden
        >
          {dragging ? (
            <UploadCloud className="size-5" />
          ) : (
            <FileVideo className="size-5" />
          )}
        </span>
        <div className="min-w-0 flex-1">
          <div className="truncate text-sm font-semibold text-ink-1">
            {dragging ? "رها کن تا پردازش شروع شود" : "افزودن ویدیو یا پوشه"}
          </div>
          <div className="mt-0.5 truncate text-[11px] text-ink-3">
            {scan
              ? scanLabel(scan)
              : busy
                ? "در حال آماده‌سازی…"
                : blocked
                  ? "پس از پایان پردازش فعلی می‌توانید مورد تازه اضافه کنید"
                  : "فایل‌ها را اینجا رها کن یا انتخاب کن"}
          </div>
        </div>
        <div className="flex shrink-0 items-center gap-2">
          <Button
            className="h-8 w-8 px-0"
            disabled={busy || blocked || scan !== null}
            onClick={onChooseFolder}
            aria-label="انتخاب پوشه"
            title={
              blocked
                ? "پس از پایان پردازش فعلی"
                : "افزودن همهٔ ویدیوهای یک پوشه"
            }
          >
            <FolderOpen className="size-3.5" aria-hidden />
          </Button>
          <Button
            variant="primary"
            className="h-8 w-8 px-0"
            disabled={busy || blocked || scan !== null}
            onClick={onChooseFiles}
            aria-label="انتخاب فایل"
            title="افزودن یک فایل ویدیویی تازه"
          >
            <FileVideo className="size-3.5" aria-hidden />
          </Button>
        </div>
      </section>
    );
  }

  return (
    <section
      aria-label="افزودن ویدیو یا پوشه"
      data-dragging={dragging || undefined}
      className={`relative w-full overflow-hidden rounded-3xl border px-6 py-10 text-center transition-all duration-200 sm:px-10 sm:py-14 ${
        dragging
          ? "scale-[1.01] border-accent/70 bg-accent-dim shadow-[0_0_0_6px_rgba(16,185,129,0.06)]"
          : "border-line bg-surface-1"
      }`}
    >
      <div className="pointer-events-none absolute inset-x-10 top-0 h-px bg-gradient-to-r from-transparent via-white/10 to-transparent" />
      <div className="flex flex-col items-center">
        <div
          className={`flex size-16 items-center justify-center rounded-2xl transition-all duration-200 ${
            dragging
              ? "scale-105 bg-accent text-zinc-950"
              : "bg-surface-2 text-accent-strong"
          }`}
          aria-hidden
        >
          <UploadCloud className={`size-8 ${dragging ? "animate-pulse" : ""}`} />
        </div>

        <h1 className="mt-6 text-3xl font-bold leading-tight text-ink-1 sm:text-4xl">
          {dragging ? "رهایش کن" : "فایل‌هات رو اینجا رها کن"}
        </h1>
        <p className="mt-3 text-base text-ink-2">
          فیلم، سریال یا حتی یک پوشه کامل
        </p>
        <p className="mt-1.5 text-xs text-ink-3">
          یا برای انتخاب فایل و پوشه کلیک کن
        </p>

        {scan ? (
          <ScanStatus scan={scan} />
        ) : (
          <div className="mt-7 flex flex-wrap items-center justify-center gap-2.5">
            <Button
              variant="primary"
              className="h-11 px-6 text-sm"
              disabled={busy}
              onClick={onChooseFiles}
            >
              <FileVideo className="size-4" />
              انتخاب فایل‌ها
            </Button>
            <Button
              className="h-11 px-5 text-sm"
              disabled={busy}
              onClick={onChooseFolder}
            >
              <FolderOpen className="size-4" />
              انتخاب پوشه
            </Button>
          </div>
        )}

        <p className="mt-7 text-[11px] leading-5 text-ink-3">
          MKV، MP4، AVI و فرمت‌های رایج — چند فایل یا پوشه هم‌زمان هم می‌شود
        </p>
      </div>
    </section>
  );
}

function ScanStatus({ scan }: { scan: ActiveScan }) {
  return (
    <div
      aria-live="polite"
      className="mt-6 flex max-w-full flex-wrap items-center justify-center gap-x-3 gap-y-2 rounded-xl border border-line bg-surface-2/60 px-4 py-3 text-xs text-ink-2"
    >
      <span className="inline-flex items-center gap-2">
        <Loader2 className="size-3.5 shrink-0 animate-spin text-accent-strong" />
        شناسایی ویدیوها در «{scan.folderName}»
        {scan.total > 1 && (
          <span className="text-ink-3">
            ({formatNumber(scan.index)} از {formatNumber(scan.total)})
          </span>
        )}
      </span>
      {scan.videosFound !== null && (
        <span className="text-ink-3">
          {formatNumber(scan.videosFound)} ویدیو تا این لحظه
        </span>
      )}
      <button
        type="button"
        onClick={scan.onStop}
        aria-label="توقف"
        title="توقف شناسایی پوشه"
        className="inline-flex size-6 items-center justify-center rounded-md text-red-400 transition-colors hover:bg-red-500/10 hover:text-red-300"
      >
        <Square className="size-2.5" aria-hidden />
      </button>
    </div>
  );
}

function scanLabel(scan: ActiveScan): string {
  const position = scan.total > 1 ? ` (${formatNumber(scan.index)} از ${formatNumber(scan.total)})` : "";
  const found =
    scan.videosFound !== null ? ` — ${formatNumber(scan.videosFound)} ویدیو` : "";
  return `شناسایی «${scan.folderName}»${position}${found}`;
}
