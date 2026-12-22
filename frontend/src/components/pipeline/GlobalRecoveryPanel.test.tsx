import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { PipelineItemSnapshot } from "../../types/pipeline";
import type {
  BatchSearchCandidate,
  BatchSearchItemResult,
  BatchSearchPlan,
  BatchSearchResult,
} from "../../types/batchSearch";
import { GlobalRecoveryPanel } from "./GlobalRecoveryPanel";

const mocks = vi.hoisted(() => {
  const eventHandlers = new Map<
    string,
    (event: { payload: unknown }) => void
  >();
  return {
    eventHandlers,
    openInternetSearch: vi.fn(async (path: string) => ({
      query: `query:${path}`,
      launched: true,
      message: "صفحهٔ جست‌وجو در Chrome باز شد.",
    })),
    classifySubtitleSearch: vi.fn(),
    startBatchSubtitleSearch: vi.fn(),
    cancelBatchSubtitleSearch: vi.fn(async () => true),
    clearBatchSubtitleSearch: vi.fn(async () => true),
    applyBatchSearchCandidate: vi.fn(),
    onOpenBatchImport: vi.fn(),
    onOpenSingleImport: vi.fn(),
    onSubtitleImported: vi.fn(),
    onOpenSettings: vi.fn(),
    onSearchSessionChange: vi.fn(),
  };
});

vi.mock("../../lib/api", () => ({
  api: {
    openInternetSearch: mocks.openInternetSearch,
    classifySubtitleSearch: mocks.classifySubtitleSearch,
    startBatchSubtitleSearch: mocks.startBatchSubtitleSearch,
    cancelBatchSubtitleSearch: mocks.cancelBatchSubtitleSearch,
    clearBatchSubtitleSearch: mocks.clearBatchSubtitleSearch,
    applyBatchSearchCandidate: mocks.applyBatchSearchCandidate,
  },
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(
    async (
      event: string,
      handler: (event: { payload: unknown }) => void,
    ) => {
      mocks.eventHandlers.set(event, handler);
      return () => {
        if (mocks.eventHandlers.get(event) === handler) {
          mocks.eventHandlers.delete(event);
        }
      };
    },
  ),
}));

function failed(path: string, flags = { search: true, import: true }) {
  return {
    videoPath: path,
    videoFileName: path.split("\\").pop() ?? path,
    stage: "done" as const,
    stageStatus: { kind: "done" as const },
    finalized: true,
    outcome: { kind: "failed" as const, reason: "پیدا نشد" },
    recovery: {
      internetSearch: flags.search,
      importSubtitle: flags.import,
      message: "زیرنویس پیدا نشد",
    },
  } satisfies PipelineItemSnapshot;
}

function seriesItems(count = 13): PipelineItemSnapshot[] {
  return Array.from({ length: count }, (_, index) => {
    const ep = String(index + 1).padStart(2, "0");
    return failed(`C:\\Media\\Show\\Show.S01E${ep}.mkv`);
  });
}

function seriesPlan(items: PipelineItemSnapshot[], providers = ["opensubtitles"]): BatchSearchPlan {
  return {
    kind: "series",
    title: "Show",
    total: items.length,
    seasons: [1],
    canBatchSearch: true,
    availableProviders: providers,
    targets: items.map((item, index) => ({
      videoPath: item.videoPath,
      videoFileName: item.videoFileName,
      title: "Show",
      isEpisode: true,
      season: 1,
      episode: index + 1,
      query: `زیرنویس فارسی Show قسمت ${String(index + 1).padStart(2, "0")}`,
    })),
  };
}

function pendingResult(
  searchId: string,
  items: PipelineItemSnapshot[],
  providers = ["opensubtitles"],
): BatchSearchResult {
  return {
    searchId,
    kind: "series",
    title: "Show",
    total: items.length,
    completed: 0,
    running: true,
    cancelled: false,
    availableProviders: providers,
    durationMs: 0,
    items: items.map((item, index) => ({
      videoPath: item.videoPath,
      videoFileName: item.videoFileName,
      title: "Show",
      query: `query-${index + 1}`,
      isEpisode: true,
      season: 1,
      episode: index + 1,
      status: "pending",
      candidates: [],
      providerReports: [],
    })),
  };
}

