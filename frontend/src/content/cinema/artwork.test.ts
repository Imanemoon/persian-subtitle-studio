import { describe, expect, it } from "vitest";
import { CINEMA_FACTS } from "./facts";
import {
  CINEMA_ARTWORK_MOTIFS,
  cinemaArtworkMappedIds,
  cinemaArtworkMotif,
} from "./artwork";

describe("Cinema Corner artwork directions", () => {
  it("maps every fact to exactly one local motif", () => {
    const mapped = cinemaArtworkMappedIds();
    expect(mapped).toHaveLength(CINEMA_FACTS.length);
    expect(new Set(mapped).size).toBe(CINEMA_FACTS.length);

    const factIds = new Set(CINEMA_FACTS.map((fact) => fact.id));
    for (const id of mapped) {
      expect(factIds.has(id), id).toBe(true);
      expect(CINEMA_ARTWORK_MOTIFS).toContain(cinemaArtworkMotif(id));
    }
  });

  it("does not silently reuse a single motif for the whole library", () => {
    const motifs = new Set(CINEMA_FACTS.map((fact) => cinemaArtworkMotif(fact.id)));
    expect(motifs.size).toBeGreaterThanOrEqual(10);
  });

  it("falls back safely for a fact added without artwork mapping", () => {
    expect(cinemaArtworkMotif("film-future-without-art")).toBe("frame");
  });
});
