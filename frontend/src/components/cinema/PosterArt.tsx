import { useState } from "react";
import {
  Clapperboard,
  Eye,
  Hammer,
  Music,
  Sparkles,
  Trophy,
  Users,
  type LucideIcon,
} from "lucide-react";
import type { CinemaFact, CinemaFactCategory } from "../../content/cinema/types";

const CATEGORY_ICONS: Record<CinemaFactCategory, LucideIcon> = {
  behindTheScenes: Clapperboard,
  acting: Users,
  directing: Eye,
  visualEffects: Sparkles,
  music: Music,
  hiddenDetails: Eye,
  production: Hammer,
  awards: Trophy,
};

/** پالت‌های اصلی، آرام و هم‌سو با رابط تاریک برنامه. */
const POSTER_PALETTES = [
  ["#123044", "#07131d", "#0f766e"],
  ["#3b1d2a", "#160b10", "#9f1239"],
  ["#2b2413", "#141006", "#b45309"],
  ["#1e1b4b", "#0b0a1f", "#6d28d9"],
  ["#13302a", "#071411", "#059669"],
  ["#322013", "#160d07", "#c2410c"],
  ["#172a3a", "#081018", "#2563eb"],
  ["#302014", "#150e08", "#d97706"],
  ["#231a35", "#0d0914", "#9333ea"],
  ["#0f2d33", "#061316", "#0891b2"],
  ["#2b1b1b", "#150c0c", "#dc2626"],
  ["#1a2b1d", "#0a130c", "#16a34a"],
] as const;

function hashSeed(value: string): number {
  let hash = 2166136261;
  for (let index = 0; index < value.length; index += 1) {
    hash ^= value.charCodeAt(index);
    hash = Math.imul(hash, 16777619);
  }
  return hash >>> 0;
}

/**
 * پوستر محلی و اصیل: هیچ پوستر دارای حق نشر از منبع غیررسمی بسته‌بندی
 * نشده است. طرح جایگزین از شناسهٔ پایدار فکت رنگ می‌گیرد و عنوان و سال را
 * روی خود دارد؛ بنابراین حتی بدون تصویر هم کارت کامل و بدون آیکن شکسته است.
 */
export function PosterArt({ fact }: { fact: CinemaFact }) {
  const [imageFailed, setImageFailed] = useState(false);
  const palette = POSTER_PALETTES[hashSeed(fact.id) % POSTER_PALETTES.length];
  const Icon = CATEGORY_ICONS[fact.category];
  const showImage = Boolean(fact.poster && !imageFailed);
  const initial = Array.from(fact.title)[0] ?? "س";

  return (
    <div
      data-testid="cinema-poster"
      className="relative aspect-[2/3] w-[5.25rem] shrink-0 overflow-hidden rounded-lg border border-white/10 shadow-[0_8px_24px_rgba(0,0,0,0.35)] sm:w-24"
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
        <div
          className="relative flex size-full flex-col justify-between overflow-hidden p-2"
          style={{
            backgroundImage: `linear-gradient(150deg, ${palette[0]} 0%, ${palette[1]} 68%, ${palette[2]} 100%)`,
          }}
        >
          <span
            className="pointer-events-none absolute -bottom-2 -left-1 select-none text-[4.5rem] font-black leading-none text-white/10"
            aria-hidden
          >
            {initial}
          </span>
          <span
            className="pointer-events-none absolute inset-0 opacity-25"
            style={{
              backgroundImage:
                "repeating-linear-gradient(115deg, rgba(255,255,255,0.08) 0 1px, transparent 1px 7px)",
            }}
            aria-hidden
          />
          <span className="relative flex size-6 items-center justify-center rounded-md border border-white/15 bg-black/20 text-white/80">
            <Icon className="size-3.5" />
          </span>
          <span className="relative">
            <span className="line-clamp-3 break-words text-[8px] font-semibold leading-3 text-white/90">
              {fact.title}
            </span>
            <span
              dir="ltr"
              className="mt-1 block text-[7px] font-medium tracking-[0.08em] text-white/55"
            >
              {fact.year}
            </span>
          </span>
        </div>
      )}
    </div>
  );
}