function candidate(
  resultId: string,
  episode: number,
  confident = true,
): BatchSearchCandidate {
  return {
    provider: "opensubtitles",
    resultId,
    title: "Show",
    season: 1,
    episode,
    release: `Show.S01E${String(episode).padStart(2, "0")}.1080p`,
    format: "srt",
    language: "fa",
    votes: 20,
    rating: 8,
    notes: null,
    score: confident ? 0.95 : 0.3,
    confident,
  };
}

function itemResult(
  path: string,
  overrides: Partial<BatchSearchItemResult> = {},
): BatchSearchItemResult {
  const fileName = path.split("\\").pop() ?? path;
  const episode = Number(fileName.match(/E(\d+)/)?.[1] ?? 1);
  return {
    videoPath: path,
    videoFileName: fileName,
    title: "Show",
    query: `query-${episode}`,
    isEpisode: true,
    season: 1,
    episode,
    status: "pending",
    candidates: [],
    providerReports: [],
    ...overrides,
  };
}

function renderPanel(
  items: PipelineItemSnapshot[],
  plan: BatchSearchPlan = seriesPlan(items),
) {
  mocks.classifySubtitleSearch.mockResolvedValueOnce(plan);
  return render(
    <GlobalRecoveryPanel
      items={items}
      onOpenBatchImport={mocks.onOpenBatchImport}
      onOpenSingleImport={mocks.onOpenSingleImport}
      onSubtitleImported={mocks.onSubtitleImported}
      onOpenSettings={mocks.onOpenSettings}
      onSearchSessionChange={mocks.onSearchSessionChange}
    />,
  );
}

