import { describe, expect, it } from "vitest";
import { outcomeBadge, outcomeDetail } from "./pipeline";

describe("pipeline outcome labels", () => {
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
});
