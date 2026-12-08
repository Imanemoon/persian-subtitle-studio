import { useState } from "react";
import type { CinemaFact } from "../../content/cinema/types";
import { cinemaArtworkMotif } from "../../content/cinema/artwork";
import { CinemaKeyArt } from "./CinemaKeyArt";

/**
 * پوستر کارت.
 *
 * اگر دارایی دارای مجوز/اعتبار در `fact.poster` باشد همان نمایش داده می‌شود.
 * در غیر این صورت، به‌جای گرادیان عمومی، «کی‌آرت» برداری محلی و مخصوص همان
 * فکت رندر می‌شود؛ نه پوستر رسمی، بلکه اثری اصیل و هم‌سو با درون‌مایهٔ اثر.
 * هر خطای تصویر هم به همین اثر برمی‌گردد تا آیکن شکسته دیده نشود.
 */
export function PosterArt({ fact }: { fact: CinemaFact }) {
  const [imageFailed, setImageFailed] = useState(false);
  const showImage = Boolean(fact.poster && !imageFailed);
  const motif = cinemaArtworkMotif(fact.id);

  return (
    <div
      data-testid="cinema-poster"
      data-artwork-motif={motif}
      className="relative aspect-[2/3] w-[4.75rem] shrink-0 self-start overflow-hidden rounded-md border border-white/10 bg-surface-2 shadow-[0_4px_14px_rgba(0,0,0,0.22)] sm:w-[5.25rem]"
      aria-hidden={showImage ? undefined : true}
    >
      {showImage && fact.poster ? (
        <img
          src={fact.poster.src}
          alt={fact.poster.alt}
          className="size-full object-cover"
          loading="lazy"
          decoding="async"
          onError={() => setImageFailed(true)}
        />
      ) : (
        <CinemaKeyArt fact={fact} motif={motif} />
      )}
    </div>
  );
}
