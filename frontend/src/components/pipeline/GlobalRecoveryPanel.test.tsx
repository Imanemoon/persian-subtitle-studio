import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { PipelineItemSnapshot } from "../../types/pipeline";
import type { GroupSearchPlan } from "../../types/batchSearch";
import { GlobalRecoveryPanel } from "./GlobalRecoveryPanel";

const mocks = vi.hoisted(() => ({
  buildGroupSearchPlan: vi.fn(),
  openGroupSubtitleSearch: vi.fn(),
  openInternetSearch: vi.fn(async (path: string) => ({
    query: `query:${path}`,
    launched: true,
    message: "باز شد",
  })),
  onOpenBatchImport: vi.fn(),
  onOpenSingleImport: vi.fn(),
}));

vi.mock("../../lib/api", () => ({
  api: {
    buildGroupSearchPlan: mocks.buildGroupSearchPlan,
    openGroupSubtitleSearch: mocks.openGroupSubtitleSearch,
    openInternetSearch: mocks.openInternetSearch,
  },
}));

function failed(path: string): PipelineItemSnapshot {
  return {
    videoPath: path,
    videoFileName: path.split("\\").pop() ?? path,
    stage: "done",
    stageStatus: { kind: "done" },
    finalized: true,
    outcome: { kind: "failed", reason: "پیدا نشد" },
    recovery: {
      internetSearch: true,
      importSubtitle: true,
      message: "زیرنویس پیدا نشد",
    },
  } as PipelineItemSnapshot;
}

function seriesItems(count = 3): PipelineItemSnapshot[] {
  return Array.from({ length: count }, (_, i) => {
    const ep = String(i + 1).padStart(2, "0");
    return failed(`C:\\Media\\Show\\Show.S01E${ep}.mkv`);
  });
}

const SERIES_PLAN: GroupSearchPlan = {
  kind: "series",
  title: "Show",
  total: 3,
  seasons: [1],
  query: "Show Season 1 Episodes 01-03 Persian subtitles",
  confident: true,
};

beforeEach(() => {
  vi.clearAllMocks();
  mocks.buildGroupSearchPlan.mockResolvedValue(SERIES_PLAN);
  mocks.openGroupSubtitleSearch.mockImplementation(
    async (_paths: string[], query: string) => ({
      query,
      launched: true,
      message: "جست‌وجو در مرورگر باز شد.",
    }),
  );
});

describe("GlobalRecoveryPanel group-wide search", () => {
  it("shows one clear group query and opens exactly one group search", async () => {
    const items = seriesItems(3);
    render(
      <GlobalRecoveryPanel
        items={items}
        onOpenBatchImport={mocks.onOpenBatchImport}
        onOpenSingleImport={mocks.onOpenSingleImport}
      />,
    );

    expect(
      await screen.findByTestId("global-recovery-series-summary"),
    ).toHaveTextContent("سریال شناسایی شد: «Show» — 3 قسمت");
    const input = screen.getByTestId("group-search-query") as HTMLInputElement;
    await waitFor(() =>
      expect(input.value).toBe("Show Season 1 Episodes 01-03 Persian subtitles"),
    );
    expect(mocks.buildGroupSearchPlan).toHaveBeenCalledWith(
      items.map((item) => item.videoPath),
    );
    expect(
      screen.getByRole("button", {
        name: "جست‌وجوی زیرنویس برای همه قسمت‌ها",
      }),
    ).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("global-recovery-search-all"));
    await waitFor(() =>
      expect(mocks.openGroupSubtitleSearch).toHaveBeenCalledTimes(1),
    );
    expect(mocks.openGroupSubtitleSearch).toHaveBeenCalledWith(
      items.map((item) => item.videoPath),
      "Show Season 1 Episodes 01-03 Persian subtitles",
    );
    expect(mocks.openInternetSearch).not.toHaveBeenCalled();
    expect(await screen.findByTestId("global-recovery-message")).toHaveTextContent(
      "جست‌وجو",
    );
  });

  it("lets the user edit the query and still performs one browser action", async () => {
    render(
      <GlobalRecoveryPanel
        items={seriesItems(2)}
        onOpenBatchImport={mocks.onOpenBatchImport}
        onOpenSingleImport={mocks.onOpenSingleImport}
      />,
    );
    const input = screen.getByTestId("group-search-query") as HTMLInputElement;
    await waitFor(() => expect(input.value).toContain("Show"));
    fireEvent.change(input, { target: { value: "Show Season 1 Persian subtitles" } });
    fireEvent.click(screen.getByTestId("global-recovery-search-all"));
    await waitFor(() =>
      expect(mocks.openGroupSubtitleSearch).toHaveBeenCalledWith(
        expect.any(Array),
        "Show Season 1 Persian subtitles",
      ),
    );
    expect(mocks.openGroupSubtitleSearch).toHaveBeenCalledTimes(1);
    expect(mocks.openInternetSearch).not.toHaveBeenCalled();
  });

  it("does not invent a query for unrelated items and keeps single-item search secondary", async () => {
    const items = [
      failed("C:\\Media\\A\\Alpha.mkv"),
      failed("C:\\Media\\B\\Beta.mkv"),
    ];
    mocks.buildGroupSearchPlan.mockResolvedValueOnce({
      kind: "unrelated",
      title: "ویدیوهای انتخاب‌شده",
      total: 2,
      seasons: [],
      query: null,
      confident: false,
    } satisfies GroupSearchPlan);
    render(
      <GlobalRecoveryPanel
        items={items}
        onOpenBatchImport={mocks.onOpenBatchImport}
        onOpenSingleImport={mocks.onOpenSingleImport}
      />,
    );
    expect(
      await screen.findByTestId("global-recovery-series-summary"),
    ).toHaveTextContent("واحد نیستند");
    const input = screen.getByTestId("group-search-query") as HTMLInputElement;
    expect(input.value).toBe("");
    expect(
      screen.getByRole("button", { name: "جست‌وجو در گوگل" }),
    ).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("global-recovery-search-all"));
    await waitFor(() =>
      expect(mocks.openGroupSubtitleSearch).toHaveBeenCalledWith(
        items.map((item) => item.videoPath),
        "",
      ),
    );
    expect(mocks.openInternetSearch).not.toHaveBeenCalled();

    // Secondary single-item search remains inside the collapsed details.
    fireEvent.click(screen.getByTestId("global-recovery-search"));
    await waitFor(() =>
      expect(mocks.openInternetSearch).toHaveBeenCalledWith(items[0].videoPath),
    );
    expect(mocks.openInternetSearch).toHaveBeenCalledTimes(1);
  });

  it("keeps manual import available without opening a browser", async () => {
    render(
      <GlobalRecoveryPanel
        items={seriesItems(3)}
        onOpenBatchImport={mocks.onOpenBatchImport}
        onOpenSingleImport={mocks.onOpenSingleImport}
      />,
    );
    fireEvent.click(screen.getByTestId("global-recovery-import"));
    await waitFor(() => expect(mocks.onOpenBatchImport).toHaveBeenCalledTimes(1));
    expect(mocks.openGroupSubtitleSearch).not.toHaveBeenCalled();
    expect(mocks.openInternetSearch).not.toHaveBeenCalled();
  });
});
