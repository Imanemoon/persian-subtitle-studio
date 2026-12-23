import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { SubtitleImportItem, SubtitleImportResult } from "../../lib/api";
import type { MediaIdentity, MediaPoster } from "../../types/metadata";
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
  etaSeconds: null as number | null,
  priorRunEta: null as { seconds: number; source: "previousRun" } | null,
  actionError: null as string | null,
  startPipeline: vi.fn(async () => true),
  retryFailedItem: vi.fn(async () => true),
  applyImportedSubtitle: vi.fn(),
  openInternetSearch: vi.fn(async (_path: string) => ({
    query: "q",
    launched: true,
    message: "ok",
  })),
  attachImportedSubtitles: vi.fn(async (): Promise<SubtitleImportResult> => ({ items: [] })),
  pickSubtitleSources: vi.fn(async () => ["C:\\subs.zip"] as string[] | null),
  pickSubtitleFolder: vi.fn(async () => null as string | null),
  metadataIdentity: null as MediaIdentity | null,
  metadataPoster: null as MediaPoster | null,
  detectMediaIdentity: vi.fn(async (): Promise<MediaIdentity | null> => null),
  resolveMediaPoster: vi.fn(async (): Promise<MediaPoster | null> => null),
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
    actionError: mocks.actionError,
    startPipeline: mocks.startPipeline,
    retryFailedItem: mocks.retryFailedItem,
    activePaths: [] as string[],
    applyImportedSubtitle: mocks.applyImportedSubtitle,
    resolveDecision: mocks.resolveDecision,
    cancelPipeline: mocks.cancelPipeline,
    dismissSummary: mocks.dismissSummary,
  }),
}));

vi.mock("../../hooks/useAppData", () => ({
  useAppData: () => ({ settings: null }),
}));

vi.mock("../../hooks/useStageEta", () => ({
  useStageEta: () => mocks.etaSeconds,
}));

