import { CINEMA_MOVIE_FACTS } from "./movies";
import { CINEMA_SERIES_FACTS } from "./series";
import type { CinemaFact } from "./types";

/**
 * کتابخانهٔ کامل گوشهٔ سینما — ۱۰۰ فکت فیلم و سریال.
 * داده‌ها محلی و آفلاین هستند؛ هیچ وابستگی به شبکه یا پایگاه دادهٔ بیرونی ندارند.
 */
export const CINEMA_FACTS: CinemaFact[] = [
  ...CINEMA_MOVIE_FACTS,
  ...CINEMA_SERIES_FACTS,
];

export const CINEMA_FACTS_BY_ID: ReadonlyMap<string, CinemaFact> = new Map(
  CINEMA_FACTS.map((fact) => [fact.id, fact]),
);
