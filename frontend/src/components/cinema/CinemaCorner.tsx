import { useEffect, useState } from "react";
import { Clock, Clapperboard } from "lucide-react";
import { useCinemaCorner } from "../../hooks/useCinemaCorner";
import { CINEMA_CATEGORIES } from "../../content/cinema/categories";
import { faNum } from "../../lib/format";
import type { CinemaFact } from "../../content/cinema/types";
import { PosterArt } from "./PosterArt";

const PERSIAN_DIGITS = "۰۱۲۳۴۵۶۷۸۹";

function toPersianDigits(value: string): string {
  return value.replace(/\d/g, (digit) => PERSIAN_DIGITS[Number(digit)]);
}

/** شمارش معکوس کوتاه؛ هرگز منفی نمی‌شود. */
export function formatCinemaCountdown(remainingMs: number): string {
  const totalSeconds = Math.max(0, Math.ceil(remainingMs / 1000));
  const minutes = Math.floor(totalSeconds / 60);
  const seconds = totalSeconds % 60;
  return `${toPersianDigits(String(minutes))}:${toPersianDigits(
    String(seconds).padStart(2, "0"),
  )}`;
}

function useCinemaCountdown(nextFactAt: number | null): number | null {
  const [now, setNow] = useState(() => Date.now());

  useEffect(() => {
    if (nextFactAt === null) return;
    let timer: number | null = null;

    const stop = () => {
      if (timer !== null) {
        window.clearInterval(timer);
        timer = null;
      }
    };
    const start = () => {
      setNow(Date.now());
      if (timer === null) {
        timer = window.setInterval(() => setNow(Date.now()), 1_000);
      }
    };
    const sync = () => {
      if (document.hidden) stop();
      else start();
    };

    sync();
    document.addEventListener("visibilitychange", sync);
    return () => {
      stop();
      document.removeEventListener("visibilitychange", sync);
    };
  }, [nextFactAt]);

  if (nextFactAt === null) return null;
  return Math.max(0, nextFactAt - now);
}

export interface CinemaCornerCardProps {
  fact: CinemaFact;
  seenCount: number;
  total: number;
  nextInMs: number | null;
}

/**
 * کارت خالص و قابل تست گوشهٔ سینما.
 * پوستر اول DOM است تا در چیدمان RTL سمت راست بنشیند؛ متن با min-w-0
 * فضای باقی‌مانده را می‌گیرد و در پنجرهٔ باریک هم می‌شکند، نه اینکه سرریز کند.
 */
export function CinemaCornerCard({
  fact,
  seenCount,
  total,
  nextInMs,
}: CinemaCornerCardProps) {
  const category = CINEMA_CATEGORIES[fact.category];
  const progress = total > 0 ? Math.min(100, Math.max(0, (seenCount / total) * 100)) : 0;

  return (
    <article
      dir="rtl"
      data-testid="cinema-corner"
      aria-label="گوشهٔ سینما — فکت سینمایی"
      className="relative w-full overflow-hidden rounded-xl border border-line/90 bg-surface-1 bg-[radial-gradient(circle_at_top_right,rgba(16,185,129,0.07),transparent_48%)]"
    >
      <div className="pointer-events-none absolute inset-x-10 top-0 h-px bg-gradient-to-r from-transparent via-white/10 to-transparent" />
      <div
        key={fact.id}
        className="animate-cinema-fade flex min-w-0 items-stretch gap-3 p-3 sm:gap-4 sm:p-4"
      >
        <PosterArt fact={fact} />

        <div data-testid="cinema-content" className="flex min-w-0 flex-1 flex-col">
          <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
            <span className="inline-flex items-center gap-1 rounded-md border border-accent/15 bg-accent-dim px-1.5 py-0.5 text-[10px] font-semibold text-accent-strong">
              <Clapperboard className="size-3" />
              گوشهٔ سینما
            </span>
            <span
              className={`rounded-md border px-1.5 py-0.5 text-[10px] font-medium ${category.chipClass}`}
            >
              {category.label}
            </span>
            <span className="ms-auto shrink-0 text-[10px] tabular-nums text-ink-3">
              فکت {faNum(seenCount)} از {faNum(total)}
            </span>
          </div>

          <div className="mt-2 flex min-w-0 flex-wrap items-baseline gap-x-2 gap-y-0.5">
            <h3
              className="line-clamp-2 min-w-0 break-words text-sm font-bold leading-6 text-ink-1"
              title={fact.title}
            >
              {fact.title}
            </h3>
            <span
              dir="ltr"
              className="min-w-0 max-w-full truncate text-[10px] text-ink-3"
              title={`${fact.originalTitle} (${fact.year})`}
            >
              {fact.originalTitle} · {toPersianDigits(String(fact.year))}
            </span>
          </div>

          <p
            data-testid="cinema-fact-text"
            className="mt-1.5 break-words text-[12px] leading-6 text-ink-2 sm:text-[13px]"
          >
            {fact.fact}
          </p>

          <div className="mt-auto flex flex-wrap items-center justify-between gap-x-3 gap-y-1 border-t border-line/60 pt-2 text-[10px] text-ink-3">
            {nextInMs !== null ? (
              <span className="inline-flex shrink-0 items-center gap-1 tabular-nums">
                <Clock className="size-3" />
                فکت بعدی در {formatCinemaCountdown(nextInMs)}
              </span>
            ) : (
              <span />
            )}
            <span
              className="min-w-0 max-w-full truncate text-end opacity-80"
              title={`${fact.source.publication} — ${fact.source.title}`}
            >
              منبع: {fact.source.publication}
            </span>
          </div>
        </div>
      </div>

      <div className="h-0.5 w-full bg-white/5" aria-hidden>
        <div
          className="h-full rounded-full bg-accent/70 transition-[width] duration-500"
          style={{ width: `${progress}%` }}
        />
      </div>
    </article>
  );
}

/** نمایش کارت فقط در طول پردازش فعال؛ لایهٔ چرخه در سطح برنامه است. */
export function CinemaCorner() {
  const { currentFact, seenCount, nextFactAt, active, total } = useCinemaCorner();
  const nextInMs = useCinemaCountdown(active ? nextFactAt : null);

  if (!active || !currentFact) return null;

  return (
    <CinemaCornerCard
      fact={currentFact}
      seenCount={seenCount}
      total={total}
      nextInMs={nextInMs}
    />
  );
}
