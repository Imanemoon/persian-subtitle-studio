import { describe, expect, it } from "vitest";
import { CINEMA_FACTS } from "./facts";
import { CINEMA_CATEGORIES } from "./categories";
import type { CinemaFact } from "./types";

const CATEGORY_KEYS = new Set(Object.keys(CINEMA_CATEGORIES));

function normalizeFactText(value: string): string {
  return value
    .normalize("NFKC")
    .replace(/[\u200c\u200e\u200f]/g, "")
    .replace(/[يى]/g, "ی")
    .replace(/ك/g, "ک")
    .replace(/\s+/g, " ")
    .trim();
}

describe("Cinema Corner dataset", () => {
  it("contains exactly 100 facts", () => {
    expect(CINEMA_FACTS).toHaveLength(100);
  });

  it("has unique stable IDs and unique title/year pairs", () => {
    const ids = CINEMA_FACTS.map((fact) => fact.id);
    expect(new Set(ids).size).toBe(100);

    const titles = CINEMA_FACTS.map((fact) => `${fact.title}::${fact.year}`);
    expect(new Set(titles).size).toBe(100);
  });

  it("has all required fields with meaningful values", () => {
    for (const fact of CINEMA_FACTS) {
      expect(fact.id.trim().length, fact.id).toBeGreaterThan(0);
      expect(fact.title.trim().length, fact.id).toBeGreaterThan(0);
      expect(fact.originalTitle.trim().length, fact.id).toBeGreaterThan(0);
      expect(fact.fact.trim().length, fact.id).toBeGreaterThan(60);
      expect(fact.fact.length, fact.id).toBeLessThanOrEqual(300);
      expect(fact.year, fact.id).toBeGreaterThanOrEqual(1900);
      expect(fact.year, fact.id).toBeLessThanOrEqual(2030);
      expect(["movie", "series"], fact.id).toContain(fact.kind);
      expect(CATEGORY_KEYS.has(fact.category), fact.id).toBe(true);
    }
  });

  it("keeps a balanced mixture of movies and TV series", () => {
    const movies = CINEMA_FACTS.filter((fact) => fact.kind === "movie");
    const series = CINEMA_FACTS.filter((fact) => fact.kind === "series");
    expect(movies).toHaveLength(66);
    expect(series).toHaveLength(34);
  });

  it("has reliable source metadata for every fact", () => {
    for (const fact of CINEMA_FACTS) {
      expect(fact.source.publication.trim().length, fact.id).toBeGreaterThan(0);
      expect(fact.source.title.trim().length, fact.id).toBeGreaterThan(0);
      expect(fact.source.url, fact.id).toMatch(/^https?:\/\//);

      const parsed = new URL(fact.source.url);
      expect(parsed.hostname, fact.id).toContain(".");
    }
  });

  it("does not publish duplicate fact content", () => {
    const normalized = CINEMA_FACTS.map((fact) => normalizeFactText(fact.fact));
    expect(new Set(normalized).size).toBe(100);
  });

  it("keeps the default rotation spoiler-free", () => {
    const spoiled = CINEMA_FACTS.filter((fact) => fact.spoiler);
    expect(spoiled).toEqual([]);
  });

  it("only uses a poster asset when attribution and license are present", () => {
    const withPoster = CINEMA_FACTS.filter((fact) => fact.poster);
    for (const fact of withPoster) {
      expect(fact.poster?.alt.trim().length, fact.id).toBeGreaterThan(0);
      expect(fact.poster?.credit.trim().length, fact.id).toBeGreaterThan(0);
      expect(fact.poster?.license.trim().length, fact.id).toBeGreaterThan(0);
    }
  });

  it("stays within the category palette defined by the UI", () => {
    for (const fact of CINEMA_FACTS) {
      expect(CINEMA_CATEGORIES[fact.category].label.length).toBeGreaterThan(0);
    }
  });

  it("does not include long quoted passages that could be copyrighted", () => {
    for (const fact of CINEMA_FACTS) {
      const asciiQuotes = fact.fact.match(/["“”]/g) ?? [];
      expect(asciiQuotes.length, fact.id).toBeLessThanOrEqual(4);
    }
  });

  it("keeps a small, consistent set of fields on each record", () => {
    const allowed = new Set([
      "id",
      "kind",
      "title",
      "originalTitle",
      "year",
      "category",
      "fact",
      "source",
      "spoiler",
      "poster",
    ]);
    for (const fact of CINEMA_FACTS as CinemaFact[]) {
      for (const key of Object.keys(fact)) {
        expect(allowed.has(key), `${fact.id}:${key}`).toBe(true);
      }
    }
  });
});