vi.mock("../../hooks/usePriorRunEta", () => ({
  usePriorRunEta: () => mocks.priorRunEta,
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
    openInternetSearch: mocks.openInternetSearch,
    planHardsub: vi.fn(async () => ({ encoder: "cpu", items: [], skipped: [] })),
    resetSubtitle: vi.fn(async () => {}),
    attachImportedSubtitles: mocks.attachImportedSubtitles,
    pickSubtitleSources: mocks.pickSubtitleSources,
    pickSubtitleFolder: mocks.pickSubtitleFolder,
    detectMediaIdentity: mocks.detectMediaIdentity,
    resolveMediaPoster: mocks.resolveMediaPoster,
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
    mocks.etaSeconds = null;
    mocks.priorRunEta = null;
    mocks.actionError = null;
    mocks.pickSubtitleSources.mockResolvedValue(["C:\\subs.zip"]);
    mocks.pickSubtitleFolder.mockResolvedValue(null);
    mocks.attachImportedSubtitles.mockResolvedValue({ items: [] });
    mocks.metadataIdentity = null;
    mocks.metadataPoster = null;
    mocks.retryFailedItem.mockResolvedValue(true);
    mocks.detectMediaIdentity.mockResolvedValue(null);
    mocks.resolveMediaPoster.mockResolvedValue(null);
    vi.clearAllMocks();
    mocks.detectMediaIdentity.mockResolvedValue(null);
    mocks.resolveMediaPoster.mockResolvedValue(null);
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
    expect(screen.getAllByText("آماده").length).toBeGreaterThan(0);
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
    expect(screen.getAllByText("آماده").length).toBeGreaterThan(0);
  });

  it("shows the total count once and the final elapsed time in the completion summary", () => {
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

    expect(screen.getAllByText("2 ویدیو")).toHaveLength(1);
    expect(screen.getByText("نتایج پردازش")).toBeInTheDocument();
    const elapsed = screen.getByTestId("elapsed-final");
    expect(elapsed).toHaveTextContent("زمان کل");
    expect(elapsed).toHaveTextContent("1.2 ثانیه");
  });

  it("removes live elapsed time while running but keeps real stage ETA", () => {
    mocks.runActive = true;
    mocks.etaSeconds = 240;
    mocks.snapshot = {
      seq: 1,
      runId: "run-elapsed",
      stage: "syncing",
      status: "running",
      total: 2,
      completed: 1,
      active: 1,
      cancelling: false,
      elapsedMs: 65_000,
      currentFile: "C:\\Media\\Live.mkv",
      counts: zeroCounts(),
      message: "",
    };
    render(<PipelinePanel onNavigate={vi.fn()} />);

    expect(screen.queryByTestId("elapsed-time")).not.toBeInTheDocument();
    expect(screen.queryByText("زمان سپری‌شده")).not.toBeInTheDocument();
    expect(screen.queryByText(/1 دقیقه و 5 ثانیه/)).not.toBeInTheDocument();
    expect(screen.getByText("4 دقیقه")).toBeInTheDocument();
    expect(screen.getByText("زمان تقریبی")).toBeInTheDocument();
  });

  it("shows concise final durations for completed, failed, and cancelled runs", () => {
    const items = [
      baseItem({
        videoPath: "C:\\Media\\Timed.mkv",
        videoFileName: "Timed.mkv",
        outcome: { kind: "failed", reason: "خطای تست" },
      }),
    ];
    mocks.items = items;
    mocks.summary = {
      ...makeSummary(items),
      status: "completed",
      durationMs: 120_000,
    };
    const { rerender } = render(<PipelinePanel onNavigate={vi.fn()} />);
    expect(screen.getAllByTestId("elapsed-final")).toHaveLength(1);
    expect(screen.getByTestId("elapsed-final")).toHaveTextContent(
      "زمان کل: 2 دقیقه",
    );
    expect(screen.getByTestId("elapsed-final")).not.toHaveTextContent(
      "ثانیه",
    );

    mocks.summary = {
      ...makeSummary(items),
      status: "failed",
      durationMs: 135_000,
    };
    rerender(<PipelinePanel onNavigate={vi.fn()} />);
    expect(screen.getByTestId("elapsed-final")).toHaveTextContent(
      "زمان کل: 2 دقیقه و 15 ثانیه",
    );
    expect(screen.getByTestId("elapsed-final")).not.toHaveTextContent(
      "متوقف شد",
    );

    mocks.summary = {
      ...makeSummary(items),
      status: "completed",
      durationMs: 45_000,
    };
    rerender(<PipelinePanel onNavigate={vi.fn()} />);
    expect(screen.getByTestId("elapsed-final")).toHaveTextContent(
      "زمان کل: 45 ثانیه",
    );
  });

  it("shows the final duration once even when a run produced no items", () => {
    mocks.items = [];
    mocks.summary = {
      ...makeSummary([]),
      durationMs: 90_000,
    };
    render(<PipelinePanel onNavigate={vi.fn()} />);

    expect(screen.getByText("نتیجه‌ای برای نمایش نیست")).toBeInTheDocument();
    expect(screen.getAllByTestId("elapsed-final")).toHaveLength(1);
    expect(screen.getByTestId("elapsed-final")).toHaveTextContent(
      "زمان کل: 1 دقیقه و 30 ثانیه",
    );
  });

  it("uses a wider responsive two-column layout with a readable sticky poster panel", async () => {
    const videoPath = "C:\\Media\\Kanata\\Kanata.no.Astra.S01E01.mkv";
    const items = [
      baseItem({
        videoPath,
        videoFileName: "Kanata.no.Astra.S01E01.mkv",
        outcome: { kind: "skipped", reason: "زیرنویس پیدا نشد" },
      }),
    ];
    mocks.items = items;
    mocks.summary = makeSummary(items);
    mocks.detectMediaIdentity.mockResolvedValue({
      title: "Kanata no Astra",
      kind: "series",
      season: 1,
      episodeCount: 1,
      episodeMin: 1,
      episodeMax: 1,
      titleSource: "filename",
    });
    render(<PipelinePanel onNavigate={vi.fn()} />);

    const layout = screen.getByTestId("pipeline-layout");
    expect(layout).toHaveClass("flex-col", "lg:flex-row", "lg:gap-6");
    const card = await screen.findByTestId("media-identity-card");
    expect(card).toHaveClass(
      "w-full",
      "max-w-[220px]",
      "self-center",
      "lg:sticky",
      "lg:w-56",
      "xl:w-60",
    );
    expect(card).toHaveAttribute("aria-label", "عنوان و پوستر");
    expect(card.nextElementSibling).toHaveClass("min-w-0", "flex-1");
    expect(screen.getByRole("button", { name: "بازگشت" })).toBeInTheDocument();
  });

  it("select-all, deselect-all, and individual lower-episode selection stay exact across updates", () => {
    const episodes = Array.from({ length: 7 }, (_, index) => {
      const ep = String(index + 1).padStart(2, "0");
      const path = `C:\\Media\\Show.S01E${ep}.mkv`;
      return baseItem({
        videoPath: path,
        videoFileName: `Show.S01E${ep}.mkv`,
        outcome: {
          kind: "synced",
          outputPath: `C:\\Media\\Show.S01E${ep}.fa.synced.srt`,
        },
      });
    });
    mocks.items = episodes;
    mocks.summary = makeSummary(episodes);
    const { rerender } = render(<PipelinePanel onNavigate={vi.fn()} />);

    const groupTools = screen.getByText("ابزارهای گروهی").closest("details");
    expect(groupTools).not.toBeNull();
    groupTools!.open = true;
    fireEvent.click(
      screen.getByRole("button", { name: "انتخاب برای هاردساب" }),
    );
    expect(screen.getByText("0 مورد انتخاب شده")).toBeInTheDocument();

    fireEvent.click(screen.getByText("نمایش بیشتر"));
    const e07 = screen.getByLabelText("انتخاب Show.S01E07.mkv برای هاردساب");
    fireEvent.click(e07);
    expect(e07).toBeChecked();
    expect(screen.getByText("1 مورد انتخاب شده")).toBeInTheDocument();
    expect(
      screen.getByLabelText("انتخاب Show.S01E06.mkv برای هاردساب"),
    ).not.toBeChecked();
    expect(
      screen.getByLabelText("انتخاب Show.S01E05.mkv برای هاردساب"),
    ).not.toBeChecked();

    // کلیک روی پخش/زیرنویس/بازکردن جزئیات نباید انتخاب را عوض کند.
    const row = e07.closest("details")!;
    fireEvent.click(within(row).getByRole("button", { name: "پخش" }));
    fireEvent.click(within(row).getByRole("button", { name: "زیرنویس" }));
    fireEvent.click(within(row).getByText("Show.S01E07.mkv"));
    expect(e07).toBeChecked();
    expect(screen.getByText("1 مورد انتخاب شده")).toBeInTheDocument();

    // به‌روزرسانی آیتم‌ها با همان runId — انتخاب همان قسمت حفظ می‌شود.
    const updated = episodes.map((entry) => ({
      ...entry,
      outcome: { kind: "softSubbed" as const, videoPath: entry.videoPath },
    }));
    mocks.items = [...updated].reverse();
    mocks.summary = makeSummary(updated);
    rerender(<PipelinePanel onNavigate={vi.fn()} />);
    expect(
      screen.getByLabelText("انتخاب Show.S01E07.mkv برای هاردساب"),
    ).toBeChecked();
    expect(screen.getByText("1 مورد انتخاب شده")).toBeInTheDocument();
    expect(
      screen.getByLabelText("انتخاب Show.S01E01.mkv برای هاردساب"),
    ).not.toBeChecked();

    const selectAll = screen.getByRole("checkbox", { name: "انتخاب همه" });
    fireEvent.click(selectAll);
    expect(selectAll).toBeChecked();
    expect(screen.getByText("7 مورد انتخاب شده")).toBeInTheDocument();
    for (const box of screen.getAllByRole("checkbox", {
      name: /برای هاردساب$/,
    })) {
      expect(box).toBeChecked();
    }

    fireEvent.click(selectAll);
    expect(selectAll).not.toBeChecked();
    expect(screen.getByText("0 مورد انتخاب شده")).toBeInTheDocument();
    for (const box of screen.getAllByRole("checkbox", {
      name: /برای هاردساب$/,
    })) {
      expect(box).not.toBeChecked();
    }
  });

  it("keeps the final elapsed time when the run is stopped", () => {
    const items = [
      baseItem({
        videoPath: "C:\\Media\\Stop.mkv",
        videoFileName: "Stop.mkv",
        outcome: { kind: "cancelled" },
      }),
    ];
    mocks.items = items;
    mocks.summary = {
      ...makeSummary(items),
      status: "cancelled",
      cancelled: true,
      durationMs: 125_000,
    };
    render(<PipelinePanel onNavigate={vi.fn()} />);
    const elapsed = screen.getByTestId("elapsed-final");
    expect(elapsed).toHaveTextContent("زمان کل");
    expect(elapsed).toHaveTextContent("2 دقیقه و 5 ثانیه");
    expect(elapsed).toHaveTextContent("متوقف شد");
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

  it("returns home from a completed result without dismissing its summary", () => {
    const items = [
      baseItem({
        videoPath: "C:\\Media\\Done.mkv",
        videoFileName: "Done.mkv",
        outcome: { kind: "softSubbed", videoPath: "C:\\Media\\Done.mkv" },
      }),
    ];
    mocks.items = items;
    mocks.summary = makeSummary(items);
    const onNavigate = vi.fn();
    render(<PipelinePanel onNavigate={onNavigate} />);

    fireEvent.click(screen.getByRole("button", { name: "بازگشت" }));
    expect(mocks.setFocus).toHaveBeenCalledWith(null);
    expect(onNavigate).toHaveBeenCalledWith("home");
    expect(mocks.dismissSummary).not.toHaveBeenCalled();
    expect(mocks.cancelPipeline).not.toHaveBeenCalled();
  });

  it("keeps Close as the explicit summary-dismiss action", () => {
    const items = [
      baseItem({
        videoPath: "C:\\Media\\Close.mkv",
        videoFileName: "Close.mkv",
        outcome: { kind: "softSubbed", videoPath: "C:\\Media\\Close.mkv" },
      }),
    ];
    mocks.items = items;
    mocks.summary = makeSummary(items);
    render(<PipelinePanel onNavigate={vi.fn()} />);

    fireEvent.click(screen.getByRole("button", { name: "بستن" }));
    expect(mocks.dismissSummary).toHaveBeenCalledTimes(1);
    expect(mocks.setFocus).toHaveBeenCalledWith(null);
    expect(mocks.cancelPipeline).not.toHaveBeenCalled();
  });

  it("keeps single-video processing free of filenames and noisy counters", () => {
    mocks.runActive = true;
    mocks.snapshot = {
      seq: 1,
      runId: "run-single",
      stage: "scanning",
      status: "running",
      total: 1,
      completed: 0,
      active: 1,
      cancelling: false,
      currentFile: "C:\\Media\\Secret.Name.mkv",
      counts: zeroCounts(),
      message: "اسکن: C:\\Media\\Secret.Name.mkv",
    };
    render(<PipelinePanel onNavigate={vi.fn()} />);

    expect(screen.getByText("بررسی ویدیوها")).toBeInTheDocument();
    expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "8");
    expect(screen.getByText("8٪")).toBeInTheDocument();
    expect(screen.queryByText(/0 از 1/)).not.toBeInTheDocument();
    expect(screen.queryByText("Secret.Name.mkv")).not.toBeInTheDocument();
    expect(screen.queryByText(/اسکن:/)).not.toBeInTheDocument();
    expect(screen.queryByText(/برای این مرحله/)).not.toBeInTheDocument();
  });

  it("shows overall stage progress for a valid single-item stage", () => {
    const snapshot: PipelineSnapshot = {
      seq: 1,
      runId: "run-single-progress",
      stage: "extracting",
      status: "running",
      total: 1,
      completed: 0,
      active: 1,
      cancelling: false,
      currentFile: "C:\\Media\\Single.mkv",
      counts: zeroCounts(),
      message: "",
      stageProgress: { completed: 0, total: 1 },
    };
    mocks.runActive = true;
    mocks.snapshot = snapshot;
    const { rerender } = render(<PipelinePanel onNavigate={vi.fn()} />);

    expect(screen.getByText("38٪")).toBeInTheDocument();
    expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "38");

    mocks.snapshot = { ...snapshot, stageProgress: { completed: 1, total: 1 } };
    rerender(<PipelinePanel onNavigate={vi.fn()} />);
    expect(screen.getByText("46٪")).toBeInTheDocument();
    expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "46");
  });

  it("does not use an invalid stage fraction and keeps the real stage floor", () => {
    mocks.runActive = true;
    mocks.snapshot = {
      seq: 1,
      runId: "run-invalid-progress",
      stage: "extracting",
      status: "running",
      total: 1,
      completed: 0,
      active: 1,
      cancelling: false,
      currentFile: null,
      counts: zeroCounts(),
      message: "",
      stageProgress: { completed: 2, total: 0 },
    };
    render(<PipelinePanel onNavigate={vi.fn()} />);

    const progress = screen.getByRole("progressbar");
    expect(progress).toHaveAttribute("aria-valuenow", "38");
    expect(progress).not.toHaveAttribute("data-stage-measurable");
    expect(screen.getByText("38٪")).toBeInTheDocument();
  });

  it("shows real stage progress and a reliable stage ETA beside it", () => {
    mocks.runActive = true;
    mocks.etaSeconds = 240;
    mocks.snapshot = {
      seq: 2,
      runId: "run-batch",
      stage: "syncing",
      status: "running",
      total: 4,
      completed: 1,
      active: 2,
      cancelling: false,
      currentFile: "C:\\Media\\Current.mkv",
      counts: zeroCounts(),
      message: "همگام‌سازی: Current.mkv",
      stageProgress: { completed: 2, total: 4 },
    };
    render(<PipelinePanel onNavigate={vi.fn()} />);

    const progress = screen.getByRole("progressbar");
    expect(progress).toHaveAttribute("aria-valuenow", "88");
    expect(progress).toHaveAttribute("data-stage-measurable", "true");
    expect(screen.getByText("88٪")).toBeInTheDocument();
    expect(screen.getByText("4 دقیقه")).toBeInTheDocument();
    expect(screen.getByText("زمان تقریبی")).toBeInTheDocument();
    expect(screen.queryByText(/برای این مرحله/)).not.toBeInTheDocument();
    const percent = screen.getByTestId("progress-percent");
    expect(percent).toHaveClass("text-[15px]");
    expect(percent).toHaveClass("text-start");
    expect(percent.parentElement).toHaveClass("gap-1.5");
    expect(percent.parentElement).toContainElement(progress);
    expect(screen.getByText("2 ویدیو هم‌زمان")).toBeInTheDocument();
    expect(screen.queryByText(/1 از 4/)).not.toBeInTheDocument();
  });

  it("shows a clearly labeled previous-run estimate when stage ETA is unavailable", () => {
    mocks.runActive = true;
    mocks.priorRunEta = { seconds: 180, source: "previousRun" };
    mocks.snapshot = {
      seq: 1,
      runId: "run-history-eta",
      stage: "scanning",
      status: "running",
      total: 1,
      completed: 0,
      active: 1,
      cancelling: false,
      currentFile: "C:\\Media\\Known.mkv",
      counts: zeroCounts(),
      message: "",
    };
    render(<PipelinePanel onNavigate={vi.fn()} />);

    expect(screen.getByText("زمان تقریبی")).toBeInTheDocument();
    expect(screen.getByText("بر اساس اجرای قبلی")).toBeInTheDocument();
    expect(screen.getByText("3 دقیقه")).toBeInTheDocument();
    expect(screen.queryByText(/برای کل پردازش/)).not.toBeInTheDocument();
  });

  it("keeps the stop action to the right of back in the RTL visual order", () => {
    mocks.runActive = true;
    mocks.snapshot = {
      seq: 1,
      runId: "run-order",
      stage: "syncing",
      status: "running",
      total: 2,
      completed: 1,
      active: 1,
      cancelling: false,
      currentFile: "C:\\Media\\Order.mkv",
      counts: zeroCounts(),
      message: "",
    };
    render(<PipelinePanel onNavigate={vi.fn()} />);

    const stop = screen.getByRole("button", { name: "توقف" });
    const back = screen.getByRole("button", { name: "بازگشت" });
    expect(
      stop.compareDocumentPosition(back) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    const arrow = screen.getByTestId("back-arrow");
    expect(arrow).toHaveClass("lucide-arrow-left");
    expect(back.querySelector(".lucide-arrow-right")).toBeNull();
    expect(back).toHaveAccessibleName("بازگشت");
    expect(back).toHaveAttribute(
      "title",
      "بازگشت به خانه — پردازش در پس‌زمینه ادامه می‌یابد",
    );
    expect(stop).toHaveAccessibleName("توقف");
    expect(stop).toHaveAttribute(
      "title",
      "توقف پردازش — فایل‌های اصلی دست‌نخورده می‌مانند",
    );

    fireEvent.click(stop);
    expect(mocks.cancelPipeline).toHaveBeenCalledTimes(1);
  });

  it("keeps actionable errors visible while processing", () => {
    mocks.runActive = true;
    mocks.actionError = "خطای واقعی توقف پردازش";
    mocks.snapshot = {
      seq: 1,
      runId: "run-error",
      stage: "syncing",
      status: "running",
      total: 2,
      completed: 1,
      active: 1,
      cancelling: false,
      currentFile: null,
      counts: zeroCounts(),
      message: "",
    };
    render(<PipelinePanel onNavigate={vi.fn()} />);

    expect(screen.getByText("خطای واقعی توقف پردازش")).toBeInTheDocument();
  });

  it("labels a SoftSubbed result as an in-video subtitle, not a sidecar", () => {
    const items = [
      baseItem({
        videoPath: "C:\\Media\\Inside.mkv",
        videoFileName: "Inside.mkv",
        outcome: { kind: "softSubbed", videoPath: "C:\\Media\\Inside.mkv" },
      }),
    ];
    mocks.items = items;
    mocks.summary = makeSummary(items);
    render(<PipelinePanel onNavigate={vi.fn()} />);

    expect(screen.getByText("آماده")).toBeInTheDocument();
    expect(
      screen.getByText("زیرنویس داخل ویدیو قرار گرفته است."),
    ).toBeInTheDocument();
    expect(screen.queryByText("زیرنویس کنار فایل")).not.toBeInTheDocument();
  });

  it("does not repeat a one-video count in the completed results header", () => {
    const items = [
      baseItem({
        videoPath: "C:\\Media\\Only.mkv",
        videoFileName: "Only.mkv",
        outcome: { kind: "synced", outputPath: "C:\\Media\\Only.fa.srt" },
      }),
    ];
    mocks.items = items;
    mocks.summary = makeSummary(items);
    render(<PipelinePanel onNavigate={vi.fn()} />);

    expect(screen.queryByText("1 ویدیو")).not.toBeInTheDocument();
    expect(screen.getByText("نتایج پردازش")).toBeInTheDocument();
  });

  it("attaches an imported ZIP subtitle directly without restarting the pipeline", async () => {
    const videoPath = "C:\\Media\\NeedsSub.S01E01.mkv";
    const items = [
      baseItem({
        videoPath,
        videoFileName: "NeedsSub.S01E01.mkv",
        outcome: { kind: "skipped", reason: "زیرنویس پیدا نشد" },
        recovery: {
          internetSearch: false,
          importSubtitle: true,
          message: "زیرنویس فارسی اضافه کنید.",
        },
      }),
    ];
    mocks.attachImportedSubtitles.mockResolvedValue({
      items: [
        {
          videoPath,
          videoFileName: "NeedsSub.S01E01.mkv",
          status: "attached",
          placedPath: "C:\\Media\\NeedsSub.S01E01.srt",
          sourceLabel: "subs.zip:NeedsSub.S01E01.fa.srt",
        },
      ],
    });
    mocks.items = items;
    mocks.summary = makeSummary(items);
    render(<PipelinePanel onNavigate={vi.fn()} />);

    fireEvent.click(screen.getByRole("button", { name: "افزودن زیرنویس" }));
    fireEvent.click(screen.getByRole("button", { name: "انتخاب فایل یا ZIP" }));

    await waitFor(() =>
      expect(mocks.attachImportedSubtitles).toHaveBeenCalledWith(
        [videoPath],
        ["C:\\subs.zip"],
        null,
      ),
    );
    expect(mocks.startPipeline).not.toHaveBeenCalled();
    expect(mocks.applyImportedSubtitle).toHaveBeenCalledWith(videoPath, {
      outputPath: "C:\\Media\\NeedsSub.S01E01.srt",
      sourceLabel: "subs.zip:NeedsSub.S01E01.fa.srt",
    });
  });

  it("requires explicit selection when imported ZIP subtitles are ambiguous", async () => {
    const videoPath = "C:\\Media\\NeedsSub.S01E01.mkv";
    const items = [
      baseItem({
        videoPath,
        videoFileName: "NeedsSub.S01E01.mkv",
        outcome: { kind: "skipped", reason: "زیرنویس پیدا نشد" },
        recovery: {
          internetSearch: false,
          importSubtitle: true,
          message: "زیرنویس فارسی اضافه کنید.",
        },
      }),
    ];
    mocks.attachImportedSubtitles
      .mockResolvedValueOnce({
        items: [
          {
            videoPath,
            videoFileName: "NeedsSub.S01E01.mkv",
            status: "ambiguous",
            candidates: ["subs.zip:1080p.fa.srt", "subs.zip:720p.fa.srt"],
            reason: "دو زیرنویس هم‌قسمت پیدا شد.",
          },
        ],
      })
      .mockResolvedValueOnce({
        items: [
          {
            videoPath,
            videoFileName: "NeedsSub.S01E01.mkv",
            status: "attached",
            placedPath: "C:\\Media\\NeedsSub.S01E01.srt",
            sourceLabel: "subs.zip:720p.fa.srt",
          },
        ],
      });
    mocks.items = items;
    mocks.summary = makeSummary(items);
    render(<PipelinePanel onNavigate={vi.fn()} />);

    fireEvent.click(screen.getByRole("button", { name: "افزودن زیرنویس" }));
    fireEvent.click(screen.getByRole("button", { name: "انتخاب فایل یا ZIP" }));
    expect(await screen.findByText("دو زیرنویس هم‌قسمت پیدا شد.")).toBeInTheDocument();
    fireEvent.click(screen.getByText("subs.zip:720p.fa.srt"));
    fireEvent.click(
      screen.getByRole("button", { name: "افزودن زیرنویس انتخاب‌شده" }),
    );

    await waitFor(() =>
      expect(mocks.attachImportedSubtitles).toHaveBeenLastCalledWith(
        [videoPath],
        ["C:\\subs.zip"],
        "subs.zip:720p.fa.srt",
      ),
    );
    expect(mocks.applyImportedSubtitle).toHaveBeenCalledWith(videoPath, {
      outputPath: "C:\\Media\\NeedsSub.S01E01.srt",
      sourceLabel: "subs.zip:720p.fa.srt",
    });
    expect(mocks.startPipeline).not.toHaveBeenCalled();
  });

  it("shows Retry only for failed items and calls the scoped retry API", async () => {
    const failedPath = "C:\\Media\\Failed.S01E01.mkv";
    const syncedPath = "C:\\Media\\Good.S01E01.mkv";
    const items = [
      baseItem({
        videoPath: syncedPath,
        videoFileName: "Good.S01E01.mkv",
        outcome: { kind: "synced", outputPath: "C:\\Media\\Good.S01E01.srt" },
      }),
      baseItem({
        videoPath: failedPath,
        videoFileName: "Failed.S01E01.mkv",
        outcome: { kind: "failed", reason: "دانلود ناموفق بود" },
      }),
    ];
    mocks.items = items;
    mocks.summary = makeSummary(items);
    render(<PipelinePanel onNavigate={vi.fn()} />);

    const retryButtons = screen.getAllByRole("button", { name: "تلاش دوباره" });
    expect(retryButtons).toHaveLength(1);
    fireEvent.click(retryButtons[0]);
    await waitFor(() =>
      expect(mocks.retryFailedItem).toHaveBeenCalledTimes(1),
    );
    expect(mocks.retryFailedItem).toHaveBeenCalledWith(failedPath);
    expect(mocks.startPipeline).not.toHaveBeenCalled();
  });

  it("shows title early and then resolves the poster without blocking the run", async () => {
    const videoPath = "C:\\Media\\Kanata\\E01@nimeCityDram.Kanata no Astra.mkv";
    const items = [
      baseItem({
        videoPath,
        videoFileName: "E01@nimeCityDram.Kanata no Astra.mkv",
        outcome: { kind: "skipped", reason: "زیرنویس پیدا نشد" },
      }),
    ];
    mocks.items = items;
    mocks.summary = makeSummary(items);
    mocks.detectMediaIdentity.mockResolvedValue({
      title: "Kanata no Astra",
      kind: "series",
      season: 1,
      episodeCount: 1,
      episodeMin: 1,
      episodeMax: 1,
      titleSource: "filename",
    });
    const posterControl: { resolve?: (value: MediaPoster) => void } = {};
    mocks.resolveMediaPoster.mockReturnValue(
      new Promise<MediaPoster>((resolve) => {
        posterControl.resolve = resolve;
      }),
    );
    render(<PipelinePanel onNavigate={vi.fn()} />);

    // عنوان باید فوراً (پیش از پوستر) دیده شود و جایگزین پوستر فعال باشد.
    expect(await screen.findByTestId("media-title")).toHaveTextContent(
      "Kanata no Astra",
    );
    expect(screen.getByTestId("media-poster-fallback")).toBeInTheDocument();
    expect(screen.queryByTestId("media-poster-image")).not.toBeInTheDocument();

    posterControl.resolve?.({
      available: true,
      posterDataUrl: "data:image/jpeg;base64,AAAA",
      source: "anilist",
      matchedTitle: "Kanata no Astra",
    });
    await waitFor(() =>
      expect(screen.getByTestId("media-poster-image")).toBeInTheDocument(),
    );
    expect(screen.getByTestId("media-title")).toHaveTextContent(
      "Kanata no Astra",
    );
  });

  it("keeps the detected title and graceful poster fallback when metadata is offline", async () => {
    const videoPath = "C:\\Media\\Fight.Club.1999.1080p.HardSub.ZarFilm.mp4";
    const items = [
      baseItem({
        videoPath,
        videoFileName: "Fight.Club.1999.1080p.HardSub.ZarFilm.mp4",
        outcome: { kind: "failed", reason: "خطای تست" },
      }),
    ];
    mocks.items = items;
    mocks.summary = makeSummary(items);
    mocks.detectMediaIdentity.mockResolvedValue({
      title: "Fight Club",
      kind: "movie",
      year: 1999,
      episodeCount: 1,
      titleSource: "filename",
    });
    mocks.resolveMediaPoster.mockResolvedValue({
      available: false,
      source: "none",
      message: "پوستر از منبع آنلاین در دسترس نبود؛ عنوان از نام فایل نمایش داده شد.",
    });
    render(<PipelinePanel onNavigate={vi.fn()} />);

    expect(await screen.findByTestId("media-title")).toHaveTextContent(
      "Fight Club",
    );
    expect(screen.getByTestId("media-poster-fallback")).toBeInTheDocument();
    expect(
      screen.getByTestId("media-poster-fallback-message"),
    ).toHaveTextContent("پوستر از منبع آنلاین در دسترس نبود");
    expect(screen.getByTestId("elapsed-final")).toBeInTheDocument();
  });

  it("applies matching subtitles to all episodes and confirms only ambiguous mappings", async () => {
    const e1 = "C:\\Media\\BatchShow.S01E01.mkv";
    const e2 = "C:\\Media\\BatchShow.S01E02.mkv";
    const items = [
      baseItem({
        videoPath: e1,
        videoFileName: "BatchShow.S01E01.mkv",
        outcome: { kind: "skipped", reason: "زیرنویس پیدا نشد" },
        recovery: {
          internetSearch: false,
          importSubtitle: true,
          message: "زیرنویس فارسی اضافه کنید.",
        },
      }),
      baseItem({
        videoPath: e2,
        videoFileName: "BatchShow.S01E02.mkv",
        outcome: { kind: "skipped", reason: "زیرنویس پیدا نشد" },
        recovery: {
          internetSearch: false,
          importSubtitle: true,
          message: "زیرنویس فارسی اضافه کنید.",
        },
      }),
    ];
    const firstResult: SubtitleImportItem[] = [
      {
        videoPath: e1,
        videoFileName: "BatchShow.S01E01.mkv",
        status: "attached",
        placedPath: "C:\\Media\\BatchShow.S01E01.srt",
        sourceLabel: "pack.zip:BatchShow.S01E01.fa.srt",
      },
      {
        videoPath: e2,
        videoFileName: "BatchShow.S01E02.mkv",
        status: "ambiguous",
        candidates: [
          "pack.zip:BatchShow.S01E02.720p.fa.srt",
          "pack.zip:BatchShow.S01E02.1080p.fa.srt",
        ],
        reason: "دو زیرنویس هم‌قسمت پیدا شد.",
      },
    ];
    mocks.attachImportedSubtitles
      .mockResolvedValueOnce({ items: firstResult })
      .mockResolvedValueOnce({
        items: [
          {
            videoPath: e2,
            videoFileName: "BatchShow.S01E02.mkv",
            status: "attached",
            placedPath: "C:\\Media\\BatchShow.S01E02.srt",
            sourceLabel: "pack.zip:BatchShow.S01E02.1080p.fa.srt",
          },
        ],
      });
    mocks.items = items;
    mocks.summary = makeSummary(items);
    render(<PipelinePanel onNavigate={vi.fn()} />);

    fireEvent.click(
      screen.getByRole("button", { name: /افزودن زیرنویس به همه/ }),
    );
    expect(screen.getByRole("dialog")).toHaveAttribute(
      "aria-label",
      "افزودن گروهی زیرنویس",
    );
    fireEvent.click(screen.getByRole("button", { name: "انتخاب فایل یا ZIP" }));

    await waitFor(() =>
      expect(mocks.attachImportedSubtitles).toHaveBeenCalledWith(
        [e1, e2],
        ["C:\\subs.zip"],
        null,
      ),
    );
    expect(await screen.findByTestId("batch-import-results")).toBeInTheDocument();
    expect(screen.getByText("متصل شد")).toBeInTheDocument();
    expect(screen.getByText("نیازمند تأیید")).toBeInTheDocument();
    expect(mocks.applyImportedSubtitle).toHaveBeenCalledWith(e1, {
      outputPath: "C:\\Media\\BatchShow.S01E01.srt",
      sourceLabel: "pack.zip:BatchShow.S01E01.fa.srt",
    });
    expect(mocks.applyImportedSubtitle).not.toHaveBeenCalledWith(
      e2,
      expect.anything(),
    );
    // تا کاندیدای مبهم انتخاب نشود دکمهٔ تأیید غیرفعال است.
    const confirmButton = screen.getByRole("button", { name: "تأیید موارد مبهم" });
    expect(confirmButton).toBeDisabled();
    fireEvent.click(screen.getByText("pack.zip:BatchShow.S01E02.1080p.fa.srt"));
    expect(confirmButton).not.toBeDisabled();
    fireEvent.click(confirmButton);

    await waitFor(() =>
      expect(mocks.attachImportedSubtitles).toHaveBeenLastCalledWith(
        [e2],
        ["C:\\subs.zip"],
        "pack.zip:BatchShow.S01E02.1080p.fa.srt",
      ),
    );
    expect(mocks.applyImportedSubtitle).toHaveBeenCalledWith(e2, {
      outputPath: "C:\\Media\\BatchShow.S01E02.srt",
      sourceLabel: "pack.zip:BatchShow.S01E02.1080p.fa.srt",
    });
    await waitFor(() =>
      expect(screen.queryByRole("button", { name: "تأیید موارد مبهم" })).not.toBeInTheDocument(),
    );
    expect(mocks.startPipeline).not.toHaveBeenCalled();
  });

  it("shows the global recovery panel above results when every video lacks a usable subtitle", async () => {
    const items = [
      baseItem({
        videoPath: "C:\\Media\\Show.S01E01.mkv",
        videoFileName: "Show.S01E01.mkv",
        outcome: { kind: "failed", reason: "پیدا نشد" },
        recovery: {
          internetSearch: true,
          importSubtitle: true,
          message: "زیرنویس پیدا نشد",
        },
      }),
      baseItem({
        videoPath: "C:\\Media\\Show.S01E02.mkv",
        videoFileName: "Show.S01E02.mkv",
        outcome: { kind: "failed", reason: "پیدا نشد" },
        recovery: {
          internetSearch: true,
          importSubtitle: true,
          message: "زیرنویس پیدا نشد",
        },
      }),
    ];
    mocks.items = items;
    mocks.summary = makeSummary(items);
    render(<PipelinePanel onNavigate={vi.fn()} />);

    const panel = screen.getByTestId("global-recovery-panel");
    const results = screen.getByText("نتایج پردازش");
    expect(
      panel.compareDocumentPosition(results) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    fireEvent.change(screen.getByTestId("global-recovery-search-target"), {
      target: { value: "C:\\Media\\Show.S01E02.mkv" },
    });
    fireEvent.click(screen.getByTestId("global-recovery-search"));
    await waitFor(() =>
      expect(mocks.openInternetSearch).toHaveBeenCalledWith(
        "C:\\Media\\Show.S01E02.mkv",
      ),
    );
  });

  it("reuses batch import and ambiguity confirmation from the global recovery panel", async () => {
    const e1 = "C:\\Media\\Show.S01E01.mkv";
    const e2 = "C:\\Media\\Show.S01E02.mkv";
    const items = [
      baseItem({
        videoPath: e1,
        videoFileName: "Show.S01E01.mkv",
        outcome: { kind: "failed", reason: "پیدا نشد" },
        recovery: {
          internetSearch: true,
          importSubtitle: true,
          message: "زیرنویس پیدا نشد",
        },
      }),
      baseItem({
        videoPath: e2,
        videoFileName: "Show.S01E02.mkv",
        outcome: { kind: "failed", reason: "پیدا نشد" },
        recovery: {
          internetSearch: true,
          importSubtitle: true,
          message: "زیرنویس پیدا نشد",
        },
      }),
    ];
    mocks.items = items;
    mocks.summary = makeSummary(items);
    mocks.attachImportedSubtitles.mockResolvedValueOnce({
      items: [
        {
          videoPath: e1,
          videoFileName: "Show.S01E01.mkv",
          status: "attached",
          placedPath: "C:\\Media\\Show.S01E01.srt",
          sourceLabel: "pack.zip:Show.S01E01.fa.srt",
        },
        {
          videoPath: e2,
          videoFileName: "Show.S01E02.mkv",
          status: "ambiguous",
          candidates: ["pack.zip:Show.S01E02.720p.fa.srt", "pack.zip:Show.S01E02.1080p.fa.srt"],
          reason: "دو زیرنویس هم‌قسمت پیدا شد.",
        },
      ],
    });
    render(<PipelinePanel onNavigate={vi.fn()} />);

    fireEvent.click(screen.getByTestId("global-recovery-import"));
    expect(screen.getByRole("dialog")).toHaveAttribute(
      "aria-label",
      "افزودن گروهی زیرنویس",
    );
    fireEvent.click(screen.getByRole("button", { name: "انتخاب فایل یا ZIP" }));
    await waitFor(() =>
      expect(mocks.attachImportedSubtitles).toHaveBeenCalledWith(
        [e1, e2],
        ["C:\\subs.zip"],
        null,
      ),
    );
    expect(await screen.findByTestId("batch-import-results")).toHaveTextContent(
      "نیازمند تأیید",
    );
    expect(mocks.applyImportedSubtitle).toHaveBeenCalledWith(e1, {
      outputPath: "C:\\Media\\Show.S01E01.srt",
      sourceLabel: "pack.zip:Show.S01E01.fa.srt",
    });
    expect(mocks.applyImportedSubtitle).not.toHaveBeenCalledWith(
      e2,
      expect.anything(),
    );
    expect(
      screen.getByRole("button", { name: "تأیید موارد مبهم" }),
    ).toBeDisabled();
  });

  it("preserves conflict files in global batch import without applying them as imported outcomes", async () => {
    const e1 = "C:\\Media\\Show.S01E01.mkv";
    const e2 = "C:\\Media\\Show.S01E02.mkv";
    const items = [
      baseItem({
        videoPath: e1,
        videoFileName: "Show.S01E01.mkv",
        outcome: { kind: "failed", reason: "پیدا نشد" },
        recovery: {
          internetSearch: true,
          importSubtitle: true,
          message: "زیرنویس پیدا نشد",
        },
      }),
      baseItem({
        videoPath: e2,
        videoFileName: "Show.S01E02.mkv",
        outcome: { kind: "failed", reason: "پیدا نشد" },
        recovery: {
          internetSearch: true,
          importSubtitle: true,
          message: "زیرنویس پیدا نشد",
        },
      }),
    ];
    mocks.items = items;
    mocks.summary = makeSummary(items);
    mocks.attachImportedSubtitles.mockResolvedValueOnce({
      items: [
        {
          videoPath: e1,
          videoFileName: "Show.S01E01.mkv",
          status: "attached",
          placedPath: "C:\\Media\\Show.S01E01.srt",
          sourceLabel: "pack.zip:Show.S01E01.fa.srt",
        },
        {
          videoPath: e2,
          videoFileName: "Show.S01E02.mkv",
          status: "conflict",
          placedPath: "C:\\Media\\Show.S01E02.srt",
          sourceLabel: "pack.zip:Show.S01E02.fa.srt",
          reason: "فایل موجود حفظ شد؛ بازنویسی نشد.",
        },
      ],
    });
    render(<PipelinePanel onNavigate={vi.fn()} />);
    fireEvent.click(screen.getByTestId("global-recovery-import"));
    fireEvent.click(screen.getByRole("button", { name: "انتخاب فایل یا ZIP" }));
    await waitFor(() =>
      expect(mocks.attachImportedSubtitles).toHaveBeenCalledWith(
        [e1, e2],
        ["C:\\subs.zip"],
        null,
      ),
    );
    expect(await screen.findByTestId("batch-import-results")).toHaveTextContent(
      "تعارض/ناموفق: 1",
    );
    expect(screen.getByText("فایل موجود حفظ شد؛ بازنویسی نشد.")).toBeInTheDocument();
    expect(mocks.applyImportedSubtitle).toHaveBeenCalledWith(e1, expect.any(Object));
    expect(mocks.applyImportedSubtitle).not.toHaveBeenCalledWith(e2, expect.anything());
  });

  it("keeps per-row recovery without a duplicate global panel for partial batches", () => {
    const items = [
      baseItem({
        videoPath: "C:\\Media\\Show.S01E01.mkv",
        videoFileName: "Show.S01E01.mkv",
        outcome: { kind: "synced", outputPath: "C:\\Media\\Show.S01E01.srt" },
      }),
      baseItem({
        videoPath: "C:\\Media\\Show.S01E02.mkv",
        videoFileName: "Show.S01E02.mkv",
        outcome: { kind: "failed", reason: "پیدا نشد" },
        recovery: {
          internetSearch: true,
          importSubtitle: true,
          message: "زیرنویس این قسمت پیدا نشد",
        },
      }),
    ];
    mocks.items = items;
    mocks.summary = makeSummary(items);
    render(<PipelinePanel onNavigate={vi.fn()} />);

    expect(screen.queryByTestId("global-recovery-panel")).not.toBeInTheDocument();
    expect(screen.getByText("زیرنویس این قسمت پیدا نشد")).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "افزودن زیرنویس" }),
    ).toBeInTheDocument();
  });

  it("offers the appearance editor after successful completion and marks hardsub as non-editable", () => {
    const items = [
      baseItem({
        videoPath: "C:\\Media\\Show.S01E01.mkv",
        videoFileName: "Show.S01E01.mkv",
        outcome: { kind: "synced", outputPath: "C:\\Media\\Show.S01E01.srt" },
      }),
      baseItem({
        videoPath: "C:\\Media\\Show.S01E02.mkv",
        videoFileName: "Show.S01E02.mkv",
        outcome: { kind: "hardsubbed" },
      }),
    ];
    mocks.items = items;
    mocks.summary = makeSummary(items);
    render(<PipelinePanel onNavigate={vi.fn()} />);

    expect(screen.getByTestId("open-subtitle-appearance")).toBeVisible();
    expect(screen.getByTestId("hardsub-appearance-locked")).toHaveTextContent(
      "قابل تغییر نیست",
    );
    expect(screen.getAllByTestId("hardsub-appearance-locked")).toHaveLength(1);
  });

  it("does not show the appearance action while a run is active or after failure", () => {
    mocks.runActive = true;
    mocks.snapshot = {
      seq: 1,
      runId: "run-active",
      stage: "syncing",
      status: "running",
      total: 1,
      completed: 0,
      active: 1,
      cancelling: false,
      currentFile: "C:\\Media\\A.mkv",
      counts: zeroCounts(),
      message: "",
    };
    const { rerender } = render(<PipelinePanel onNavigate={vi.fn()} />);
    expect(screen.queryByTestId("open-subtitle-appearance")).not.toBeInTheDocument();

    mocks.runActive = false;
    mocks.snapshot = null;
    const items = [
      baseItem({
        videoPath: "C:\\Media\\A.mkv",
        videoFileName: "A.mkv",
        outcome: { kind: "failed", reason: "خطا" },
      }),
    ];
    mocks.items = items;
    mocks.summary = { ...makeSummary(items), status: "failed" };
    rerender(<PipelinePanel onNavigate={vi.fn()} />);
    expect(screen.queryByTestId("open-subtitle-appearance")).not.toBeInTheDocument();
  });

  it("shows a clear group-level HardSub summary when later episodes inherit group provenance", () => {
    const items = [
      baseItem({
        videoPath: "C:\\Media\\Overlord\\S02E01.mkv",
        videoFileName: "Overlord.II.S02E01.1080p.WEB-DL.Film2Media.mkv",
        outcome: { kind: "hardsubbed" },
        hardsubProvenance: "ocr",
      }),
      baseItem({
        videoPath: "C:\\Media\\Overlord\\S02E04.mkv",
        videoFileName: "Overlord.II.S02E04.1080p.WEB-DL.Film2Media.mkv",
        outcome: { kind: "hardsubbed" },
        hardsubProvenance: "group",
      }),
      baseItem({
        videoPath: "C:\\Media\\Overlord\\S02E05.mkv",
        videoFileName: "Overlord.II.S02E05.1080p.WEB-DL.Film2Media.mkv",
        outcome: { kind: "hardsubbed" },
        hardsubProvenance: "group",
      }),
    ];
    mocks.items = items;
    mocks.summary = makeSummary(items);
    render(<PipelinePanel onNavigate={vi.fn()} />);

    const banner = screen.getByTestId("hardsub-group-banner");
    expect(banner).toHaveTextContent("تشخیص گروهی هاردساب");
    expect(banner).toHaveTextContent("سه قسمت اول");
    expect(banner).toHaveTextContent("2 قسمت دیگر");
    expect(screen.getAllByTestId("hardsub-group-provenance")).toHaveLength(2);
    expect(
      screen.getAllByTestId("hardsub-group-provenance")[0],
    ).toHaveTextContent("سه نمونهٔ مستقل");
  });
});
