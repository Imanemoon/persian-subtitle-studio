import { describe, expect, it } from "vitest";
import type { PipelineItemSnapshot } from "../types/pipeline";
import {
  alignmentParts,
  appearanceOutputHint,
  appearanceTargetLabel,
  combineAlignment,
  DEFAULT_SUBTITLE_APPEARANCE,
  hasUsableSubtitle,
  isAppearanceEditableItem,
  isHardSubItem,
  isRecoverableMissingItem,
  normalizeSubtitleAppearance,
  previewBackgroundRgba,
  previewFontFamily,
  previewTextAlign,
  previewVerticalJustify,
  shouldShowGlobalRecovery,
} from "./appearance";

function item(
  path: string,
  patch: Partial<PipelineItemSnapshot> = {},
): PipelineItemSnapshot {
  return {
    videoPath: path,
    videoFileName: path.split("\\").pop()!,
    stage: "done",
    stageStatus: { kind: "done" },
    finalized: true,
    outcome: null,
    ...patch,
  };
}

function failed(path: string, videoPath = path) {
  return item(videoPath, {
    outcome: { kind: "failed", reason: "پیدا نشد" },
    recovery: { internetSearch: true, importSubtitle: true, message: "بازیابی" },
  });
}

describe("subtitle appearance helpers", () => {
  it("normalizes invalid or out-of-range settings safely", () => {
    const normalized = normalizeSubtitleAppearance({
      fontName: "bad,name",
      fontSize: 9999,
      primaryColor: "red",
      outlineColor: "#gggggg",
      outline: 99,
      shadow: -5,
      backgroundColor: "",
      backgroundOpacity: 999,
      alignment: 0,
      marginV: 9999,
    });
    expect(normalized).toEqual({
      ...DEFAULT_SUBTITLE_APPEARANCE,
      fontSize: 160,
      outline: 10,
      shadow: 0,
      outlineColor: DEFAULT_SUBTITLE_APPEARANCE.outlineColor,
      backgroundOpacity: 100,
      alignment: 1,
      marginV: 400,
    });
    expect(normalizeSubtitleAppearance(null)).toEqual(DEFAULT_SUBTITLE_APPEARANCE);
    expect(
      normalizeSubtitleAppearance({ primaryColor: "#aBcDeF" }).primaryColor,
    ).toBe("#ABCDEF");
  });

  it("builds preview styles from font, color, opacity, and alignment", () => {
    expect(previewFontFamily("Vazirmatn")).toContain('"Vazirmatn"');
    expect(previewFontFamily("")).toContain("Tahoma");
    expect(previewFontFamily("bad\";color:red")).not.toContain(";");
    expect(previewBackgroundRgba("#FF0000", 50)).toBe("rgba(255, 0, 0, 0.5)");
    expect(previewTextAlign(1)).toBe("left");
    expect(previewTextAlign(2)).toBe("center");
    expect(previewTextAlign(3)).toBe("right");
    expect(previewVerticalJustify(2)).toBe("flex-end");
    expect(previewVerticalJustify(5)).toBe("center");
    expect(previewVerticalJustify(8)).toBe("flex-start");
    expect(alignmentParts(7)).toEqual({ horizontal: "left", vertical: "top" });
    expect(combineAlignment("right", "middle")).toBe(6);
    expect(combineAlignment("center", "bottom")).toBe(2);
    expect(combineAlignment("left", "top")).toBe(7);
  });

  it("classifies usable, styleable, hard-sub, and recoverable outcomes", () => {
    expect(hasUsableSubtitle(item("a.mkv", { outcome: { kind: "synced", outputPath: "a.srt" } }))).toBe(true);
    expect(hasUsableSubtitle(item("b.mkv", { outcome: { kind: "softSubbed", videoPath: "b.mkv" } }))).toBe(true);
    expect(hasUsableSubtitle(item("c.mkv", { outcome: { kind: "alreadySynced" } }))).toBe(true);
    expect(hasUsableSubtitle(item("d.mkv", { outcome: { kind: "subtitleImported", outputPath: "d.srt" } }))).toBe(true);
    expect(hasUsableSubtitle(item("e.mkv", { outcome: { kind: "hardsubbed" } }))).toBe(false);
    expect(isHardSubItem(item("e.mkv", { outcome: { kind: "hardsubbed" } }))).toBe(true);
    expect(isAppearanceEditableItem(item("e.mkv", { outcome: { kind: "hardsubbed" } }))).toBe(false);
    expect(isRecoverableMissingItem(failed("f.mkv"))).toBe(true);
    expect(isRecoverableMissingItem(item("g.mkv", { outcome: { kind: "failed", reason: "x" } }))).toBe(false);
  });

  it("shows global recovery only when every video is missing with recovery actions", () => {
    const allMissing = [failed("a.mkv"), failed("b.mkv")];
    expect(shouldShowGlobalRecovery(allMissing)).toBe(true);
    const partial = [
      item("a.mkv", { outcome: { kind: "synced", outputPath: "a.srt" } }),
      failed("b.mkv"),
    ];
    expect(shouldShowGlobalRecovery(partial)).toBe(false);
    const allHardsub = [
      item("a.mkv", { outcome: { kind: "hardsubbed" } }),
      item("b.mkv", { outcome: { kind: "hardsubbed" } }),
    ];
    expect(shouldShowGlobalRecovery(allHardsub)).toBe(false);
    expect(shouldShowGlobalRecovery([])).toBe(false);
  });

  it("explains compatible output paths per result kind", () => {
    expect(
      appearanceOutputHint(
        item("Show.S01E01.mkv", {
          outcome: { kind: "softSubbed", videoPath: "Show.S01E01.mkv" },
        }),
      ),
    ).toContain("MKV");
    expect(
      appearanceOutputHint(
        item("Show.S01E01.mp4", {
          outcome: { kind: "softSubbed", videoPath: "Show.S01E01.mp4" },
        }),
      ),
    ).toContain("MP4");
    expect(
      appearanceOutputHint(
        item("Show.S01E01.mkv", {
          outcome: { kind: "synced", outputPath: "Show.S01E01.srt" },
        }),
      ),
    ).toContain("ASS");
    expect(
      appearanceTargetLabel(
        item("Show.S01E01.mkv", {
          outcome: { kind: "synced", outputPath: "Show.S01E01.srt" },
        }),
      ),
    ).toContain("Show.S01E01.mkv");
  });
});
