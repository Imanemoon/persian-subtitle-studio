import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type {
  PipelineCounts,
  PipelineItemSnapshot,
  PipelineSnapshot,
  PipelineSummary,
} from "../../types/pipeline";
import { PipelinePanel } from "./PipelinePanel";

const mocks = vi.hoisted(() => ({
  summary: null as PipelineSummary | null,
  snapshot: null as PipelineSnapshot | null,
  runActive: false,
  items: [] as PipelineItemSnapshot[],
  startPipeline: vi.fn(async () => true),
  resolveDecision: vi.fn(async () => {}),
  cancelPipeline: vi.fn(async () => {}),
  dismissSummary: vi.fn(),
  startHardsub: vi.fn(async () => true),
  setFocus: vi.fn(),
  openSoftsub: vi.fn(),
}));

vi.mock("../../hooks/usePipeline", () => ({
  usePipeline: () => ({
    snapshot: mocks.snapshot,
    items: mocks.items,
    decision: null,
    summary: mocks.summary,
    runActive: mocks.runActive,
    busy: false,
    actionError: null,
    startPipeline: mocks.startPipeline,
    resolveDecision: mocks.resolveDecision,
    cancelPipeline: mocks.cancelPipeline,
    dismissSummary: mocks.dismissSummary,
  }),
}));

vi.mock("../../hooks/useHardsub", () => ({
  useHardsub: () => ({ startHardsub: mocks.startHardsub }),
}));

vi.mock("../../hooks/useTaskFocus", () => ({
  useTaskFocus: () => ({
    setFocus: mocks.setFocus,
    openSoftsub: mocks.openSoftsub,
  }),
}));

vi.mock("../../lib/api", () => ({
  api: {
    playVideo: vi.fn(async () => {}),
    revealInStorage: vi.fn(async () => {}),
    extractSyncedSubtitle: vi.fn(async () => ""),
    openInternetSearch: vi.fn(async () => ({
      query: "q",
      launched: true,
      message: "ok",
    })),
    planHardsub: vi.fn(async () => ({ encoder: "cpu", items: [], skipped: [] })),
    resetSubtitle: vi.fn(async () => {}),
  },
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async () => () => {}),
}));

