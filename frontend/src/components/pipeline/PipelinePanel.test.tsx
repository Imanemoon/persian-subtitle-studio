import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { SubtitleImportResult } from "../../lib/api";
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
  applyImportedSubtitle: vi.fn(),
  attachImportedSubtitles: vi.fn(async (): Promise<SubtitleImportResult> => ({ items: [] })),
  pickSubtitleSources: vi.fn(async () => ["C:\\subs.zip"] as string[] | null),
  pickSubtitleFolder: vi.fn(async () => null as string | null),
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
    applyImportedSubtitle: mocks.applyImportedSubtitle,
    resolveDecision: mocks.resolveDecision,
    cancelPipeline: mocks.cancelPipeline,
    dismissSummary: mocks.dismissSummary,
  }),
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
    openInternetSearch: vi.fn(async () => ({
      query: "q",
      launched: true,
      message: "ok",
    })),
    planHardsub: vi.fn(async () => ({ encoder: "cpu", items: [], skipped: [] })),
    resetSubtitle: vi.fn(async () => {}),
    attachImportedSubtitles: mocks.attachImportedSubtitles,
    pickSubtitleSources: mocks.pickSubtitleSources,
    pickSubtitleFolder: mocks.pickSubtitleFolder,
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

    expect(screen.getAllByText("2 ویدیو")).toHaveLength(1);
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

    expect(screen.getByText("31٪")).toBeInTheDocument();
    expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "31");

    mocks.snapshot = { ...snapshot, stageProgress: { completed: 1, total: 1 } };
    rerender(<PipelinePanel onNavigate={vi.fn()} />);
    expect(screen.getByText("38٪")).toBeInTheDocument();
    expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "38");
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
    expect(progress).toHaveAttribute("aria-valuenow", "31");
    expect(progress).not.toHaveAttribute("data-stage-measurable");
    expect(screen.getByText("31٪")).toBeInTheDocument();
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

    expect(screen.getByText("زیرنویس داخل ویدیو")).toBeInTheDocument();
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
});
