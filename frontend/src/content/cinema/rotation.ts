import type { CinemaFact } from "./types";

export const CINEMA_ROTATION_VERSION = 1;
export const CINEMA_ROTATION_INTERVAL_MS = 2 * 60 * 1000;
export const CINEMA_ROTATION_STORAGE_KEY = "subsync-studio:cinema-corner:v1";

/** حداقل وضعیت لازم برای ادامهٔ چرخه — بدون ذخیرهٔ متن یا ترتیب کامل. */
export interface CinemaRotationState {
  seenIds: string[];
  lastShownId: string | null;
}

interface PersistedRotationState {
  version: number;
  seenIds: string[];
  lastShownId: string | null;
}

export interface CinemaRotationPick {
  fact: CinemaFact;
  state: CinemaRotationState;
  /** true یعنی چرخهٔ قبلی کامل شده و این نخستین فکت چرخهٔ تازه است. */
  cycleReset: boolean;
}

type StorageLike = Pick<Storage, "getItem" | "setItem">;

export function emptyRotationState(): CinemaRotationState {
  return { seenIds: [], lastShownId: null };
}

/** فکت‌های قابل نمایش در چرخهٔ پیش‌فرض؛ اسپویل‌دارها کنار گذاشته می‌شوند. */
export function rotatableFacts(
  facts: ReadonlyArray<CinemaFact>,
): ReadonlyArray<CinemaFact> {
  return facts.filter((fact) => !fact.spoiler);
}

function eligibleIdSet(facts: ReadonlyArray<CinemaFact>): Set<string> {
  return new Set(rotatableFacts(facts).map((fact) => fact.id));
}

/**
 * پاک‌سازی وضعیت ذخیره‌شده: شناسه‌های ناشناخته، تکراری و قدیمی حذف می‌شوند.
 * هیچ خطایی به رابط کاربری نمی‌رسد؛ بدترین حالت، شروع امن از چرخهٔ تازه است.
 */
export function normalizeRotationState(
  state: CinemaRotationState,
  facts: ReadonlyArray<CinemaFact>,
): CinemaRotationState {
  const validIds = eligibleIdSet(facts);
  const seenIds: string[] = [];
  const seen = new Set<string>();
  for (const id of state.seenIds) {
    if (typeof id !== "string" || !validIds.has(id) || seen.has(id)) continue;
    seen.add(id);
    seenIds.push(id);
    if (seenIds.length >= validIds.size) break;
  }
  const lastShownId =
    typeof state.lastShownId === "string" && validIds.has(state.lastShownId)
      ? state.lastShownId
      : (seenIds[seenIds.length - 1] ?? null);
  return { seenIds, lastShownId };
}

/**
 * انتخاب یک فکت تازه از میان unseenها.
 *
 * ترتیب، تصادفی است و هر فکت در یک چرخه حداکثر یک‌بار می‌آید. پس از کامل
 * شدن ۱۰۰ فکت، چرخهٔ تازه شروع می‌شود و فکت آخر چرخهٔ قبل دوباره انتخاب
 * نمی‌شود (وقتی بیش از یک گزینه وجود دارد).
 */
export function pickNextCinemaFact(
  state: CinemaRotationState,
  facts: ReadonlyArray<CinemaFact>,
  random: () => number = Math.random,
): CinemaRotationPick {
  const eligible = rotatableFacts(facts);
  if (eligible.length === 0) {
    throw new Error("Cinema Corner needs at least one non-spoiler fact");
  }

  const normalized = normalizeRotationState(state, facts);
  const seen = new Set(normalized.seenIds);
  let pool = eligible.filter((fact) => !seen.has(fact.id));
  let nextSeen = normalized.seenIds;
  let cycleReset = false;

  if (pool.length === 0) {
    cycleReset = true;
    nextSeen = [];
    pool = [...eligible];
    if (pool.length > 1 && normalized.lastShownId !== null) {
      const withoutLast = pool.filter(
        (fact) => fact.id !== normalized.lastShownId,
      );
      if (withoutLast.length > 0) pool = withoutLast;
    }
  }

  const sampled = random();
  const roll = Number.isFinite(sampled) ? sampled : 0;
  const safeRoll = Math.min(0.999999, Math.max(0, roll));
  const index = Math.floor(safeRoll * pool.length);
  const fact = pool[index] ?? pool[pool.length - 1];

  return {
    fact,
    state: {
      seenIds: [...nextSeen, fact.id],
      lastShownId: fact.id,
    },
    cycleReset,
  };
}

function defaultStorage(): StorageLike | null {
  if (typeof window === "undefined") return null;
  try {
    return window.localStorage;
  } catch {
    return null;
  }
}

/** بارگذاری امن وضعیت؛ JSON خراب یا نسخهٔ ناشناخته به چرخهٔ تازه تبدیل می‌شود. */
export function loadRotationState(
  facts: ReadonlyArray<CinemaFact>,
  storage: StorageLike | null = defaultStorage(),
): CinemaRotationState {
  if (!storage) return emptyRotationState();
  let raw: string | null = null;
  try {
    raw = storage.getItem(CINEMA_ROTATION_STORAGE_KEY);
  } catch {
    return emptyRotationState();
  }
  if (!raw) return emptyRotationState();

  try {
    const parsed = JSON.parse(raw) as Partial<PersistedRotationState> | null;
    if (
      !parsed ||
      parsed.version !== CINEMA_ROTATION_VERSION ||
      !Array.isArray(parsed.seenIds)
    ) {
      return emptyRotationState();
    }
    return normalizeRotationState(
      {
        seenIds: parsed.seenIds.filter(
          (id): id is string => typeof id === "string",
        ),
        lastShownId:
          typeof parsed.lastShownId === "string" ? parsed.lastShownId : null,
      },
      facts,
    );
  } catch {
    return emptyRotationState();
  }
}

/** ذخیرهٔ کمینهٔ وضعیت؛ خطای حافظه هرگز چرخهٔ جاری را متوقف نمی‌کند. */
export function saveRotationState(
  state: CinemaRotationState,
  storage: StorageLike | null = defaultStorage(),
): void {
  if (!storage) return;
  const payload: PersistedRotationState = {
    version: CINEMA_ROTATION_VERSION,
    seenIds: state.seenIds,
    lastShownId: state.lastShownId,
  };
  try {
    storage.setItem(CINEMA_ROTATION_STORAGE_KEY, JSON.stringify(payload));
  } catch {
    // حافظهٔ محلی در دسترس نیست؛ فقط همین نشست ادامه پیدا می‌کند.
  }
}

/** اندازهٔ داخلی چرخه — رابط کاربری این عدد را نمایش نمی‌دهد. */
export function totalRotatableFacts(facts: ReadonlyArray<CinemaFact>): number {
  return rotatableFacts(facts).length;
}
