import { act, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { PipelineSnapshot } from "../types/pipeline";
import { useStageEta } from "./useStageEta";

function counts() {
  return {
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
  };
}

function snapshot(patch: Partial<PipelineSnapshot> = {}): PipelineSnapshot {
  return {
    seq: 1,
    runId: "run-eta",
    stage: "syncing",
    status: "running",
    total: 2,
    completed: 0,
    active: 1,
    cancelling: false,
    currentFile: null,
    counts: counts(),
    message: "",
    stageProgress: { completed: 0, total: 2 },
    ...patch,
  };
}

function Harness({
  value,
  runActive,
  waiting,
}: {
  value: PipelineSnapshot | null;
  runActive: boolean;
  waiting: boolean;
}) {
  const eta = useStageEta(value, runActive, waiting);
  return <span data-testid="eta">{eta === null ? "none" : String(eta)}</span>;
}

describe("useStageEta", () => {
  beforeEach(() => {
    vi.spyOn(Date, "now").mockReturnValue(0);
  });

  it("publishes a valid stage estimate and resets on stage change", () => {
    const first = snapshot();
    const { rerender } = render(
      <Harness value={first} runActive waiting={false} />,
    );
    expect(screen.getByTestId("eta")).toHaveTextContent("none");

    vi.spyOn(Date, "now").mockReturnValue(12_000);
    const advanced = snapshot({
      seq: 2,
      stageProgress: { completed: 1, total: 2 },
    });
    act(() => {
      rerender(<Harness value={advanced} runActive waiting={false} />);
    });
    expect(screen.getByTestId("eta")).toHaveTextContent("12");

    act(() => {
      rerender(
        <Harness
          value={snapshot({
            seq: 3,
            stage: "finalizing",
            stageProgress: { completed: 0, total: 2 },
          })}
          runActive
          waiting={false}
        />,
      );
    });
    expect(screen.getByTestId("eta")).toHaveTextContent("none");
  });

  it("hides while paused/cancelling and does not carry the old estimate", () => {
    vi.spyOn(Date, "now").mockReturnValue(12_000);
    const { rerender } = render(
      <Harness value={snapshot()} runActive waiting={false} />,
    );
    expect(screen.getByTestId("eta")).toHaveTextContent("none");

    act(() => {
      rerender(
        <Harness
          value={snapshot({
            stageProgress: { completed: 1, total: 2 },
            cancelling: true,
          })}
          runActive
          waiting={false}
        />,
      );
    });
    expect(screen.getByTestId("eta")).toHaveTextContent("none");
  });
});