describe("GlobalRecoveryPanel", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.eventHandlers.clear();
    mocks.classifySubtitleSearch.mockReset();
    mocks.startBatchSubtitleSearch.mockReset();
    mocks.applyBatchSearchCandidate.mockReset();
    mocks.startBatchSubtitleSearch.mockImplementation(
      async (searchId: string, paths: string[]) => ({
        ...pendingResult(
          searchId,
          paths.map((path) => ({ videoPath: path, videoFileName: path.split("\\").pop() ?? path }) as PipelineItemSnapshot),
        ),
        items: paths.map((path, index) =>
          itemResult(path, { episode: index + 1 }),
        ),
      }),
    );
    mocks.applyBatchSearchCandidate.mockResolvedValue({
      videoPath: "C:\\Media\\Show\\Show.S01E01.mkv",
      videoFileName: "Show.S01E01.mkv",
      provider: "opensubtitles",
      resultId: "1001",
      status: "attached",
      outputPath: "C:\\Media\\Show\\Show.S01E01.fa.srt",
      sourceLabel: "OpenSubtitles: Show.S01E01.1080p",
      reason: "زیرنویس فارسی اعمال شد.",
    });
  });

  it("detects a 13-episode series and runs one series-wide search with each episode identity", async () => {
    const items = seriesItems(13);
    renderPanel(items);
    expect(await screen.findByTestId("global-recovery-series-summary")).toHaveTextContent(
      "سریال شناسایی شد",
    );
    expect(screen.getByTestId("global-recovery-series-summary")).toHaveTextContent(
      "«Show»",
    );
    expect(screen.getByTestId("global-recovery-series-summary")).toHaveTextContent(
      "13 قسمت",
    );
    const primary = screen.getByTestId("global-recovery-search-all");
    expect(primary).toHaveTextContent("جست‌وجوی زیرنویس برای همه قسمت‌ها");
    expect(primary).not.toBeDisabled();
    expect(
      screen.getByTestId("global-recovery-advanced-single"),
    ).toBeInTheDocument();
    // اقدام اصلی روی «همه قسمت‌ها» است؛ دکمهٔ تک‌قسمتی فقط داخل گزینهٔ پیشرفته است.
    expect(screen.getByTestId("global-recovery-search")).toBeInTheDocument();
    expect(screen.getByTestId("global-recovery-search-all")).toBeVisible();

    fireEvent.click(primary);
    await waitFor(() =>
      expect(mocks.startBatchSubtitleSearch).toHaveBeenCalledTimes(1),
    );
    const [searchId, paths] = mocks.startBatchSubtitleSearch.mock.calls[0];
    expect(typeof searchId).toBe("string");
    expect(paths).toEqual(items.map((item) => item.videoPath));
    expect(paths).toHaveLength(13);

    expect(await screen.findByTestId("batch-search-progress")).toHaveTextContent(
      "0 از 13",
    );
    expect(screen.getAllByTestId("batch-search-item")).toHaveLength(13);
    expect(screen.getByTestId("global-recovery-cancel")).toBeVisible();
    expect(mocks.onSearchSessionChange).toHaveBeenCalledWith(true);
  });

  it("shows per-episode partial results, provider failures and applies a match only to its own episode", async () => {
    const items = [
      failed("C:\\Media\\Show\\Show.S01E01.mkv"),
      failed("C:\\Media\\Show\\Show.S01E02.mkv"),
      failed("C:\\Media\\Show\\Show.S01E03.mkv"),
    ];
    renderPanel(items);
    fireEvent.click(await screen.findByTestId("global-recovery-search-all"));
    await waitFor(() =>
      expect(mocks.startBatchSubtitleSearch).toHaveBeenCalledTimes(1),
    );
    const [searchId] = mocks.startBatchSubtitleSearch.mock.calls[0];

    act(() => {
      mocks.eventHandlers.get("batch-search:item")?.({
        payload: {
          searchId,
          completed: 1,
          total: 3,
          item: itemResult(items[0].videoPath, {
            status: "matched",
            candidates: [candidate("1001", 1)],
            providerReports: [
              { provider: "opensubtitles", resultsCount: 1 },
            ],
          }),
        },
      });
    });
    await waitFor(() =>
      expect(screen.getAllByTestId("batch-search-item")[0]).toHaveAttribute(
        "data-status",
        "matched",
      ),
    );

    act(() => {
      mocks.eventHandlers.get("batch-search:done")?.({
        payload: {
          ...pendingResult(searchId, items),
          running: false,
          completed: 3,
          durationMs: 500,
          items: [
            itemResult(items[0].videoPath, {
              status: "matched",
              candidates: [candidate("1001", 1)],
            }),
            itemResult(items[1].videoPath, {
              status: "noResults",
              message: "در منابع فعال نتیجه‌ای برای این قسمت پیدا نشد.",
            }),
            itemResult(items[2].videoPath, {
              status: "failed",
              message: "جست‌وجو در منابع ناموفق بود: timeout",
              providerReports: [
                {
                  provider: "opensubtitles",
                  resultsCount: 0,
                  error: "timeout",
                  errorKind: "network",
                },
              ],
            }),
          ],
        },
      });
    });

    const rows = screen.getAllByTestId("batch-search-item");
    expect(rows[0]).toHaveAttribute("data-status", "matched");
    expect(rows[1]).toHaveAttribute("data-status", "noResults");
    expect(rows[2]).toHaveAttribute("data-status", "failed");
    expect(rows[2]).toHaveTextContent("timeout");

    const applyButton = screen.getAllByTestId("batch-search-apply")[0];
    expect(applyButton).not.toBeDisabled();
    fireEvent.click(applyButton);
    await waitFor(() =>
      expect(mocks.applyBatchSearchCandidate).toHaveBeenCalledWith(
        items[0].videoPath,
        expect.objectContaining({ resultId: "1001", episode: 1 }),
      ),
    );
    expect(mocks.applyBatchSearchCandidate).toHaveBeenCalledTimes(1);
    expect(mocks.onSubtitleImported).toHaveBeenCalledWith(items[0].videoPath, {
      outputPath: "C:\\Media\\Show\\Show.S01E01.fa.srt",
      sourceLabel: "OpenSubtitles: Show.S01E01.1080p",
    });
    await waitFor(() =>
      expect(screen.getAllByTestId("batch-search-apply")[0]).toBeDisabled(),
    );
  });

  it("requires explicit candidate selection for ambiguous episode matches", async () => {
    const items = [failed("C:\\Media\\Show\\Show.S01E01.mkv")];
    const plan: BatchSearchPlan = {
      ...seriesPlan(items),
      kind: "series",
      total: 1,
    };
    // حتی برای یک ویدیوی تک‌قسمتی، پلن سریال می‌تواند از بک‌اند بیاید.
    renderPanel(items, plan);
    fireEvent.click(await screen.findByTestId("global-recovery-search-all"));
    await waitFor(() =>
      expect(mocks.startBatchSubtitleSearch).toHaveBeenCalledTimes(1),
    );
    const [searchId] = mocks.startBatchSubtitleSearch.mock.calls[0];
    const done: BatchSearchResult = {
      ...pendingResult(searchId, items),
      running: false,
      completed: 1,
      items: [
        itemResult(items[0].videoPath, {
          status: "ambiguous",
          message: "2 نتیجهٔ هم‌قسمت پیدا شد؛ یکی را انتخاب و تأیید کنید.",
          candidates: [candidate("1001", 1), candidate("1002", 1)],
        }),
      ],
    };
    act(() => {
      mocks.eventHandlers.get("batch-search:done")?.({ payload: done });
    });

    const apply = await screen.findByTestId("batch-search-apply");
    expect(apply).toBeDisabled();
    expect(screen.getAllByTestId("batch-search-candidate")).toHaveLength(2);
    const radios = screen.getAllByRole("radio");
    expect(radios.every((radio) => !(radio as HTMLInputElement).checked)).toBe(
      true,
    );

    fireEvent.click(radios[1]);
    expect(apply).not.toBeDisabled();
    fireEvent.click(apply);
    await waitFor(() =>
      expect(mocks.applyBatchSearchCandidate).toHaveBeenCalledWith(
        items[0].videoPath,
        expect.objectContaining({ resultId: "1002", episode: 1 }),
      ),
    );
  });

  it("handles cancellation while batch search is running", async () => {
    const items = [failed("C:\\Media\\Show\\Show.S01E01.mkv"), failed("C:\\Media\\Show\\Show.S01E02.mkv")];
    renderPanel(items);
    fireEvent.click(await screen.findByTestId("global-recovery-search-all"));
    await waitFor(() =>
      expect(mocks.startBatchSubtitleSearch).toHaveBeenCalledTimes(1),
    );
    const cancel = await screen.findByTestId("global-recovery-cancel");
    fireEvent.click(cancel);
    await waitFor(() =>
      expect(mocks.cancelBatchSubtitleSearch).toHaveBeenCalledWith(
        mocks.startBatchSubtitleSearch.mock.calls[0][0],
      ),
    );
    const [searchId] = mocks.startBatchSubtitleSearch.mock.calls[0];
    act(() => {
      mocks.eventHandlers.get("batch-search:done")?.({
        payload: {
          ...pendingResult(searchId, items),
          running: false,
          cancelled: true,
          completed: 2,
          items: items.map((item, index) =>
            itemResult(item.videoPath, {
              episode: index + 1,
              status: "cancelled",
              message: "جست‌وجو لغو شد.",
            }),
          ),
        },
      });
    });
    expect(await screen.findByTestId("batch-search-cancelled")).toHaveTextContent(
      "جست‌وجو لغو شد",
    );
    expect(
      screen.queryByTestId("global-recovery-cancel"),
    ).not.toBeInTheDocument();
  });

  it("explains missing provider keys and preserves advanced browser search", async () => {
    const items = [failed("C:\\Media\\Show\\Show.S01E01.mkv"), failed("C:\\Media\\Show\\Show.S01E02.mkv")];
    renderPanel(items, seriesPlan(items, []));
    expect(await screen.findByTestId("global-recovery-no-providers")).toHaveTextContent(
      "کلید API",
    );
    expect(screen.getByTestId("global-recovery-search-all")).not.toBeDisabled();
    fireEvent.click(screen.getByTestId("global-recovery-open-settings"));
    expect(mocks.onOpenSettings).toHaveBeenCalledTimes(1);

    // گزینهٔ پیشرفتهٔ تک‌قسمت (مرورگر) و افزودن فایل/ZIP هنوز در دسترس‌اند.
    const details = screen.getByTestId("global-recovery-advanced-single");
    fireEvent.click(details.querySelector("summary")!);
    const select = screen.getByTestId("global-recovery-search-target") as HTMLSelectElement;
    fireEvent.change(select, {
      target: { value: "C:\\Media\\Show\\Show.S01E02.mkv" },
    });
    fireEvent.click(screen.getByTestId("global-recovery-search"));
    await waitFor(() =>
      expect(mocks.openInternetSearch).toHaveBeenCalledWith(
        "C:\\Media\\Show\\Show.S01E02.mkv",
      ),
    );
    expect(await screen.findByTestId("global-recovery-message")).toHaveTextContent(
      "query:C:\\Media\\Show\\Show.S01E02.mkv",
    );
  });

  it("keeps per-video behavior for unrelated videos and does not offer series-wide search", async () => {
    const items = [
      failed("C:\\Media\\Alpha.2020.mkv"),
      failed("C:\\Media\\Beta.S02E04.mkv"),
    ];
    const plan: BatchSearchPlan = {
      kind: "unrelated",
      title: "ویدیوهای انتخاب‌شده",
      total: 2,
      seasons: [],
      canBatchSearch: false,
      availableProviders: ["opensubtitles"],
      targets: items.map((item) => ({
        videoPath: item.videoPath,
        videoFileName: item.videoFileName,
        title: item.videoFileName,
        isEpisode: false,
        season: null,
        episode: null,
        query: item.videoFileName,
      })),
    };
    renderPanel(items, plan);
    expect(await screen.findByTestId("global-recovery-series-summary")).toHaveTextContent(
      "یک سریال/مجموعهٔ واحد نیستند",
    );
    expect(screen.queryByTestId("global-recovery-search-all")).not.toBeInTheDocument();
    const select = screen.getByLabelText("قسمت برای جست‌وجوی اینترنتی");
    fireEvent.change(select, {
      target: { value: "C:\\Media\\Beta.S02E04.mkv" },
    });
    fireEvent.click(screen.getByTestId("global-recovery-search"));
    await waitFor(() =>
      expect(mocks.openInternetSearch).toHaveBeenCalledWith(
        "C:\\Media\\Beta.S02E04.mkv",
      ),
    );
  });

  it("reuses batch import and preserves import/conflict callbacks", async () => {
    const single = failed("C:\\Media\\Movie.2024.mkv");
    renderPanel(
      [single],
      {
        kind: "unrelated",
        title: "Movie.2024.mkv",
        total: 1,
        seasons: [],
        canBatchSearch: false,
        availableProviders: ["opensubtitles"],
        targets: [
          {
            videoPath: single.videoPath,
            videoFileName: single.videoFileName,
            title: "movie 2024",
            isEpisode: false,
            season: null,
            episode: null,
            query: "zirnevis",
          },
        ],
      },
    );
    await screen.findByTestId("global-recovery-search-target");
    expect(screen.getByTestId("global-recovery-search-target")).toHaveTextContent(
      "Movie.2024.mkv",
    );
    fireEvent.click(screen.getByTestId("global-recovery-import"));
    expect(mocks.onOpenSingleImport).toHaveBeenCalledWith(single);
  });

  it("reports batch search errors clearly and offers settings link", async () => {
    const items = [failed("C:\\Media\\Show\\Show.S01E01.mkv"), failed("C:\\Media\\Show\\Show.S01E02.mkv")];
    mocks.startBatchSubtitleSearch.mockRejectedValueOnce(
      "هیچ منبع جست‌وجوی آنلاینی فعال نیست",
    );
    renderPanel(items);
    fireEvent.click(await screen.findByTestId("global-recovery-search-all"));
    expect(await screen.findByTestId("batch-search-error")).toHaveTextContent(
      "هیچ منبع جست‌وجوی آنلاینی فعال نیست",
    );
    expect(screen.getByTestId("global-recovery-search-all")).not.toBeDisabled();
  });

  it("retains results after one episode is imported and allows clearing the session", async () => {
    const items = [failed("C:\\Media\\Show\\Show.S01E01.mkv")];
    renderPanel(items, { ...seriesPlan(items), total: 1 });
    fireEvent.click(await screen.findByTestId("global-recovery-search-all"));
    await waitFor(() =>
      expect(mocks.startBatchSubtitleSearch).toHaveBeenCalledTimes(1),
    );
    const [searchId] = mocks.startBatchSubtitleSearch.mock.calls[0];
    const done: BatchSearchResult = {
      ...pendingResult(searchId, items),
      running: false,
      completed: 1,
      items: [
        itemResult(items[0].videoPath, {
          status: "matched",
          candidates: [candidate("1001", 1)],
        }),
      ],
    };
    act(() => {
      mocks.eventHandlers.get("batch-search:done")?.({ payload: done });
    });
    await screen.findByTestId("batch-search-results");
    fireEvent.click(screen.getByTestId("global-recovery-clear-results"));
    await waitFor(() =>
      expect(mocks.clearBatchSubtitleSearch).toHaveBeenCalledWith(searchId),
    );
    expect(screen.queryByTestId("batch-search-results")).not.toBeInTheDocument();
  });
});
