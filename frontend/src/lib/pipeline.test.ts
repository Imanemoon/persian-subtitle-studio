import { describe, expect, it } from "vitest";
import { outcomeBadge, outcomeDetail } from "./pipeline";

describe("pipeline outcome labels", () => {
  it("labels burned-in subtitles as non-editable and explains they are pixels", () => {
    expect(outcomeBadge({ kind: "hardsubbed" }).label).toBe(
      "زیرنویس در تصویر",
    );
    expect(outcomeDetail({ kind: "hardsubbed" })).toContain("پیکسل‌های تصویر");
  });

  it("keeps a skipped item as an attention state rather than a failure", () => {
    expect(outcomeBadge({ kind: "skipped", reason: "زیرنویس پیدا نشد" })).toEqual({
      tone: "warn",
      label: "انجام نشد",
    });
  });

  it("distinguishes an in-container SoftSub from a sidecar output", () => {
    expect(
      outcomeBadge({ kind: "softSubbed", videoPath: "C:\\Media\\Movie.mkv" }).label,
    ).toBe("زیرنویس داخل ویدیو");
    expect(
      outcomeBadge({ kind: "synced", outputPath: "C:\\Media\\Movie.fa.synced.srt" })
        .label,
    ).toBe("سینک شد");
    expect(
      outcomeDetail({ kind: "softSubbed", videoPath: "C:\\Media\\Movie.mkv" }),
    ).toContain("داخل Movie.mkv");
  });

  it("labels low-confidence automatic sync clearly instead of ambiguous video quality", () => {
    const outcome = {
      kind: "unchangedLowQuality" as const,
      reason: "اطمینان همگام‌سازی خودکار کم بود — آفست 36.110s",
    };
    expect(outcomeBadge(outcome)).toEqual({
      tone: "warn",
      label: "همگام‌سازی نامطمئن",
    });
    const detail = outcomeDetail(outcome);
    expect(detail).toContain("همگام‌سازی خودکار");
    expect(detail).toContain("زمان‌بندی زیرنویس تغییر نکرد");
    expect(detail).toContain("ویدیو دست‌نخورده");
    expect(detail).not.toContain("36.110");
  });
});
