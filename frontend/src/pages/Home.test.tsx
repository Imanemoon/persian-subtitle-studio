import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ScanSummary, Settings, VideoEntry } from "../types";
import type { PipelineSnapshot, PipelineSummary } from "../types/pipeline";
import { Home } from "./Home";

const mocks = vi.hoisted(() => {
  const setFocus = vi.fn();
  const startPipeline = vi.fn(async (_paths: string[]) => true);
  const checkHistoryPrecheck = vi.fn(async (_paths: string[]) => [] as never[]);
  const classifyDroppedPaths = vi.fn(async (_paths: string[]) => ({
    videos: [] as string[],
    folders: [] as string[],
    rejected: [] as Array<{ path: string; reason: string }>,
  }));
  const pickVideos = vi.fn(async () => null as string[] | null);
  const pickFolder = vi.fn(async () => null as string | null);
  const getLibrary = vi.fn(async () => [] as VideoEntry[]);
  const saveSettings = vi.fn(async (settings: Settings) => settings);
  const reloadSettings = vi.fn(async () => {});
  const startScan = vi.fn(async (_root: string) => {});
  const stopScan = vi.fn(async () => {});
  return {
    setFocus,
    startPipeline,
    checkHistoryPrecheck,
    classifyDroppedPaths,
    pickVideos,
    pickFolder,
    getLibrary,
    saveSettings,
    startScan,
    stopScan,
    dropHandler: null as ((paths: string[]) => void) | null,
    scanDone: null as ((event: { payload: ScanSummary }) => void) | null,
    taskFocus: {
      focus: null as "pipeline" | null,
    },
    appData: {
      setFolderSelection: vi.fn(),
      setFileSelection: vi.fn(),
      clearSelection: vi.fn(),
      scanning: false,
      progress: null,
      startScan,
      stopScan,
      settings: null as Settings | null,
      reloadSettings,
    },
    pipeline: {
      snapshot: null as PipelineSnapshot | null,
      runActive: false,
      summary: null as PipelineSummary | null,
      items: [],
      busy: false,
      startPipeline,
      actionError: null as string | null,
      clearActionError: vi.fn(),
    },
  };
});

vi.mock("../hooks/useAppData", () => ({
  useAppData: () => mocks.appData,
}));

vi.mock("../hooks/usePipeline", () => ({
  usePipeline: () => mocks.pipeline,
}));

vi.mock("../hooks/useHardsub", () => ({
  useHardsub: () => ({ runActive: false, snapshot: null, summary: null }),
}));

vi.mock("../hooks/useTaskFocus", () => ({
  useTaskFocus: () => ({
    focus: mocks.taskFocus.focus,
    setFocus: mocks.setFocus,
  }),
}));

vi.mock("../hooks/useNativeFileDrop", () => ({
  useNativeFileDrop: (handler: (paths: string[]) => void) => {
    mocks.dropHandler = handler;
    return false;
  },
}));

vi.mock("../lib/api", () => ({
  api: {
    classifyDroppedPaths: mocks.classifyDroppedPaths,
    checkHistoryPrecheck: mocks.checkHistoryPrecheck,
    pickVideos: mocks.pickVideos,
    pickFolder: mocks.pickFolder,
    getLibrary: mocks.getLibrary,
    saveSettings: mocks.saveSettings,
  },
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(
    async (
      name: string,
      handler: (event: { payload: ScanSummary }) => void,
    ) => {
      if (name === "scan:done") mocks.scanDone = handler;
      return () => {};
    },
  ),
}));

vi.mock("../components/hardsub/HardsubPanel", () => ({
  HardsubPanel: () => null,
}));

vi.mock("../components/cinema/CinemaCorner", () => ({
  CinemaCorner: () => <div data-testid="cinema-corner-mock" />,
}));

function scanSummary(root: string): ScanSummary {
  return {
    root,
    dirsScanned: 1,
    filesSeen: 1,
    videoCount: 1,
    excludedDirHits: 0,
    parseFailed: 0,
    withFaSidecar: 0,
    withAnySidecar: 0,
    durationMs: 10,
    cancelled: false,
  };
}

