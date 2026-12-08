import { describe, expect, it, vi } from "vitest";
import { CINEMA_FACTS } from "./facts";
import {
  CINEMA_ROTATION_INTERVAL_MS,
  CINEMA_ROTATION_STORAGE_KEY,
  CINEMA_ROTATION_VERSION,
  emptyRotationState,
  loadRotationState,
  normalizeRotationState,
  pickNextCinemaFact,
  saveRotationState,
  totalRotatableFacts,
  type CinemaRotationState,
} from "./rotation";
import type { CinemaFact } from "./types";

function seededRandom(seed: number): () => number {
  let state = seed >>> 0;
  return () => {
    state = (Math.imul(state, 1_664_525) + 1_013_904_223) >>> 0;
    return state / 0x1_0000_0000;
  };
}

function playCycle(
  count: number,
  random: () => number,
  initial: CinemaRotationState = emptyRotationState(),
) {
  let state = initial;
  const picks = [];
  for (let index = 0; index < count; index += 1) {
    const pick = pickNextCinemaFact(state, CINEMA_FACTS, random);
    picks.push(pick);
    state = pick.state;
  }
  return { picks, state };
}

function memoryStorage(initial: string | null = null) {
  let value = initial;
  return {
    getItem: vi.fn(() => value),
    setItem: vi.fn((_key: string, next: string) => {
      value = next;
    }),
    read: () => value,
  };
}

function makeFact(
  id: string,
  overrides: Partial<CinemaFact> = {},
): CinemaFact {
  return {
    id,
    kind: "movie",
    title: `عنوان ${id}`,
    originalTitle: `Title ${id}`,
    year: 2000,
    category: "production",
    fact: `این یک فکت آزمایشی کوتاه برای سنجش چرخهٔ گوشهٔ سینما با شناسهٔ ${id} است.`,
    source: {
      publication: "Test",
      title: "Test source",
      url: "https://example.com/source",
    },
    ...overrides,
  };
}