vi.mock("@tauri-apps/plugin-dialog", () => ({
  ask: vi.fn(async () => false),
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

function makeSummary(items: PipelineItemSnapshot[]): PipelineSummary {
  const counts = zeroCounts();
  for (const item of items) {
    switch (item.outcome?.kind) {
      case "synced":
        counts.synced += 1;
        break;
      case "failed":
        counts.failed += 1;
        break;
      case "needsReview":
        counts.needsReview += 1;
        break;
      default:
        break;
    }
  }
  return {
    runId: "run-1",
    status: "completed",
    cancelled: false,
    counts,
    items,
    invalidSelections: [],
    stagedPaths: [],
    warnings: [],
    durationMs: 1234,
    ephemeral: false,
  };
}

function baseItem(
  patch: Partial<PipelineItemSnapshot> & Pick<PipelineItemSnapshot, "videoPath" | "videoFileName">,
): PipelineItemSnapshot {
  return {
    stage: "done",
    stageStatus: { kind: "done" },
    finalized: true,
    outcome: null,
    ...patch,
  };
}

describe("PipelinePanel processing list", () => {
  beforeEach(() => {
    mocks.summary = null;
    mocks.snapshot = null;
    mocks.runActive = false;
    mocks.items = [];
    vi.clearAllMocks();
  });

  it("shows readable filenames and human outcomes, not internal stages", () => {
    const items = [
      baseItem({
        videoPath: "C:\\Media\\A.Season.01.Episode.01.1080p.mkv",
        videoFileName: "A.Season.01.Episode.01.1080p.mkv",
        outcome: { kind: "synced", outputPath: "C:\\Media\\A.Season.01.Episode.01.1080p.fa.mkv" },
      }),
      baseItem({
        videoPath: "C:\\Media\\B.S01E02.mkv",
        videoFileName: "B.S01E02.mkv",
        outcome: { kind: "failed", reason: "زیرنویس پیدا نشد" },
      }),
    ];
    mocks.items = items;
    mocks.summary = makeSummary(items);
    render(<PipelinePanel onNavigate={vi.fn()} />);

    expect(
      screen.getByText("A.Season.01.Episode.01.1080p.mkv"),
    ).toBeInTheDocument();
    expect(screen.getByText("B.S01E02.mkv")).toBeInTheDocument();
    expect(screen.getAllByText("سینک شد").length).toBeGreaterThan(0);
    expect(screen.getAllByText("ناموفق").length).toBeGreaterThan(0);
    expect(screen.queryByText(/syncing|Provider|HTTP|SubSource/)).not.toBeInTheDocument();
  });

  it("shows recovery actions per video only when the backend permits them", () => {
    const items = [
      baseItem({
        videoPath: "C:\\Media\\NeedsRecovery.mkv",
        videoFileName: "NeedsRecovery.mkv",
        outcome: { kind: "needsReview", reason: "زیرنویس مطمئنی پیدا نشد" },
        recovery: {
          internetSearch: true,
          importSubtitle: true,
          message: "زیرنویس خودکار پیدا نشد؛ یک گزینه انتخاب کنید.",
        },
      }),
    ];
    mocks.items = items;
    mocks.summary = makeSummary(items);
    render(<PipelinePanel onNavigate={vi.fn()} />);

    expect(
      screen.getByText("زیرنویس خودکار پیدا نشد؛ یک گزینه انتخاب کنید."),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "جست‌وجو در اینترنت" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "افزودن زیرنویس" }),
    ).toBeInTheDocument();
  });

  it("does not render recovery buttons for items without recovery permission", () => {
    const items = [
      baseItem({
        videoPath: "C:\\Media\\NoRecovery.mkv",
        videoFileName: "NoRecovery.mkv",
        outcome: { kind: "failed", reason: "خطای پردازش" },
      }),
    ];
    mocks.items = items;
    mocks.summary = makeSummary(items);
    render(<PipelinePanel onNavigate={vi.fn()} />);

    expect(
      screen.queryByRole("button", { name: "جست‌وجو در اینترنت" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "افزودن زیرنویس" }),
    ).not.toBeInTheDocument();
  });

  it("keeps a play action for a successful video", () => {
    const items = [
      baseItem({
        videoPath: "C:\\Media\\Ready.mkv",
        videoFileName: "Ready.mkv",
        outcome: { kind: "synced", outputPath: "C:\\Media\\Ready.fa.mkv" },
      }),
    ];
    mocks.items = items;
    mocks.summary = makeSummary(items);
    render(<PipelinePanel onNavigate={vi.fn()} />);

    expect(
      screen.getByRole("button", { name: "پخش" }),
    ).toBeInTheDocument();
    expect(screen.getByText("همه‌چیز آماده است")).toBeInTheDocument();
    expect(screen.getAllByText("سینک شد").length).toBeGreaterThan(0);
  });

  it("shows the total count once and no duration in the completion summary", () => {
    const items = [
      baseItem({
        videoPath: "C:\\Media\\One.mkv",
        videoFileName: "One.mkv",
        outcome: { kind: "synced", outputPath: "C:\\Media\\One.fa.synced.srt" },
      }),
      baseItem({
        videoPath: "C:\\Media\\Two.mkv",
        videoFileName: "Two.mkv",
        outcome: { kind: "softSubbed", videoPath: "C:\\Media\\Two.mkv" },
      }),
    ];
    mocks.items = items;
    mocks.summary = makeSummary(items);
    render(<PipelinePanel onNavigate={vi.fn()} />);

    expect(screen.getAllByText("۲ ویدیو")).toHaveLength(1);
    expect(screen.getByText("نتایج پردازش")).toBeInTheDocument();
    expect(screen.queryByText(/ثانیه|دقیقه/)).not.toBeInTheDocument();
  });

  it("provides a clear back action without cancelling the task", () => {
    const items = [
      baseItem({
        videoPath: "C:\\Media\\Ready.mkv",
        videoFileName: "Ready.mkv",
        outcome: { kind: "synced", outputPath: "C:\\Media\\Ready.fa.synced.srt" },
      }),
    ];
    const onNavigate = vi.fn();
    mocks.items = items;
    mocks.summary = makeSummary(items);
    render(<PipelinePanel onNavigate={onNavigate} />);

    fireEvent.click(screen.getByRole("button", { name: "بازگشت" }));
    expect(mocks.setFocus).toHaveBeenCalledWith(null);
    expect(onNavigate).toHaveBeenCalledWith("home");
    expect(mocks.cancelPipeline).not.toHaveBeenCalled();
  });

  it("allows leaving an active processing view without cancelling it", () => {
    mocks.runActive = true;
    mocks.snapshot = {
      seq: 1,
      runId: "run-live",
      stage: "syncing",
      status: "running",
      total: 2,
      completed: 1,
      active: 1,
      cancelling: false,
      currentFile: "C:\\Media\\Live.mkv",
      counts: zeroCounts(),
      message: "",
    };
    const onNavigate = vi.fn();
    render(<PipelinePanel onNavigate={onNavigate} />);

    fireEvent.click(screen.getByRole("button", { name: "بازگشت" }));
    expect(mocks.setFocus).toHaveBeenCalledWith(null);
    expect(onNavigate).toHaveBeenCalledWith("home");
    expect(mocks.cancelPipeline).not.toHaveBeenCalled();
  });
});
