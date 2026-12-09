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
      className="relative w-full overflow-hidden rounded-lg border border-line/60 bg-surface-1/55"
    >
      <div
        key={fact.id}
        className="animate-cinema-fade flex min-w-0 items-stretch gap-3 p-3"
      >
        <PosterArt fact={fact} />

        <div data-testid="cinema-content" className="flex min-w-0 flex-1 flex-col">
          <div className="flex flex-wrap items-center gap-x-1.5 gap-y-1">
            <span className="inline-flex items-center gap-1 rounded border border-line/70 bg-surface-2/45 px-1.5 py-0.5 text-[9px] font-medium text-ink-2">
              <Clapperboard className="size-2.5 text-ink-3" />
              گوشهٔ سینما
            </span>
            <span
              className={`rounded border px-1.5 py-0.5 text-[9px] font-medium ${category.chipClass}`}
            >
              {category.label}
            </span>
          </div>

          <div className="mt-1.5 flex min-w-0 flex-wrap items-baseline gap-x-2 gap-y-0.5">
            <h3
              className="line-clamp-2 min-w-0 break-words text-[13px] font-bold leading-5 text-ink-1"
              title={fact.title}
            >
              {fact.title}
            </h3>
            <span
              dir="ltr"
              className="min-w-0 max-w-full truncate text-[9px] text-ink-3"
              title={`${fact.originalTitle} (${fact.year})`}
            >
              {fact.originalTitle} · {toPersianDigits(String(fact.year))}
            </span>
          </div>

          <p
            data-testid="cinema-fact-text"
            className="mt-1 break-words text-[11.5px] leading-5 text-ink-2 sm:text-[12.5px] sm:leading-6"
          >
            {fact.fact}
          </p>

          <div className="mt-auto flex min-w-0 items-center justify-end border-t border-line/45 pt-1.5 text-[9.5px] text-ink-3">
            <span
              className="min-w-0 max-w-full truncate text-end opacity-75"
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

/**
 * بخش پایینی و مستقل گوشهٔ سینما — بیرون از ناحیهٔ اسکرول پردازش.
 *
 * این wrapper فقط برای چیدمان است: هیچ پس‌زمینه، border یا قاب اضافی ندارد؛
 * قاب و پس‌زمینهٔ خود کارت داخل CinemaCornerCard حفظ می‌شود. تا پایان نمای
 * تسک (شامل خلاصهٔ پایان) رندر می‌شود تا حذف ناگهانی باعث پرش layout نشود.
 */
export function CinemaCorner() {
  const { currentFact, active } = useCinemaCorner();

  if (!active || !currentFact) return null;

  return (
    <section
      data-testid="cinema-dock"
      aria-label="بخش گوشهٔ سینما"
      className="shrink-0 px-4 py-3 sm:px-6"
    >
      <div className="mx-auto w-full max-w-4xl">
        <CinemaCornerCard fact={currentFact} />
      </div>
    </section>
  );
}