describe("Cinema Corner rotation", () => {
  it("selects an initial fact from an empty cycle", () => {
    const pick = pickNextCinemaFact(
      emptyRotationState(),
      CINEMA_FACTS,
      seededRandom(7),
    );
    expect(CINEMA_FACTS.some((fact) => fact.id === pick.fact.id)).toBe(true);
    expect(pick.state.seenIds).toEqual([pick.fact.id]);
    expect(pick.state.lastShownId).toBe(pick.fact.id);
    expect(pick.cycleReset).toBe(false);
  });

  it("shows every fact at most once in a 100-fact cycle", () => {
    const { picks } = playCycle(100, seededRandom(11));
    const ids = picks.map((pick) => pick.fact.id);
    expect(new Set(ids).size).toBe(100);
    expect(ids).toHaveLength(100);
    expect(picks.every((pick) => pick.cycleReset === false)).toBe(true);
  });

  it("uses a shuffled order rather than the dataset order", () => {
    const first = playCycle(100, seededRandom(3)).picks.map(
      (pick) => pick.fact.id,
    );
    const second = playCycle(100, seededRandom(19)).picks.map(
      (pick) => pick.fact.id,
    );
    const datasetOrder = CINEMA_FACTS.map((fact) => fact.id);

    expect(first).not.toEqual(datasetOrder);
    expect(first).not.toEqual(second);
    expect(first[0]).not.toBe(second[0]);
  });

  it("starts a fresh cycle after all 100 facts and avoids the previous final fact", () => {
    const { picks, state } = playCycle(100, seededRandom(23));
    const lastFact = picks[picks.length - 1].fact;

    const next = pickNextCinemaFact(state, CINEMA_FACTS, seededRandom(29));
    expect(next.cycleReset).toBe(true);
    expect(next.state.seenIds).toEqual([next.fact.id]);
    expect(next.fact.id).not.toBe(lastFact.id);
  });

  it("never selects a spoiler-flagged fact in the default rotation", () => {
    const facts = [
      makeFact("safe-1"),
      makeFact("spoiler-1", { spoiler: true }),
      makeFact("safe-2"),
      makeFact("safe-3"),
    ];
    let state = emptyRotationState();
    const picks = [];
    for (let index = 0; index < 8; index += 1) {
      const pick = pickNextCinemaFact(state, facts, seededRandom(index + 1));
      picks.push(pick.fact.id);
      state = pick.state;
    }
    expect(picks).not.toContain("spoiler-1");
    expect(new Set(picks)).toEqual(new Set(["safe-1", "safe-2", "safe-3"]));
  });

  it("handles random values at the edges without selecting undefined", () => {
    const high = pickNextCinemaFact(emptyRotationState(), CINEMA_FACTS, () => 1);
    const low = pickNextCinemaFact(emptyRotationState(), CINEMA_FACTS, () => 0);
    const invalid = pickNextCinemaFact(
      emptyRotationState(),
      CINEMA_FACTS,
      () => Number.NaN,
    );
    expect(high.fact).toBeDefined();
    expect(low.fact).toBeDefined();
    expect(invalid.fact).toBeDefined();
  });

  it("normalizes unknown, duplicate, and stale IDs safely", () => {
    const state = normalizeRotationState(
      {
        seenIds: [
          CINEMA_FACTS[0].id,
          CINEMA_FACTS[0].id,
          "missing-id",
          CINEMA_FACTS[1].id,
        ],
        lastShownId: "missing-id",
      },
      CINEMA_FACTS,
    );
    expect(state.seenIds).toEqual([CINEMA_FACTS[0].id, CINEMA_FACTS[1].id]);
    expect(state.lastShownId).toBe(CINEMA_FACTS[1].id);
  });

  it("caps seen state at the number of rotatable facts", () => {
    const state = normalizeRotationState(
      {
        seenIds: [...CINEMA_FACTS.map((fact) => fact.id), CINEMA_FACTS[0].id],
        lastShownId: CINEMA_FACTS[0].id,
      },
      CINEMA_FACTS,
    );
    expect(state.seenIds).toHaveLength(100);
    expect(new Set(state.seenIds).size).toBe(100);
  });

  it("restores the exact minimal persisted state", () => {
    const storage = memoryStorage();
    const saved = {
      seenIds: [CINEMA_FACTS[0].id, CINEMA_FACTS[1].id, CINEMA_FACTS[2].id],
      lastShownId: CINEMA_FACTS[2].id,
    };
    saveRotationState(saved, storage);
    expect(storage.setItem).toHaveBeenCalledTimes(1);
    const raw = storage.read();
    expect(raw).not.toBeNull();
    const payload = JSON.parse(raw as string) as Record<string, unknown>;
    expect(Object.keys(payload).sort()).toEqual([
      "lastShownId",
      "seenIds",
      "version",
    ]);
    expect(payload.version).toBe(CINEMA_ROTATION_VERSION);
    expect(payload.seenIds).toEqual(saved.seenIds);
    expect(payload.lastShownId).toBe(saved.lastShownId);

    const restored = loadRotationState(CINEMA_FACTS, storage);
    expect(restored).toEqual(saved);
  });

  it("continues from the persisted cycle instead of repeating seen facts", () => {
    const storage = memoryStorage();
    const saved = {
      seenIds: CINEMA_FACTS.slice(0, 98).map((fact) => fact.id),
      lastShownId: CINEMA_FACTS[97].id,
    };
    saveRotationState(saved, storage);
    const restored = loadRotationState(CINEMA_FACTS, storage);
    expect(restored.seenIds).toHaveLength(98);

    const pick = pickNextCinemaFact(restored, CINEMA_FACTS, seededRandom(2));
    expect(restored.seenIds).not.toContain(pick.fact.id);
    expect(pick.state.seenIds).toHaveLength(99);
  });

  it("rejects malformed or outdated persisted data", () => {
    const cases = [
      "{not-json",
      JSON.stringify({ version: 0, seenIds: [CINEMA_FACTS[0].id], lastShownId: null }),
      JSON.stringify({ version: CINEMA_ROTATION_VERSION, seenIds: "bad" }),
      JSON.stringify({ version: CINEMA_ROTATION_VERSION, seenIds: [123, null] }),
      JSON.stringify({ version: CINEMA_ROTATION_VERSION, seenIds: ["missing"] }),
    ];
    for (const raw of cases) {
      const storage = memoryStorage(raw);
      expect(loadRotationState(CINEMA_FACTS, storage)).toEqual(
        emptyRotationState(),
      );
    }
  });

  it("survives unavailable or throwing storage", () => {
    expect(() => saveRotationState(emptyRotationState(), null)).not.toThrow();
    expect(loadRotationState(CINEMA_FACTS, null)).toEqual(emptyRotationState());

    const throwing = {
      getItem: vi.fn(() => {
        throw new Error("blocked");
      }),
      setItem: vi.fn(() => {
        throw new Error("blocked");
      }),
    };
    expect(loadRotationState(CINEMA_FACTS, throwing)).toEqual(
      emptyRotationState(),
    );
    expect(() => saveRotationState(emptyRotationState(), throwing)).not.toThrow();
  });

  it("saves under the versioned key and keeps the interval explicit", () => {
    const storage = memoryStorage();
    saveRotationState(emptyRotationState(), storage);
    expect(storage.setItem).toHaveBeenCalledWith(
      CINEMA_ROTATION_STORAGE_KEY,
      expect.any(String),
    );
    expect(CINEMA_ROTATION_INTERVAL_MS).toBe(120_000);
    expect(totalRotatableFacts(CINEMA_FACTS)).toBe(100);
  });
});
