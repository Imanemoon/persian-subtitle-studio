import { describe, expect, it } from "vitest";
import type { PipelineStage, PipelineStatus } from "../types/pipeline";
import {
  MIN_STAGE_ETA_RUNTIME_MS,
  createStageEtaTracker,
  formatStageEta,
  observeStageEta,
  type StageEtaObservation,
  type StageEtaTracker,
  type StageProgressObservation,
} from "./eta";

interface ObservationPatch {
  runId?: string;
  stage?: PipelineStage;
  status?: PipelineStatus;
  cancelling?: boolean;
  paused?: boolean;
  progress?: StageProgressObservation | null;
  nowMs: number;
}

function observe(
  tracker: StageEtaTracker,
  patch: ObservationPatch,
): { tracker: StageEtaTracker; estimateSeconds: number | null } {
  const observation: StageEtaObservation = {
    runId: patch.runId ?? "run-1",
    stage: patch.stage ?? "syncing",
    status: patch.status ?? "running",
    cancelling: patch.cancelling ?? false,
    paused: patch.paused ?? false,
    stageProgress: patch.progress ?? null,
    nowMs: patch.nowMs,
  };
  return observeStageEta(tracker, observation);
}

/** نمونه‌های تازه با همان run/stage ولی از صفر. */
function run(
  steps: Array<{ at: number; completed: number; total: number }>,
): Array<number | null> {
  let tracker = createStageEtaTracker();
  const estimates: Array<number | null> = [];
  for (const step of steps) {
    const result = observe(tracker, {
      progress: { completed: step.completed, total: step.total },
      nowMs: step.at,
    });
    tracker = result.tracker;
    estimates.push(result.estimateSeconds);
  }
  return estimates;
}

