import type { CinemaFactCategory } from "./types";

export interface CinemaCategoryMeta {
  label: string;
  /** رنگ‌های محدود و آرام، هم‌سو با پالت برنامه. */
  chipClass: string;
}

export const CINEMA_CATEGORIES: Record<CinemaFactCategory, CinemaCategoryMeta> = {
  behindTheScenes: {
    label: "پشت صحنه",
    chipClass: "border-sky-400/20 bg-sky-400/8 text-sky-300",
  },
  acting: {
    label: "بازیگری",
    chipClass: "border-rose-400/20 bg-rose-400/8 text-rose-300",
  },
  directing: {
    label: "کارگردانی",
    chipClass: "border-amber-400/20 bg-amber-400/8 text-amber-300",
  },
  visualEffects: {
    label: "جلوه‌های ویژه",
    chipClass: "border-violet-400/20 bg-violet-400/8 text-violet-300",
  },
  music: {
    label: "موسیقی",
    chipClass: "border-fuchsia-400/20 bg-fuchsia-400/8 text-fuchsia-300",
  },
  hiddenDetails: {
    label: "جزئیات مخفی",
    chipClass: "border-teal-400/20 bg-teal-400/8 text-teal-300",
  },
  production: {
    label: "داستان تولید",
    chipClass: "border-orange-400/20 bg-orange-400/8 text-orange-300",
  },
  awards: {
    label: "رکوردها و جوایز",
    chipClass: "border-yellow-400/20 bg-yellow-400/8 text-yellow-300",
  },
};
