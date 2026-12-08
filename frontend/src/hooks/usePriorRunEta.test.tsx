import { render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { HistoryEntry } from "../types/history";
import type { PipelineItemSnapshot, PipelineSnapshot } from "../types/pipeline";
import { usePriorRunEta } from "./usePriorRunEta";

const mocks = vi.hoisted(() => ({
  getHistory: vi.fn(async (): Promise<HistoryEntry[]> => []),
}));

vi.mock("../lib/api", () => ({ api: { getHistory: mocks.getHistory } }));

function historyEntry(patch: Partial<HistoryEntry> = {}): HistoryEntry {
  return {
    id: "h-1",
    runId: "run-old",
    videoPath: "C:\\Media\\Known.mkv",
    videoFileName: "Known.mkv",
    startedAtMs: 1_000,
    completedAtMs: 121_000,
    durationMs: 120_000,
    status: "success",
    autoMode: true,
    ...patch,
  };
}

function item(path = "C:\\Media\\Known.mkv"): PipelineItemSnapshot {
  return {
    videoPath: path,
    videoFileName: "Known.mkv",
    stage: "scanning",
    stageStatus: { kind: "done" },
    finalized: false,
    outcome: null,
  };
}

function snapshot(patch: Partial<PipelineSnapshot> = {}): PipelineSnapshot {
  return {
    seq: 1,
    runId: "run-new",
    stage: "scanning",
    status: "running",
    total: 1,
    completed: 0,
    active: 1,
    cancelling: false,
    elapsedMs: 10_000,
    currentFile: "C:\\Media\\Known.mkv",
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

function Harness({
  value,
  items,
  stageEta = null,
  runActive = true,
  waiting = false,
}: {
  value: PipelineSnapshot | null;
  items: PipelineItemSnapshot[];
  stageEta?: number | null;
  runActive?: boolean;
  waiting?: boolean;
}) {
  const eta = usePriorRunEta(value, items, stageEta, runActive, waiting);
  return <span data-testid="prior-eta">{eta ? eta.seconds : "none"}</span>;
}

describe("usePriorRunEta", () => {
  beforeEach(() => {
    mocks.getHistory.mockResolvedValue([historyEntry()]);
  });

  it("uses the previous successful duration for a single-file run", async () => {
    render(<Harness value={snapshot()} items={[item()]} />);

    await waitFor(() =>
      expect(screen.getByTestId("prior-eta")).toHaveTextContent("110"),
    );
  });

  it("never overrides a real stage estimate", async () => {
    render(<Harness value={snapshot()} items={[item()]} stageEta={30} />);

    await waitFor(() => expect(mocks.getHistory).toHaveBeenCalled());
    expect(screen.getByTestId("prior-eta")).toHaveTextContent("none");
  });

  it("does not use a fallback for batches, waiting, cancelling or missing history", async () => {
    const { rerender } = render(
      <Harness value={snapshot({ total: 2 })} items={[item(), item("C:\\B.mkv")]} />,
    );
    await waitFor(() => expect(mocks.getHistory).toHaveBeenCalled());
    expect(screen.getByTestId("prior-eta")).toHaveTextContent("none");

    mocks.getHistory.mockResolvedValue([]);
    rerender(<Harness value={snapshot({ runId: "run-empty" })} items={[item()]} />);
    await waitFor(() => expect(screen.getByTestId("prior-eta")).toHaveTextContent("none"));

    rerender(
      <Harness
        value={snapshot({ cancelling: true, runId: "run-cancel" })}
        items={[item()]}
      />,
    );
    expect(screen.getByTestId("prior-eta")).toHaveTextContent("none");

    rerender(
      <Harness value={snapshot({ runId: "run-wait" })} items={[item()]} waiting />,
    );
    expect(screen.getByTestId("prior-eta")).toHaveTextContent("none");
  });

  it("hides an expired or invalid prior duration", async () => {
    render(<Harness value={snapshot({ elapsedMs: 200_000 })} items={[item()]} />);

    await waitFor(() => expect(mocks.getHistory).toHaveBeenCalled());
    expect(screen.getByTestId("prior-eta")).toHaveTextContent("none");
  });
});