describe("stage ETA estimation", () => {
  it("stays hidden until enough real progress samples exist", () => {
    const estimates = run([
      { at: 0, completed: 0, total: 5 },
      { at: 6_000, completed: 1, total: 5 },
      { at: 12_000, completed: 2, total: 5 },
    ]);

    expect(estimates[0]).toBeNull();
    expect(estimates[1]).toBeNull();
    expect(estimates[2]).toBe(18);
  });

  it("never invents a rate for a single-item stage", () => {
    const estimates = run([
      { at: 0, completed: 0, total: 1 },
      { at: 12_000, completed: 1, total: 1 },
    ]);

    expect(estimates).toEqual([null, null]);
  });

  it("shows a stage estimate after the first real item when the stage has two items", () => {
    const estimates = run([
      { at: 0, completed: 0, total: 2 },
      { at: 12_000, completed: 1, total: 2 },
    ]);

    expect(estimates[0]).toBeNull();
    expect(estimates[1]).toBe(12);
  });

  it("waits for the minimum observation window even with two samples", () => {
    const trackerFlow = run([
      { at: 0, completed: 0, total: 5 },
      { at: 5_000, completed: 1, total: 5 },
      { at: 9_000, completed: 2, total: 5 },
    ]);
    expect(trackerFlow[2]).toBeNull();

    const stillSameStage = observe(
      (() => {
        let tracker = createStageEtaTracker();
        for (const step of [
          { at: 0, completed: 0, total: 5 },
          { at: 5_000, completed: 1, total: 5 },
          { at: 9_000, completed: 2, total: 5 },
        ]) {
          tracker = observe(tracker, {
            progress: { completed: step.completed, total: step.total },
            nowMs: step.at,
          }).tracker;
        }
        return tracker;
      })(),
      {
        progress: { completed: 2, total: 5 },
        nowMs: MIN_STAGE_ETA_RUNTIME_MS,
      },
    );

    expect(stillSameStage.estimateSeconds).not.toBeNull();
  });

  it("resets samples when a new stage begins and uses the new stage rate", () => {
    let tracker = createStageEtaTracker();
    for (const step of [
      { at: 0, completed: 0, total: 5 },
      { at: 5_000, completed: 1, total: 5 },
      { at: 10_000, completed: 2, total: 5 },
    ]) {
      tracker = observe(tracker, {
        stage: "syncing",
        progress: { completed: step.completed, total: step.total },
        nowMs: step.at,
      }).tracker;
    }
    const stageA = observe(tracker, {
      stage: "syncing",
      progress: { completed: 2, total: 5 },
      nowMs: 10_000,
    });
    expect(stageA.estimateSeconds).toBe(15);

    const stageBStart = observe(stageA.tracker, {
      stage: "finalizing",
      progress: { completed: 0, total: 4 },
      nowMs: 10_000,
    });
    expect(stageBStart.estimateSeconds).toBeNull();

    const stageBFirst = observe(stageBStart.tracker, {
      stage: "finalizing",
      progress: { completed: 1, total: 4 },
      nowMs: 30_000,
    });
    expect(stageBFirst.estimateSeconds).toBe(60);

    const stageBSecond = observe(stageBFirst.tracker, {
      stage: "finalizing",
      progress: { completed: 2, total: 4 },
      nowMs: 50_000,
    });
    expect(stageBSecond.estimateSeconds).toBe(52);
  });

  it("smooths sharp rate changes instead of jumping directly to the raw estimate", () => {
    let tracker = createStageEtaTracker();
    for (const step of [
      { at: 0, completed: 0, total: 6 },
      { at: 10_000, completed: 1, total: 6 },
      { at: 20_000, completed: 2, total: 6 },
    ]) {
      tracker = observe(tracker, {
        progress: { completed: step.completed, total: step.total },
        nowMs: step.at,
      }).tracker;
    }
    const before = observe(tracker, {
      progress: { completed: 2, total: 6 },
      nowMs: 20_000,
    });
    expect(before.estimateSeconds).toBe(46);

    const afterFastItem = observe(before.tracker, {
      progress: { completed: 3, total: 6 },
      nowMs: 22_000,
    });
    expect(afterFastItem.estimateSeconds).toBeGreaterThan(19);
    expect(afterFastItem.estimateSeconds).toBeLessThan(40);

    const repeated = observe(afterFastItem.tracker, {
      progress: { completed: 3, total: 6 },
      nowMs: 35_000,
    });
    expect(repeated.estimateSeconds).toBe(afterFastItem.estimateSeconds);
  });

  it("handles concurrent completions as one aggregate rate", () => {
    const estimates = run([
      { at: 0, completed: 0, total: 10 },
      { at: 15_000, completed: 3, total: 10 },
      { at: 25_000, completed: 5, total: 10 },
    ]);

    expect(estimates[0]).toBeNull();
    expect(estimates[1]).toBe(35);
    expect(estimates[2]).toBe(31);
  });

  it("resets when the total changes without pretending old samples still apply", () => {
    let tracker = createStageEtaTracker();
    for (const step of [
      { at: 0, completed: 0, total: 6 },
      { at: 10_000, completed: 1, total: 6 },
      { at: 20_000, completed: 2, total: 6 },
    ]) {
      tracker = observe(tracker, {
        progress: { completed: step.completed, total: step.total },
        nowMs: step.at,
      }).tracker;
    }
    const valid = observe(tracker, {
      progress: { completed: 2, total: 6 },
      nowMs: 20_000,
    });
    expect(valid.estimateSeconds).not.toBeNull();

    const changedTotal = observe(valid.tracker, {
      progress: { completed: 2, total: 7 },
      nowMs: 20_500,
    });
    expect(changedTotal.estimateSeconds).toBeNull();
    expect(changedTotal.tracker.rateSamples).toBe(0);
    expect(changedTotal.tracker.startedAtMs).toBe(20_500);
  });

  it("rejects invalid progress values and non-monotonic time", () => {
    let tracker = createStageEtaTracker();
    const invalidProgress = [
      { completed: -1, total: 5 },
      { completed: 6, total: 5 },
      { completed: 1.5, total: 5 },
      { completed: 0, total: 0 },
    ];
    for (const progress of invalidProgress) {
      const result = observe(tracker, { progress, nowMs: 10_000 });
      expect(result.estimateSeconds).toBeNull();
      tracker = result.tracker;
    }

    let valid = createStageEtaTracker();
    valid = observe(valid, {
      progress: { completed: 0, total: 5 },
      nowMs: 10_000,
    }).tracker;
    valid = observe(valid, {
      progress: { completed: 1, total: 5 },
      nowMs: 20_000,
    }).tracker;
    const backwards = observe(valid, {
      progress: { completed: 1, total: 5 },
      nowMs: 15_000,
    });
    expect(backwards.estimateSeconds).toBeNull();
    expect(backwards.tracker.startedAtMs).toBe(15_000);
  });

  it("hides and resets while paused, cancelling, or finished", () => {
    let tracker = createStageEtaTracker();
    for (const step of [
      { at: 0, completed: 0, total: 5 },
      { at: 6_000, completed: 1, total: 5 },
      { at: 12_000, completed: 2, total: 5 },
    ]) {
      tracker = observe(tracker, {
        progress: { completed: step.completed, total: step.total },
        nowMs: step.at,
      }).tracker;
    }

    const paused = observe(tracker, {
      paused: true,
      progress: { completed: 2, total: 5 },
      nowMs: 12_000,
    });
    expect(paused.estimateSeconds).toBeNull();
    expect(paused.tracker.runId).toBeNull();

    const cancelled = observe(createStageEtaTracker(), {
      cancelling: true,
      progress: { completed: 2, total: 5 },
      nowMs: 12_000,
    });
    expect(cancelled.estimateSeconds).toBeNull();

    const finished = observe(createStageEtaTracker(), {
      status: "completed",
      progress: { completed: 5, total: 5 },
      nowMs: 12_000,
    });
    expect(finished.estimateSeconds).toBeNull();
  });

  it("does not estimate after the current stage is complete", () => {
    let tracker = createStageEtaTracker();
    for (const step of [
      { at: 0, completed: 0, total: 4 },
      { at: 10_000, completed: 1, total: 4 },
      { at: 20_000, completed: 2, total: 4 },
      { at: 30_000, completed: 3, total: 4 },
    ]) {
      tracker = observe(tracker, {
        progress: { completed: step.completed, total: step.total },
        nowMs: step.at,
      }).tracker;
    }
    const complete = observe(tracker, {
      progress: { completed: 4, total: 4 },
      nowMs: 40_000,
    });
    expect(complete.estimateSeconds).toBeNull();
  });

  it("formats numeric estimates with Western digits and no sentence", () => {
    expect(formatStageEta(5)).toBe("5 ثانیه");
    expect(formatStageEta(20)).toBe("20 ثانیه");
    expect(formatStageEta(44)).toBe("44 ثانیه");
    expect(formatStageEta(45)).toBe("1 دقیقه");
    expect(formatStageEta(60)).toBe("1 دقیقه");
    expect(formatStageEta(130)).toBe("2 دقیقه");
    expect(formatStageEta(3_599)).toBe("1 ساعت");
    expect(formatStageEta(3_900)).toBe("1 ساعت و 5 دقیقه");
    expect(formatStageEta(7_200)).toBe("2 ساعت");
    expect(formatStageEta(0)).toBe("1 ثانیه");
  });
});
