import { describe, expect, it } from "vitest";
import type { PipelineSnapshot } from "../types/pipeline";
import { runProgress } from "./progress";

function snapshot(patch: Partial<PipelineSnapshot> = {}): PipelineSnapshot {
  return {
    seq: 1,
    runId: "run-progress",
    stage: "validating",
    status: "running",
    total: 1,
    completed: 0,
    active: 1,
    cancelling: false,
    currentFile: null,
    counts: {
      analyzed: 0,
      extracted: 0,
      downloaded: 0,
      archivesPlaced: 0,
      synced: 0,
      softsubbed: 0,
      hardsubbed: 0,
      unchangedLowQuality: 0,
      needsReview: 0,
      providerDownloaded: 0,
      alreadySynced: 0,
      conflicts: 0,
      needsApiKey: 0,
      keyStoreUnavailable: 0,
      skipped: 0,
      failed: 0,
      decisionsPending: 0,
    },
    message: "",
    ...patch,
  };
}

describe("overall run progress", () => {
  it("advances by real stages and never resets at a stage transition", () => {
    const analyzing = runProgress(
      snapshot({
        stage: "analyzing",
        stageProgress: { completed: 1, total: 2 },
      }),
      "running",
      true,
    );
    const extracting = runProgress(
      snapshot({
        stage: "extracting",
        stageProgress: { completed: 0, total: 2 },
      }),
      "running",
      true,
    );

    expect(analyzing.percent).toBe(29);
    expect(extracting.percent).toBe(33);
    expect(extracting.percent).toBeGreaterThanOrEqual(analyzing.percent);
  });

  it("uses aggregate stage progress and caps an active run below 100", () => {
    const progress = runProgress(
      snapshot({
        stage: "syncing",
        stageProgress: { completed: 2, total: 4 },
      }),
      "running",
      true,
    );
    expect(progress.stageFraction).toBe(0.5);
    expect(progress.percent).toBe(88);
    expect(progress.percent).toBeLessThan(100);
  });

  it("reaches 100 only for a completed run and never for failure/cancel", () => {
    expect(
      runProgress(snapshot({ stage: "done", status: "completed" }), "completed", false)
        .percent,
    ).toBe(100);
    expect(
      runProgress(snapshot({ stage: "finalizing" }), "failed", false).percent,
    ).toBeLessThan(100);
    expect(
      runProgress(snapshot({ stage: "syncing" }), "cancelled", false).percent,
    ).toBeLessThan(100);
  });

  it("does not invent an inner fraction for invalid progress", () => {
    const progress = runProgress(
      snapshot({
        stage: "extracting",
        stageProgress: { completed: 5, total: 0 },
      }),
      "running",
      true,
    );
    expect(progress.stageFraction).toBeNull();
    expect(progress.stageMeasurable).toBe(false);
    expect(progress.percent).toBe(33);
  });

  it("is zero when the current stage is unknown", () => {
    expect(runProgress(null, "running", true).percent).toBe(0);
  });
});
