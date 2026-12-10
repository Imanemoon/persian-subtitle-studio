import { useEffect, useState } from "react";
import { Clapperboard, X } from "lucide-react";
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
export function CinemaCornerCard({
  fact,
  onClose,
}: CinemaCornerCardProps & { onClose?: () => void }) {
  const category = CINEMA_CATEGORIES[fact.category];

  return (
    <article
      dir="rtl"
      data-testid="cinema-corner"
      aria-label="گوشهٔ سینما — فکت سینمایی"
      className="relative w-full overflow-hidden rounded-[28px] border border-white/10 bg-surface-1/95 shadow-[0_24px_80px_rgba(0,0,0,0.55)] ring-1 ring-black/40 backdrop-blur-xl"
    >
      {/* سطح رنگی متمایز از محتوای اصلی — کارت شناور، نه فوتر. */}
      <div
        aria-hidden
        className="pointer-events-none absolute inset-0 bg-[radial-gradient(120%_140%_at_100%_0%,rgba(16,185,129,0.14),transparent_45%),linear-gradient(135deg,rgba(255,255,255,0.04),transparent_45%)]"
      />
      {onClose && (
        <button
          type="button"
          onClick={onClose}
          aria-label="بستن گوشهٔ سینما"
          title="بستن کارت گوشهٔ سینما"
          className="absolute end-3 top-3 z-10 flex size-7 items-center justify-center rounded-full border border-white/10 bg-black/25 text-ink-3 transition-colors hover:bg-black/40 hover:text-ink-1"
        >
          <X className="size-3.5" />
        </button>
      )}
      <div
        key={fact.id}
        className="animate-cinema-fade relative flex min-w-0 items-stretch gap-3.5 p-4 pe-10 sm:gap-5 sm:p-5 sm:pe-12"
      >
        <PosterArt fact={fact} />

        <div data-testid="cinema-content" className="flex min-w-0 flex-1 flex-col">
          <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
            <span className="inline-flex items-center gap-1 rounded-full border border-white/10 bg-white/5 px-2 py-0.5 text-[10px] font-medium text-ink-2">
              <Clapperboard className="size-3 text-accent-strong" />
              گوشهٔ سینما
            </span>
            <span
              className={`rounded-full border px-2 py-0.5 text-[10px] font-medium ${category.chipClass}`}
            >
              {category.label}
            </span>
          </div>

          <div className="mt-2 flex min-w-0 flex-wrap items-baseline gap-x-2.5 gap-y-0.5">
            <h3
              className="line-clamp-2 min-w-0 break-words text-base font-bold leading-6 text-ink-1 sm:text-lg"
              title={toWesternDigits(fact.title)}
            >
              {toWesternDigits(fact.title)}
            </h3>
            <span
              dir="ltr"
              className="min-w-0 max-w-full truncate text-[10px] text-ink-3"
              title={toWesternDigits(`${fact.originalTitle} (${fact.year})`)}
            >
              {toWesternDigits(fact.originalTitle)} · {fact.year}
            </span>
          </div>

          <p
            data-testid="cinema-fact-text"
            className="mt-1.5 line-clamp-4 break-words text-[12.5px] leading-6 text-ink-2 sm:text-[13.5px] sm:leading-7"
          >
            {toWesternDigits(fact.fact)}
          </p>

          <div className="mt-auto flex min-w-0 items-center justify-end border-t border-white/8 pt-2 text-[10px] text-ink-3">
            <span
              className="min-w-0 max-w-full truncate text-end opacity-80"
              title={toWesternDigits(`${fact.source.publication} — ${fact.source.title}`)}
            >
              منبع: {toWesternDigits(fact.source.publication)}
            </span>
          </div>
        </div>
      </div>
    </article>
  );
}

/**
 * کارت شناور و مستقل گوشهٔ سینما — بالای محتوای اصلی و بیرون از جریان
 * اسکرول فهرست نتایج. با دکمهٔ بستن، تا فکت بعدی کنار می‌رود و هرگز به
 * کنترل‌های اصلی صفحه نمی‌چسبد.
 */
export function CinemaCorner() {
  const { currentFact, active } = useCinemaCorner();
  const [dismissedId, setDismissedId] = useState<string | null>(null);

  useEffect(() => {
    setDismissedId(null);
  }, [currentFact?.id]);

  if (!active || !currentFact || dismissedId === currentFact.id) return null;

  return (
    <section
      data-testid="cinema-dock"
      aria-label="بخش گوشهٔ سینما"
      className="pointer-events-none fixed inset-x-0 bottom-4 z-30 flex justify-center px-4"
    >
      <div className="pointer-events-auto w-full max-w-5xl">
        <CinemaCornerCard
          fact={currentFact}
          onClose={() => setDismissedId(currentFact.id)}
        />
      </div>
    </section>
  );
}
