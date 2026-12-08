/**
 * جهت هنری پوسترهای جایگزین «گوشهٔ سینما».
 *
 * هیچ پوستر رسمی/دارای حق نشر در برنامه بسته‌بندی نشده است. برای هر فکت یک
 * «موتیف» اصلی انتخاب می‌شود تا طرح، به‌جای گرادیان عمومی، با درون‌مایهٔ همان
 * فیلم/سریال هم‌سو باشد (مثلاً اقیانوس برای تایتانیک، شهر برای بتمن، فضا برای
 * ۲۰۰۱). این نگاشت فقط برای هنر محلی است و هیچ داده‌ای به شبکه نمی‌فرستد.
 */
export type CinemaArtworkMotif =
  | "frame"
  | "spotlight"
  | "city"
  | "orbit"
  | "horizon"
  | "ocean"
  | "forest"
  | "crown"
  | "keyhole"
  | "desert"
  | "ruins"
  | "clock"
  | "relic"
  | "chess"
  | "sky";

const IDS_BY_MOTIF: Record<CinemaArtworkMotif, readonly string[]> = {
  frame: ["film-citizen-kane-1941"],
  spotlight: [
    "film-casablanca-1942",
    "film-singin-in-the-rain-1952",
    "film-toy-story-1995",
    "film-birdman-2014",
    "film-la-la-land-2016",
    "film-rrr-2022",
    "film-barbie-2023",
    "tv-ted-lasso-2020",
    "tv-bear-2022",
  ],
  city: [
    "film-metropolis-1927",
    "film-french-connection-1971",
    "film-blade-runner-1982",
    "film-die-hard-1988",
    "film-goodfellas-1990",
    "film-terminator-2-1991",
    "film-matrix-1999",
    "film-dark-knight-2008",
    "film-inception-2010",
    "film-roma-2018",
    "film-spider-verse-2018",
    "film-batman-2022",
    "tv-seinfeld-1989",
    "tv-simpsons-1989",
    "tv-friends-1994",
    "tv-wire-2002",
    "tv-office-2005",
    "tv-mad-men-2007",
    "tv-peaky-blinders-2013",
    "tv-stranger-things-2016",
    "tv-succession-2018",
    "tv-arcane-2021",
    "tv-severance-2022",
  ],
  orbit: [
    "film-2001-1968",
    "film-star-wars-1977",
    "film-alien-1979",
    "film-wall-e-2008",
    "film-gravity-2013",
    "film-interstellar-2014",
    "film-everything-everywhere-2022",
    "tv-star-trek-1966",
    "tv-mandalorian-2019",
    "tv-andor-2022",
  ],
  horizon: ["film-gold-rush-1925", "film-forrest-gump-1994"],
  ocean: [
    "film-jaws-1975",
    "film-titanic-1997",
    "film-master-2012",
    "film-moonlight-2016",
    "tv-lost-2004",
  ],
  forest: [
    "film-nosferatu-1922",
    "film-jurassic-park-1993",
    "film-fargo-1996",
    "film-spirited-away-2001",
    "film-avatar-2009",
    "film-hateful-eight-2015",
    "film-revenant-2015",
    "film-anatomy-of-a-fall-2023",
    "tv-twin-peaks-1990",
    "tv-true-detective-2014",
  ],
  crown: [
    "film-godfather-1972",
    "film-lion-king-1994",
    "tv-sopranos-1999",
    "tv-game-of-thrones-2011",
    "tv-crown-2016",
    "tv-shogun-2024",
  ],
  keyhole: [
    "film-rear-window-1954",
    "film-psycho-1960",
    "film-exorcist-1973",
    "film-shining-1980",
    "film-get-out-2017",
    "film-parasite-2019",
  ],
  desert: [
    "film-no-country-2007",
    "film-mad-max-fury-road-2015",
    "film-dune-part-two-2024",
    "tv-breaking-bad-2008",
    "tv-better-call-saul-2015",
    "tv-fallout-2024",
  ],
  ruins: [
    "film-apocalypse-now-1979",
    "film-schindlers-list-1993",
    "film-1917-2019",
    "film-oppenheimer-2023",
    "film-zone-of-interest-2023",
    "tv-mash-1972",
    "tv-chernobyl-2019",
    "tv-last-of-us-2023",
  ],
  clock: [
    "film-back-to-the-future-1985",
    "film-eternal-sunshine-2004",
    "tv-doctor-who-2005",
    "tv-dark-2017",
  ],
  relic: [
    "film-raiders-1981",
    "film-lotr-fellowship-2001",
    "film-grand-budapest-2014",
  ],
  chess: ["tv-queens-gambit-2020", "tv-squid-game-2021"],
  sky: [
    "film-close-encounters-1977",
    "film-et-1982",
    "film-arrival-2016",
    "film-top-gun-maverick-2022",
    "tv-x-files-1993",
  ],
};

const MOTIF_BY_ID = new Map<string, CinemaArtworkMotif>();
for (const [motif, ids] of Object.entries(IDS_BY_MOTIF) as Array<
  [CinemaArtworkMotif, readonly string[]]
>) {
  for (const id of ids) MOTIF_BY_ID.set(id, motif);
}

export const CINEMA_ARTWORK_MOTIFS = Object.keys(
  IDS_BY_MOTIF,
) as CinemaArtworkMotif[];

/** همهٔ شناسه‌های دارای جهت هنری — تست محتوا از این برای پوشش کامل استفاده می‌کند. */
export function cinemaArtworkMotif(id: string): CinemaArtworkMotif {
  return MOTIF_BY_ID.get(id) ?? "frame";
}

export function cinemaArtworkMappedIds(): string[] {
  return [...MOTIF_BY_ID.keys()];
}
