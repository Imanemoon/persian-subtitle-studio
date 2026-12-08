import { Clapperboard } from "lucide-react";
import { useCinemaCorner } from "../../hooks/useCinemaCorner";
import { CINEMA_CATEGORIES } from "../../content/cinema/categories";
import type { CinemaFact } from "../../content/cinema/types";
import { PosterArt } from "./PosterArt";

const PERSIAN_DIGITS = "۰۱۲۳۴۵۶۷۸۹";

function toPersianDigits(value: string): string {
  return value.replace(/\d/g, (digit) => PERSIAN_DIGITS[Number(digit)]);
}

export interface CinemaCornerCardProps {
  fact: CinemaFact;
}

/**
 * کارت خالص و قابل تست گوشهٔ سینما.
 *
 * تعداد فکت‌ها، شمارهٔ فکت جاری و زمان فکت بعدی عمداً هیچ‌جا نمایش داده
 * نمی‌شوند؛ حتی در tooltip یا aria. پوستر اول DOM است تا در چیدمان RTL سمت
 * راست بنشیند؛ متن با min-w-0 فضای باقی‌مانده را می‌گیرد و در پنجرهٔ باریک
 * هم می‌شکند، نه اینکه سرریز کند.
 */
export function CinemaCornerCard({ fact }: CinemaCornerCardProps) {
  const category = CINEMA_CATEGORIES[fact.category];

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

          <div className="mt-auto flex min-w-0 items-center justify-end border-t border-line/60 pt-2 text-[10px] text-ink-3">
            <span
              className="min-w-0 max-w-full truncate text-end opacity-80"
              title={`${fact.source.publication} — ${fact.source.title}`}
            >
              منبع: {fact.source.publication}
            </span>
          </div>
        </div>
      </div>
    </article>
  );
}

/** نمایش کارت فقط در طول پردازش فعال؛ لایهٔ چرخه در سطح برنامه است. */
export function CinemaCorner() {
  const { currentFact, active } = useCinemaCorner();

  if (!active || !currentFact) return null;

  return <CinemaCornerCard fact={currentFact} />;
}
