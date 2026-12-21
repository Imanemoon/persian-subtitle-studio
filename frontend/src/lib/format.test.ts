import { describe, expect, it } from "vitest";
import {
  formatBytes,
  formatDuration,
  formatNumber,
  formatTimestamp,
  toWesternDigits,
} from "./format";

describe("western digit policy", () => {
  it("converts Persian and Arabic-Indic digits without touching other text", () => {
    expect(toWesternDigits("۱۲۳۴۵۶۷۸۹۰")).toBe("1234567890");
    expect(toWesternDigits("٠١٢٣٤٥٦٧٨٩")).toBe("0123456789");
    expect(toWesternDigits("قسمت ۳ — S01E02")).toBe("قسمت 3 — S01E02");
    expect(toWesternDigits("C:\\Media\\Show 2\\E01.mkv")).toBe(
      "C:\\Media\\Show 2\\E01.mkv",
    );
  });

  it("formats numbers with Latin digits while keeping Persian UI labels", () => {
    expect(formatNumber(0)).toBe("0");
    expect(formatNumber(1234)).toBe("1,234");
    expect(formatNumber(12.5)).toBe("12.5");
    const formatted = formatNumber(130);
    expect(formatted).toMatch(/^[0-9,]+$/);
    expect(formatted).not.toMatch(/[۰-۹٠-٩]/);
  });

  it("keeps byte/duration/timestamp formatting free of Persian digits", () => {
    for (const text of [
      formatBytes(0),
      formatBytes(1536),
      formatDuration(500),
      formatDuration(125_000),
      formatTimestamp(Date.now()),
    ]) {
      expect(text).not.toMatch(/[۰-۹٠-٩]/);
    }
  });

  it("formats human-readable final durations without redundant zero seconds", () => {
    expect(formatDuration(45_000)).toBe("45 ثانیه");
    expect(formatDuration(120_000)).toBe("2 دقیقه");
    expect(formatDuration(135_000)).toBe("2 دقیقه و 15 ثانیه");
    expect(formatDuration(125_000)).toBe("2 دقیقه و 5 ثانیه");
    expect(formatDuration(0)).toBe("0 میلی‌ثانیه");
    expect(formatDuration(-10)).toBe("0 میلی‌ثانیه");
    expect(formatDuration(Number.NaN)).toBe("0 میلی‌ثانیه");
  });
});
