import { Clapperboard } from "lucide-react";
import { useCinemaCorner } from "../../hooks/useCinemaCorner";
import { CINEMA_CATEGORIES } from "../../content/cinema/categories";
import type { CinemaFact } from "../../content/cinema/types";
import { toWesternDigits } from "../../lib/format";
import { PosterArt } from "./PosterArt";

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
      className="relative w-full overflow-hidden rounded-[24px] border border-white/10 bg-surface-1/95 shadow-[0_18px_60px_rgba(0,0,0,0.5)] ring-1 ring-black/40 backdrop-blur-xl"
    >
      {/* سطح رنگی متمایز از محتوای اصلی — کارت شناور، نه فوتر. */}
      <div
        aria-hidden
        className="pointer-events-none absolute inset-0 bg-[radial-gradient(120%_140%_at_100%_0%,rgba(16,185,129,0.14),transparent_45%),linear-gradient(135deg,rgba(255,255,255,0.04),transparent_45%)]"
      />
      <div
        key={fact.id}
        className="animate-cinema-fade relative flex min-w-0 items-center gap-2.5 p-2.5 sm:gap-3 sm:p-3"
      >
        <PosterArt fact={fact} />

        <div data-testid="cinema-content" className="flex min-w-0 flex-1 flex-col self-stretch">
          <div className="flex min-w-0 flex-wrap items-center gap-x-1 gap-y-0.5">
            <span className="inline-flex items-center gap-0.5 rounded-full border border-white/10 bg-white/5 px-1.5 py-0.5 text-[8.5px] font-medium text-ink-2">
              <Clapperboard className="size-2.5 text-accent-strong" />
              گوشهٔ سینما
            </span>
            <span
              className={`rounded-full border px-1.5 py-0.5 text-[8.5px] font-medium ${category.chipClass}`}
            >
              {category.label}
            </span>
          </div>

          <div className="mt-1 flex min-w-0 items-baseline gap-x-1.5">
            <h3
              className="line-clamp-1 min-w-0 break-words text-[13px] font-bold leading-5 text-ink-1 sm:text-[14px]"
              title={toWesternDigits(fact.title)}
            >
              {toWesternDigits(fact.title)}
            </h3>
            <span
              dir="ltr"
              className="min-w-0 max-w-full truncate text-[8.5px] text-ink-3"
              title={toWesternDigits(`${fact.originalTitle} (${fact.year})`)}
            >
              {toWesternDigits(fact.originalTitle)} · {fact.year}
            </span>
          </div>

          <p
            data-testid="cinema-fact-text"
            className="mt-0.5 line-clamp-2 break-words text-[12px] leading-5 text-ink-2 sm:text-[12.5px]"
          >
            {toWesternDigits(fact.fact)}
          </p>

          <div className="mt-auto flex min-w-0 items-center justify-between border-t border-white/8 pt-1 text-[8.5px] text-ink-3">
            <span
              className="min-w-0 truncate text-start opacity-80"
              title={toWesternDigits(`${fact.source.publication} — ${fact.source.title}`)}
            >
              منبع: {toWesternDigits(fact.source.publication)}
            </span>
            <span aria-hidden className="shrink-0 text-ink-3/70">
              {fact.kind === "movie" ? "فیلم" : "سریال"}
            </span>
          </div>
        </div>
      </div>
    </article>
  );
}

/**
 * کارت شناور و فشردهٔ گوشهٔ سینما — بالای محتوای اصلی و بیرون از جریان
 * اسکرول فهرست نتایج. چرخهٔ فکت‌ها مستقل از این کارت و در hook سراسری
 * مدیریت می‌شود. عرض کارت عمداً از max-w-4xl به max-w-2xl کاهش یافته تا
 * در پنجره‌های 1280×800 و 1024×680 هم مرکز، متعادل و غیرمسلط بماند.
 */
export function CinemaCorner() {
  const { currentFact, active } = useCinemaCorner();

  if (!active || !currentFact) return null;

  return (
    <section
      data-testid="cinema-dock"
      aria-label="بخش گوشهٔ سینما"
      className="pointer-events-none fixed inset-x-0 bottom-3 z-30 flex justify-center px-3 sm:bottom-4 sm:px-4"
    >
      <div className="pointer-events-auto w-full max-w-2xl">
        <CinemaCornerCard fact={currentFact} />
      </div>
    </section>
  );
}
