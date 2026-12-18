import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { PipelineCounts, PipelineSnapshot, PipelineSummary } from "../../types/pipeline";
import { TaskDock } from "./TaskDock";

const mocks = vi.hoisted(() => ({
  runActive: false,
  snapshot: null as PipelineSnapshot | null,
  summary: null as PipelineSummary | null,
  hardsub: {
    runActive: false,
    snapshot: null as PipelineSnapshot | null,
    summary: null as PipelineSummary | null,
  },
  softsubTask: {
    active: false,
    current: 0,
    total: 0,
    message: "",
    lastPaths: [] as string[],
  },
  resetTask: { active: false, failed: false, message: "" },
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
  useHardsub: () => mocks.hardsub,
}));

vi.mock("../../hooks/useTaskFocus", () => ({
  useTaskFocus: () => ({
    focus: null,
    setFocus: mocks.setFocus,
    softsubPaths: null,
    softsubTask: mocks.softsubTask,
    openSoftsub: vi.fn(),
    resetTask: mocks.resetTask,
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
    mocks.hardsub = { runActive: false, snapshot: null, summary: null };
    mocks.softsubTask = {
      active: false,
      current: 0,
      total: 0,
      message: "",
      lastPaths: [],
    };
    mocks.resetTask = { active: false, failed: false, message: "" };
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

  it("renders a compact fixed toast stack at the bottom-right, not a full-width panel", () => {
    mocks.summary = summary("completed", { synced: 1 });
    renderDock("settings");

    const stack = screen.getByTestId("toast-stack");
    expect(stack).toHaveClass("fixed", "bottom-4", "right-4");
    expect(stack).toHaveClass("w-[min(26rem,calc(100vw-2rem))]");
    expect(screen.queryByText(/اعلان‌ها و تسک‌ها/)).not.toBeInTheDocument();
    expect(screen.getByRole("status")).toHaveClass("w-full");
    expect(screen.getByText("پردازش کامل شد")).toHaveClass("text-[13px]");
    expect(screen.getByText("همهٔ ویدیوها بدون خطا آماده یا سینک شدند.")).toHaveClass(
      "text-xs",
      "text-ink-2",
    );
  });

  it("keeps warning notifications readable as a toast", () => {
    mocks.summary = summary("completed", { needsReview: 1 });
    renderDock("settings");

    expect(
      screen.getByText("پردازش با چند مورد نیازمند بررسی تمام شد"),
    ).toBeInTheDocument();
    expect(screen.getByRole("status")).toBeInTheDocument();
  });

  it("shows HardSub as a warning count, not a successful synchronization", () => {
    mocks.summary = summary("completed", { hardsubbed: 1 });
    renderDock("settings");

    expect(
      screen.getByText("هاردساب در ویدیوها پیدا شد"),
    ).toBeInTheDocument();
    expect(screen.getByRole("status")).toBeInTheDocument();

    act(() => {
      vi.advanceTimersByTime(8_000);
    });
    expect(
      screen.getByText("هاردساب در ویدیوها پیدا شد"),
    ).toBeInTheDocument();
  });

  it("limits the toast stack to three visible notifications", () => {
    mocks.summary = summary("completed", { synced: 1 });
    mocks.hardsub.summary = summary("completed", { hardsubbed: 1 });
    mocks.resetTask = { active: true, failed: false, message: "در جریان…" };
    mocks.softsubTask = {
      active: true,
      current: 1,
      total: 2,
      message: "در جریان…",
      lastPaths: [],
    };
    renderDock("settings");

    expect(screen.getAllByRole("status")).toHaveLength(3);
    expect(screen.queryByText("افزودن زیرنویس همراه")).not.toBeInTheDocument();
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

  it("auto-dismisses warning toasts after a longer readable delay", () => {
    mocks.summary = summary("completed", { needsReview: 1 });
    renderDock("settings");

    act(() => {
      vi.advanceTimersByTime(9_000);
    });
    expect(
      screen.getByText("پردازش با چند مورد نیازمند بررسی تمام شد"),
    ).toBeInTheDocument();

    act(() => {
      vi.advanceTimersByTime(1_000 + 200);
    });
    expect(
      screen.queryByText("پردازش با چند مورد نیازمند بررسی تمام شد"),
    ).not.toBeInTheDocument();
  });

  it("auto-dismisses failed toasts after the important delay", () => {
    mocks.summary = summary("failed", { failed: 1 });
    renderDock("settings");

    act(() => {
      vi.advanceTimersByTime(8_000);
    });
    expect(screen.getByText("پردازش ناموفق ماند")).toBeInTheDocument();

    act(() => {
      vi.advanceTimersByTime(7_000 + 200);
    });
    expect(screen.queryByText("پردازش ناموفق ماند")).not.toBeInTheDocument();
  });

  it("pauses only the hovered toast and resumes after pointer leave", () => {
    mocks.summary = summary("completed", { synced: 1 });
    renderDock("settings");

    fireEvent.pointerEnter(screen.getByRole("status"));
    act(() => {
      vi.advanceTimersByTime(10_000);
    });
    expect(screen.getByText("پردازش کامل شد")).toBeInTheDocument();

    fireEvent.pointerLeave(screen.getByRole("status"));
    act(() => {
      vi.advanceTimersByTime(5_000 + 200);
    });
    expect(screen.queryByText("پردازش کامل شد")).not.toBeInTheDocument();
  });

  it("clears toast timers when unmounted", () => {
    const clearSpy = vi.spyOn(window, "clearTimeout");
    mocks.summary = summary("completed", { synced: 1 });
    const { unmount } = renderDock("settings");
    unmount();
    expect(clearSpy).toHaveBeenCalled();
    clearSpy.mockRestore();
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
    expect(screen.getByText(/2 از 4/)).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: /بستن اعلان/ }),
    ).not.toBeInTheDocument();
  });

  it("shows the stage instead of a noisy 0 of 1 counter for a single video", () => {
    mocks.runActive = true;
    mocks.snapshot = { ...runningSnapshot(), total: 1, completed: 0 };
    renderDock("settings");

    expect(screen.getByText("هم‌زمان‌سازی")).toBeInTheDocument();
    expect(screen.queryByText(/0 از 1/)).not.toBeInTheDocument();
  });

  it("shows one notification per completed run even after re-render", () => {
    mocks.summary = summary("completed", { synced: 1 });
    const { rerender } = renderDock("settings");
    rerender(<TaskDock page="settings" onNavigate={vi.fn()} />);

    expect(screen.getAllByText("پردازش کامل شد")).toHaveLength(1);
    expect(screen.getByTestId("toast-stack")).toBeInTheDocument();
    expect(screen.getAllByRole("status")).toHaveLength(1);
  });

  it("still delivers completion feedback while another section is open", () => {
    mocks.summary = summary("completed", { synced: 1 });
    renderDock("settings");

    expect(screen.getByText("پردازش کامل شد")).toBeInTheDocument();
    fireEvent.click(screen.getByText("پردازش کامل شد"));
    expect(mocks.setFocus).toHaveBeenCalledWith("pipeline");
  });
});
