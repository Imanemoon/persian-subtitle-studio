import { act, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type {
  PipelineCounts,
  PipelineSnapshot,
  PipelineSummary,
} from "../types/pipeline";
import { PipelineProvider, usePipeline } from "./usePipeline";

const handlers = vi.hoisted(
  () => new Map<string, (event: { payload: unknown }) => void>(),
);

vi.mock("@tauri-apps/api/event", () => ({
  listen: (
    name: string,
    handler: (event: { payload: unknown }) => void,
  ) => {
    handlers.set(name, handler);
    return Promise.resolve(() => {});
  },
}));

vi.mock("../lib/api", () => ({
  api: {
    getPipelineState: vi.fn(async () => null),
    getPipelineItems: vi.fn(async () => []),
  },
}));

function zeroCounts(overrides: Partial<PipelineCounts> = {}): PipelineCounts {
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
    ...overrides,
  };
}

function snapshot(
  overrides: Partial<PipelineSnapshot> = {},
): PipelineSnapshot {
  return {
    seq: 1,
    runId: "run-transition",
    stage: "syncing",
    status: "running",
    total: 1,
    completed: 0,
    active: 1,
    cancelling: false,
    currentFile: "C:\\Media\\Movie.mkv",
    counts: zeroCounts(),
    message: "",
    ...overrides,
  };
}

function summary(status: PipelineSummary["status"]): PipelineSummary {
  return {
    runId: "run-transition",
    status,
    cancelled: status === "cancelled",
    counts: zeroCounts(),
    items: [],
    invalidSelections: [],
    stagedPaths: [],
    warnings: [],
    durationMs: 1000,
    ephemeral: false,
  };
}

function Probe() {
  const { runActive, snapshot: current, summary: done } = usePipeline();
  return (
    <div data-testid="probe">
      {`active=${String(runActive)}|stage=${current?.stage ?? "none"}|summary=${done?.status ?? "none"}`}
    </div>
  );
}

describe("PipelineProvider completion boundary", () => {
  beforeEach(() => {
    handlers.clear();
  });

  it("keeps the live pipeline view through a terminal state until Done arrives", async () => {
    render(
      <PipelineProvider>
        <Probe />
      </PipelineProvider>,
    );
    await waitFor(() => expect(handlers.has("pipeline:done")).toBe(true));

    act(() => {
      handlers.get("pipeline:state")?.({
        payload: snapshot({ seq: 1, stage: "syncing", status: "running" }),
      });
    });
    expect(screen.getByTestId("probe")).toHaveTextContent(
      "active=true|stage=syncing|summary=none",
    );

    act(() => {
      handlers.get("pipeline:state")?.({
        payload: snapshot({
          seq: 2,
          stage: "done",
          status: "completed",
          completed: 1,
          active: 0,
        }),
      });
    });
    expect(screen.getByTestId("probe")).toHaveTextContent(
      "active=true|stage=syncing|summary=none",
    );

    act(() => {
      handlers.get("pipeline:done")?.({
        payload: summary("completed"),
      });
    });
    expect(screen.getByTestId("probe")).toHaveTextContent(
      "active=false|stage=none|summary=completed",
    );
  });

  it("keeps the view stable for a cancelled run until Done arrives", async () => {
    render(
      <PipelineProvider>
        <Probe />
      </PipelineProvider>,
    );
    await waitFor(() => expect(handlers.has("pipeline:done")).toBe(true));

    act(() => {
      handlers.get("pipeline:state")?.({
        payload: snapshot({ seq: 1, stage: "syncing", cancelling: true }),
      });
    });
    act(() => {
      handlers.get("pipeline:state")?.({
        payload: snapshot({
          seq: 2,
          stage: "done",
          status: "cancelled",
          cancelling: false,
        }),
      });
    });
    expect(screen.getByTestId("probe")).toHaveTextContent(
      "active=true|stage=syncing|summary=none",
    );

    act(() => {
      handlers.get("pipeline:done")?.({ payload: summary("cancelled") });
    });
    expect(screen.getByTestId("probe")).toHaveTextContent(
      "active=false|stage=none|summary=cancelled",
    );
  });

  it("ignores late snapshots from a finished run and keeps the summary", async () => {
    render(
      <PipelineProvider>
        <Probe />
      </PipelineProvider>,
    );
    await waitFor(() => expect(handlers.has("pipeline:done")).toBe(true));

    act(() => {
      handlers.get("pipeline:state")?.({
        payload: snapshot({ seq: 1, stage: "syncing" }),
      });
      handlers.get("pipeline:done")?.({ payload: summary("completed") });
    });
    expect(screen.getByTestId("probe")).toHaveTextContent(
      "active=false|stage=none|summary=completed",
    );

    act(() => {
      handlers.get("pipeline:state")?.({
        payload: snapshot({ seq: 2, stage: "finalizing" }),
      });
    });
    expect(screen.getByTestId("probe")).toHaveTextContent(
      "active=false|stage=none|summary=completed",
    );
  });

  it("applies the same stable boundary for a failed run", async () => {
    render(
      <PipelineProvider>
        <Probe />
      </PipelineProvider>,
    );
    await waitFor(() => expect(handlers.has("pipeline:done")).toBe(true));

    act(() => {
      handlers.get("pipeline:state")?.({
        payload: snapshot({
          seq: 1,
          stage: "finalizing",
          status: "running",
        }),
      });
    });
    act(() => {
      handlers.get("pipeline:state")?.({
        payload: snapshot({ seq: 2, stage: "done", status: "failed" }),
      });
    });
    expect(screen.getByTestId("probe")).toHaveTextContent(
      "active=true|stage=finalizing|summary=none",
    );

    act(() => {
      handlers.get("pipeline:done")?.({
        payload: summary("failed"),
      });
    });
    expect(screen.getByTestId("probe")).toHaveTextContent(
      "active=false|stage=none|summary=failed",
    );
  });
});
