import { describe, expect, it } from "vitest";
import { friendlyStageLabel } from "./pipeline";
import {
  isHardsubEligible,
  isHardsubbedItem,
  isPlayableItem,
  isRedoEligible,
  isRetryEligible,
  itemProcessingState,
  recoveryActions,
} from "./processing";
import type { PipelineItemSnapshot } from "../types/pipeline";

function item(
  patch: Partial<PipelineItemSnapshot> = {},
): PipelineItemSnapshot {
  return {
    videoPath: "C:\\Media\\Episode.mkv",
    videoFileName: "Episode.mkv",
    stage: "syncing",
    stageStatus: { kind: "inProgress" },
    finalized: true,
    outcome: null,
    ...patch,
  };
}

describe("itemProcessingState", () => {
  it("uses human labels for outcomes", () => {
    expect(itemProcessingState(item({ outcome: { kind: "synced", outputPath: "x.mkv" } }))).toEqual({
      label: "آماده",
      tone: "success",
    });
    expect(
      itemProcessingState(
        item({
          stage: "syncing",
          finalized: false,
          outcome: { kind: "synced", outputPath: "x.mkv" },
        }),
      ),
    ).toEqual({ label: "در حال نهایی‌سازی", tone: "info" });
    expect(itemProcessingState(item({ outcome: { kind: "needsApiKey" } }))).toEqual({
      label: "نیازمند اقدام",
      tone: "warn",
    });
    expect(
      itemProcessingState(
        item({ outcome: { kind: "needsReview", reason: "نتیجه مبهم بود" } }),
      ),
    ).toEqual({ label: "نیازمند اقدام", tone: "warn" });
    expect(
      itemProcessingState(item({ outcome: { kind: "skipped", reason: "زیرنویس نبود" } })),
    ).toEqual({ label: "نیازمند اقدام", tone: "warn" });
    expect(
      itemProcessingState(item({ outcome: { kind: "failed", reason: "خطا" } })),
    ).toEqual({ label: "ناموفق", tone: "danger" });
    expect(itemProcessingState(item({ outcome: { kind: "hardsubbed" } }))).toEqual({
      label: "آماده",
      tone: "success",
    });
  });

  it("never exposes internal pipeline stages", () => {
    expect(itemProcessingState(item({ stageStatus: { kind: "inProgress" } }))).toEqual({
      label: "در حال پردازش",
      tone: "info",
    });
    expect(itemProcessingState(item({ stageStatus: { kind: "failed", reason: "x" } }))).toEqual({
      label: "متوقف شد",
      tone: "danger",
    });
    expect(itemProcessingState(item({ stageStatus: { kind: "skipped", reason: "x" } }))).toEqual({
      label: "در حال ادامه",
      tone: "neutral",
    });
    expect(friendlyStageLabel("downloading")).toBe("بررسی زیرنویس‌ها");
    expect(friendlyStageLabel("providerSearch")).toBe("بررسی زیرنویس‌ها");
    expect(friendlyStageLabel("syncing")).toBe("هم‌زمان‌سازی");
  });
});

describe("recoveryActions", () => {
  it("returns nothing when backend has not marked recovery", () => {
    expect(recoveryActions(undefined)).toEqual([]);
    expect(
      recoveryActions({
        internetSearch: false,
        importSubtitle: false,
        message: "دلیل",
      }),
    ).toEqual([]);
  });

  it("returns only the actions the backend permitted", () => {
    expect(
      recoveryActions({
        internetSearch: true,
        importSubtitle: false,
        message: "دلیل",
      }),
    ).toEqual(["internetSearch"]);
    expect(
      recoveryActions({
        internetSearch: true,
        importSubtitle: true,
        message: "دلیل",
      }),
    ).toEqual(["internetSearch", "importSubtitle"]);
  });
});

describe("outcome eligibility", () => {
  it("keeps per-video actions aligned with outcomes", () => {
    const synced = item({ outcome: { kind: "synced", outputPath: "x.mkv" } });
    const interim = item({
      stage: "syncing",
      finalized: false,
      outcome: { kind: "synced", outputPath: "x.mkv" },
    });
    const hardsubbed = item({ outcome: { kind: "hardsubbed" } });
    const failed = item({ outcome: { kind: "failed", reason: "x" } });

    expect(isPlayableItem(synced)).toBe(true);
    expect(isPlayableItem(interim)).toBe(false);
    expect(isHardsubEligible(synced)).toBe(true);
    expect(isRedoEligible(synced)).toBe(true);
    expect(isHardsubbedItem(hardsubbed)).toBe(true);
    expect(isRedoEligible(hardsubbed)).toBe(false);
    expect(isHardsubEligible(hardsubbed)).toBe(false);
    expect(isPlayableItem(failed)).toBe(false);
    expect(isHardsubEligible(failed)).toBe(false);
    expect(isRetryEligible(failed)).toBe(true);
    expect(isRetryEligible(synced)).toBe(false);
    expect(isRetryEligible(item({ outcome: { kind: "skipped", reason: "x" } }))).toBe(false);
  });
});
