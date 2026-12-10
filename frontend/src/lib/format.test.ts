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
});