function completedSummary(): PipelineSummary {
  return {
    runId: "completed-run",
    status: "completed",
    cancelled: false,
    counts: {
      analyzed: 0,
      extracted: 0,
      downloaded: 0,
      archivesPlaced: 0,
      synced: 0,
      softsubbed: 1,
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
    items: [],
    invalidSelections: [],
    stagedPaths: [],
    warnings: [],
    durationMs: 1000,
    ephemeral: false,
  };
}

function renderHome() {
  return render(<Home onNavigate={vi.fn()} />);
}

async function drop(paths: string[]) {
  await act(async () => {
    mocks.dropHandler?.(paths);
  });
}

describe("Home intake", () => {
  beforeEach(() => {
    mocks.dropHandler = null;
    mocks.scanDone = null;
    mocks.taskFocus.focus = null;
    mocks.pipeline.snapshot = null;
    mocks.pipeline.runActive = false;
    mocks.pipeline.busy = false;
    mocks.pipeline.summary = null;
    mocks.pipeline.actionError = null;
    mocks.appData.scanning = false;
    mocks.appData.settings = null;
    mocks.startPipeline.mockResolvedValue(true);
    mocks.checkHistoryPrecheck.mockResolvedValue([]);
    mocks.classifyDroppedPaths.mockResolvedValue({
      videos: [],
      folders: [],
      rejected: [],
    });
    mocks.pickVideos.mockResolvedValue(null);
    mocks.pickFolder.mockResolvedValue(null);
    mocks.getLibrary.mockResolvedValue([]);
    mocks.saveSettings.mockImplementation(async (settings) => settings);
    mocks.appData.reloadSettings.mockResolvedValue();
    vi.clearAllMocks();
  });

  it("defaults the home preset to recommended and persists a selection", async () => {
    const settings = { processingPreset: "recommended" } as Settings;
    mocks.appData.settings = settings;
    mocks.saveSettings.mockResolvedValue({
      ...settings,
      processingPreset: "localOnly",
    });
    renderHome();

    expect(screen.getByRole("radio", { name: /پیشنهادی/ })).toBeChecked();
    fireEvent.click(screen.getByRole("radio", { name: /فقط لوکال/ }));

    await waitFor(() => {
      expect(mocks.saveSettings).toHaveBeenCalledWith({
        ...settings,
        processingPreset: "localOnly",
      });
    });
    expect(mocks.appData.reloadSettings).toHaveBeenCalled();
  });

  it("accepts multiple dropped video files and starts one processing run", async () => {
    mocks.classifyDroppedPaths.mockResolvedValue({
      videos: ["C:\\Media\\A.mkv", "C:\\Media\\B.mp4"],
      folders: [],
      rejected: [],
    });
    renderHome();
    await waitFor(() => expect(mocks.dropHandler).not.toBeNull());

    await drop(["C:\\Media\\A.mkv", "C:\\Media\\B.mp4"]);

    expect(mocks.classifyDroppedPaths).toHaveBeenCalledWith([
      "C:\\Media\\A.mkv",
      "C:\\Media\\B.mp4",
    ]);
    await waitFor(() =>
      expect(mocks.startPipeline).toHaveBeenCalledWith([
        "C:\\Media\\A.mkv",
        "C:\\Media\\B.mp4",
      ]),
    );
    expect(mocks.setFocus).toHaveBeenCalledWith("pipeline");
    expect(
      screen.getByText("2 ویدیو به پردازش اضافه شد."),
    ).toBeInTheDocument();
  });

  it("deduplicates paths before starting and never starts twice for one batch", async () => {
    mocks.classifyDroppedPaths.mockResolvedValue({
      videos: ["C:\\Media\\A.mkv", "c:/media/a.mkv"],
      folders: [],
      rejected: [],
    });
    renderHome();
    await waitFor(() => expect(mocks.dropHandler).not.toBeNull());

    await act(async () => {
      mocks.dropHandler?.(["C:\\Media\\A.mkv", "c:/media/a.mkv"]);
      mocks.dropHandler?.(["C:\\Media\\A.mkv", "c:/media/a.mkv"]);
    });

    await waitFor(() => expect(mocks.startPipeline).toHaveBeenCalledTimes(1));
    expect(mocks.startPipeline).toHaveBeenCalledWith(["C:\\Media\\A.mkv"]);
    expect(mocks.classifyDroppedPaths).toHaveBeenCalledTimes(1);
    expect(
      screen.getByText(/1 ویدیو شروع شد؛ چند مورد نادیده گرفته شد/),
    ).toBeInTheDocument();
  });

  it("shows useful feedback and starts nothing for unsupported drops", async () => {
    mocks.classifyDroppedPaths.mockResolvedValue({
      videos: [],
      folders: [],
      rejected: [
        { path: "C:\\Media\\notes.txt", reason: "فرمت ویدیویی پشتیبانی نمی‌شود" },
      ],
    });
    renderHome();
    await waitFor(() => expect(mocks.dropHandler).not.toBeNull());

    await drop(["C:\\Media\\notes.txt"]);

    expect(screen.getByRole("alert")).toHaveTextContent(
      "این موارد قابل افزودن نیستند.",
    );
    expect(screen.getByText(/notes.txt/)).toBeInTheDocument();
    expect(mocks.startPipeline).not.toHaveBeenCalled();
  });

  it("starts nothing and explains when a processing run is already active", async () => {
    mocks.pipeline.runActive = true;
    renderHome();
    await waitFor(() => expect(mocks.dropHandler).not.toBeNull());

    await drop(["C:\\Media\\A.mkv"]);

    expect(mocks.classifyDroppedPaths).not.toHaveBeenCalled();
    expect(mocks.startPipeline).not.toHaveBeenCalled();
    expect(screen.getByRole("status")).toHaveTextContent(
      "یک پردازش در جریان است",
    );
  });

  it("keeps the native file picker workflow and reports skipped files", async () => {
    mocks.pickVideos.mockResolvedValue(["C:\\Media\\A.mkv", "C:\\Media\\readme.txt"]);
    renderHome();

    fireEvent.click(screen.getByRole("button", { name: "انتخاب فایل‌ها" }));

    await waitFor(() =>
      expect(mocks.startPipeline).toHaveBeenCalledWith(["C:\\Media\\A.mkv"]),
    );
    expect(screen.getByText(/1 فایل غیر ویدیویی نادیده گرفته شد/)).toBeInTheDocument();
  });

  it("scans a selected folder and starts with the real videos found inside it", async () => {
    mocks.pickFolder.mockResolvedValue("C:\\Series");
    mocks.getLibrary.mockResolvedValue([
      { path: "C:\\Series\\S01E01.mkv" },
      { path: "C:\\Other\\NotThis.mkv" },
    ] as VideoEntry[]);
    renderHome();

    fireEvent.click(screen.getByRole("button", { name: "انتخاب پوشه" }));

    await waitFor(() => expect(mocks.startScan).toHaveBeenCalledWith("C:\\Series"));
    await waitFor(() => expect(mocks.scanDone).not.toBeNull());
    await act(async () => {
      mocks.scanDone?.({ payload: scanSummary("C:\\Series") });
    });

    await waitFor(() =>
      expect(mocks.startPipeline).toHaveBeenCalledWith(["C:\\Series\\S01E01.mkv"]),
    );
    expect(screen.getByText(/1 ویدیو به پردازش اضافه شد/)).toBeInTheDocument();
  });

  it("accepts a folder dropped through the native bridge and scans it", async () => {
    mocks.classifyDroppedPaths.mockResolvedValue({
      videos: [],
      folders: ["C:\\DroppedSeries"],
      rejected: [],
    });
    mocks.getLibrary.mockResolvedValue([
      { path: "C:\\DroppedSeries\\S02E03.mkv" },
    ] as VideoEntry[]);
    renderHome();
    await waitFor(() => expect(mocks.dropHandler).not.toBeNull());

    await drop(["C:\\DroppedSeries"]);

    await waitFor(() =>
      expect(mocks.startScan).toHaveBeenCalledWith("C:\\DroppedSeries"),
    );
    await waitFor(() => expect(mocks.scanDone).not.toBeNull());
    await act(async () => {
      mocks.scanDone?.({ payload: scanSummary("C:\\DroppedSeries") });
    });

    await waitFor(() =>
      expect(mocks.startPipeline).toHaveBeenCalledWith([
        "C:\\DroppedSeries\\S02E03.mkv",
      ]),
    );
  });

  it("reports a folder without supported videos instead of starting empty work", async () => {
    mocks.pickFolder.mockResolvedValue("C:\\EmptySeries");
    mocks.getLibrary.mockResolvedValue([]);
    renderHome();

    fireEvent.click(screen.getByRole("button", { name: "انتخاب پوشه" }));
    await waitFor(() => expect(mocks.startScan).toHaveBeenCalled());
    await waitFor(() => expect(mocks.scanDone).not.toBeNull());
    await act(async () => {
      mocks.scanDone?.({ payload: scanSummary("C:\\EmptySeries") });
    });

    await waitFor(() =>
      expect(screen.getByRole("alert")).toHaveTextContent(
        "ویدیوی پشتیبانی‌شده‌ای پیدا نشد.",
      ),
    );
    expect(screen.getByText(/«EmptySeries» ویدیویی پیدا نشد/)).toBeInTheDocument();
    expect(mocks.startPipeline).not.toHaveBeenCalled();
  });

  it("keeps the last processing result reachable from the empty home view", () => {
    mocks.pipeline.summary = {
      runId: "last-run",
      status: "completed",
      cancelled: false,
      counts: {
        analyzed: 0,
        extracted: 0,
        downloaded: 0,
        archivesPlaced: 0,
        synced: 1,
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
      items: [],
      invalidSelections: [],
      stagedPaths: [],
      warnings: [],
      durationMs: 1000,
      ephemeral: false,
    };
    renderHome();

    fireEvent.click(
      screen.getByRole("button", { name: /نتیجهٔ آخرین پردازش/ }),
    );
    expect(mocks.setFocus).toHaveBeenCalledWith("pipeline");
  });

  it("leaves the completed pipeline view through Back without losing the summary", () => {
    mocks.taskFocus.focus = "pipeline";
    mocks.pipeline.summary = completedSummary();
    const onNavigate = vi.fn();
    render(<Home onNavigate={onNavigate} />);

    fireEvent.click(screen.getByRole("button", { name: "بازگشت" }));
    expect(mocks.setFocus).toHaveBeenCalledWith(null);
    expect(onNavigate).toHaveBeenCalledWith("home");
  });

  it("does not auto-navigate away when completion arrives", () => {
    mocks.taskFocus.focus = "pipeline";
    mocks.pipeline.summary = completedSummary();
    render(<Home onNavigate={vi.fn()} />);

    expect(screen.getByTestId("pipeline-scroll")).toBeInTheDocument();
    expect(mocks.setFocus).not.toHaveBeenCalled();
  });

  it("never falls back to the Home hero between terminal state and summary", () => {
    mocks.taskFocus.focus = "pipeline";
    mocks.pipeline.runActive = false;
    mocks.pipeline.summary = null;
    mocks.pipeline.snapshot = {
      seq: 99,
      runId: "terminal-gap",
      stage: "done",
      status: "completed",
      total: 1,
      completed: 1,
      active: 0,
      cancelling: false,
      currentFile: null,
      counts: {
        analyzed: 1,
        extracted: 0,
        downloaded: 0,
        archivesPlaced: 0,
        synced: 1,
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
      message: "done",
    };
    renderHome();

    expect(screen.getByTestId("pipeline-scroll")).toBeInTheDocument();
    expect(
      screen.queryByText("فایل‌هات رو اینجا رها کن"),
    ).not.toBeInTheDocument();
  });

  it("uses a wider pipeline canvas with reserved space for the cinema dock", () => {
    mocks.taskFocus.focus = "pipeline";
    renderHome();

    const content = screen.getByTestId("pipeline-content");
    expect(content).toHaveClass("max-w-6xl");
    expect(content).not.toHaveClass("max-w-4xl");
    expect(screen.getByTestId("pipeline-scroll")).toHaveClass("pb-60", "lg:px-8");
  });

  it("keeps Cinema Corner in a separate bottom dock outside the processing scroll area", () => {
    mocks.taskFocus.focus = "pipeline";
    mocks.pipeline.runActive = true;
    renderHome();

    const scroll = screen.getByTestId("pipeline-scroll");
    const cinema = screen.getByTestId("cinema-corner-mock");
    expect(cinema).toBeInTheDocument();
    expect(scroll.contains(cinema)).toBe(false);
  });
});
