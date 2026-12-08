import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { PipelineCounts, PipelineSnapshot, PipelineSummary } from "../../types/pipeline";
import { TaskDock } from "./TaskDock";

const mocks = vi.hoisted(() => ({
  runActive: false,
  snapshot: null as PipelineSnapshot | null,
  summary: null as PipelineSummary | null,
  setFocus: vi.fn(),
  dismissSummary: vi.fn(),
}));

vi.mock("../../hooks/usePipeline", () => ({
  usePipeline: () => ({
    runActive: mocks.runActive,
    snapshot: mocks.snapshot,
    summary: mocks.summary,
  }),
}));

vi.mock("../../hooks/useHardsub", () => ({
  useHardsub: () => ({
    runActive: false,
    snapshot: null,
    summary: null,
  }),
}));

vi.mock("../../hooks/useTaskFocus", () => ({
  useTaskFocus: () => ({
    focus: null,
    setFocus: mocks.setFocus,
    softsubPaths: null,
    softsubTask: {
      active: false,
      current: 0,
      total: 0,
      message: "",
      lastPaths: [],
    },
    openSoftsub: vi.fn(),
    resetTask: { active: false, failed: false, message: "" },
  }),
}));

function counts(overrides: Partial<PipelineCounts> = {}): PipelineCounts {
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

function summary(
  status: PipelineSummary["status"],
  countOverrides: Partial<PipelineCounts> = {},
): PipelineSummary {
  return {
    runId: "run-1",
    status,
    cancelled: status === "cancelled",
    counts: counts(countOverrides),
    items: [],
    invalidSelections: [],
    stagedPaths: [],
    warnings: [],
    durationMs: 1234,
    ephemeral: false,
  };
}

function runningSnapshot(): PipelineSnapshot {
  return {
    seq: 1,
    runId: "run-active",
    stage: "syncing",
    status: "running",
    total: 4,
    completed: 2,
    active: 1,
    cancelling: false,
    currentFile: "C:\\Media\\Episode.mkv",
    counts: counts(),
    message: "",
  };
}

function renderDock(page: "home" | "settings" = "settings") {
  return render(<TaskDock page={page} onNavigate={vi.fn()} />);
}

describe("TaskDock notifications", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    mocks.runActive = false;
    mocks.snapshot = null;
    mocks.summary = null;
    vi.clearAllMocks();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("auto-dismisses a successful completion and keeps the real summary available", () => {
    mocks.summary = summary("completed", { synced: 2 });
    renderDock("settings");

    expect(screen.getByText("پردازش کامل شد")).toBeInTheDocument();
    expect(screen.getByRole("status")).toHaveClass("animate-toast-in");

    act(() => {
      vi.advanceTimersByTime(5_000 + 200);
    });

    expect(screen.queryByText("پردازش کامل شد")).not.toBeInTheDocument();
    expect(mocks.dismissSummary).not.toHaveBeenCalled();
  });

  it("allows manual dismissal without deleting the processing result", () => {
    mocks.summary = summary("completed", { synced: 1 });
    renderDock("settings");

    fireEvent.click(
      screen.getByRole("button", { name: "بستن اعلان پردازش کامل شد" }),
    );
    act(() => {
      vi.advanceTimersByTime(200);
    });

    expect(screen.queryByText("پردازش کامل شد")).not.toBeInTheDocument();
    expect(mocks.dismissSummary).not.toHaveBeenCalled();
    expect(mocks.summary).not.toBeNull();
  });

  it("keeps failed work as a persistent notification until dismissed", () => {
    mocks.summary = summary("failed", { failed: 1 });
    renderDock("settings");

    act(() => {
      vi.advanceTimersByTime(8_000);
    });

    expect(screen.getByText("پردازش ناموفق ماند")).toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("button", { name: "بستن اعلان پردازش ناموفق ماند" }),
    );
    act(() => {
      vi.advanceTimersByTime(200);
    });
    expect(screen.queryByText("پردازش ناموفق ماند")).not.toBeInTheDocument();
  });

  it("keeps long-running progress visible and offers no dismiss button", () => {
    mocks.runActive = true;
    mocks.snapshot = runningSnapshot();
    renderDock("settings");

    act(() => {
      vi.advanceTimersByTime(10_000);
    });

    expect(screen.getByText("پردازش در جریان است")).toBeInTheDocument();
    expect(screen.getByText(/۲ از ۴/)).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: /بستن اعلان/ }),
    ).not.toBeInTheDocument();
  });

  it("shows the stage instead of a noisy 0 of 1 counter for a single video", () => {
    mocks.runActive = true;
    mocks.snapshot = { ...runningSnapshot(), total: 1, completed: 0 };
    renderDock("settings");

    expect(screen.getByText("هم‌زمان‌سازی")).toBeInTheDocument();
    expect(screen.queryByText(/۰ از ۱/)).not.toBeInTheDocument();
  });

  it("shows one notification per completed run even after re-render", () => {
    mocks.summary = summary("completed", { synced: 1 });
    const { rerender } = renderDock("settings");
    rerender(<TaskDock page="settings" onNavigate={vi.fn()} />);

    expect(screen.getAllByText("پردازش کامل شد")).toHaveLength(1);
    expect(screen.getByText(/اعلان‌ها و تسک‌ها \(۱\)/)).toBeInTheDocument();
  });

  it("still delivers completion feedback while another section is open", () => {
    mocks.summary = summary("completed", { synced: 1 });
    renderDock("settings");

    expect(screen.getByText("پردازش کامل شد")).toBeInTheDocument();
    fireEvent.click(screen.getByText("پردازش کامل شد"));
    expect(mocks.setFocus).toHaveBeenCalledWith("pipeline");
  });
});
