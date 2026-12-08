import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { PipelineItemSnapshot } from "../../types/pipeline";
import { ResultsList } from "./ResultsList";

const mocks = vi.hoisted(() => ({
  playVideo: vi.fn(async (_path: string) => {}),
  revealInStorage: vi.fn(async (_path: string) => {}),
  extractSyncedSubtitle: vi.fn(async (_path: string) => "ok"),
  openInternetSearch: vi.fn(async (_path: string) => ({
    query: "q",
    launched: true,
    message: "ok",
  })),
}));

vi.mock("../../lib/api", () => ({ api: mocks }));

function item(
  videoPath: string,
  patch: Partial<PipelineItemSnapshot> = {},
): PipelineItemSnapshot {
  return {
    videoPath,
    videoFileName: videoPath.split("\\").pop()!,
    stage: "done",
    stageStatus: { kind: "done" },
    finalized: true,
    outcome: null,
    ...patch,
  };
}

function renderList(items: PipelineItemSnapshot[], runActive = false) {
  return render(
    <ResultsList
      items={items}
      runActive={runActive}
      hardsubSelectMode={false}
      checked={new Set()}
      onToggleHardsub={vi.fn()}
      onRequestHardsub={vi.fn()}
      onSoftsub={vi.fn()}
      onImport={vi.fn()}
      onRedo={vi.fn()}
      redoBusy={new Set()}
    />,
  );
}

const synced = (path: string, output: string) =>
  item(path, { outcome: { kind: "synced", outputPath: output } });

describe("ResultsList", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("groups episodes under the show title once and orders them numerically", () => {
    const items = [
      synced("C:\\Media\\Show.S01E03.mkv", "C:\\Media\\Show.S01E03.fa.synced.srt"),
      item("C:\\Media\\Show.S01E01.mkv", {
        outcome: { kind: "failed", reason: "پیدا نشد" },
      }),
      synced("C:\\Media\\Show.S01E02.mkv", "C:\\Media\\Show.S01E02.fa.synced.srt"),
    ];
    renderList(items);

    expect(screen.getAllByText("Show")).toHaveLength(1);
    expect(screen.getByText("فصل ۱ · ۳ قسمت")).toBeInTheDocument();
    const episodes = screen.getAllByText(/^قسمت /).map((el) => el.textContent);
    expect(episodes).toEqual(["قسمت ۱", "قسمت ۲", "قسمت ۳"]);
    expect(screen.getAllByRole("button", { name: "پخش" })).toHaveLength(2);
  });

  it("keeps a single main progress indicator and no per-video progress bar", () => {
    const { container } = renderList(
      [
        item("C:\\Media\\Active.mkv", {
          stage: "syncing",
          stageStatus: { kind: "inProgress" },
          finalized: false,
        }),
      ],
      true,
    );

    expect(container.querySelector(".animate-progress")).toBeNull();
    expect(screen.queryByRole("progressbar")).not.toBeInTheDocument();
    expect(screen.getByText("در حال پردازش")).toBeInTheDocument();
  });

  it("hides Play while the backend has not finalized the item", () => {
    renderList([
      item("C:\\Media\\Interim.S01E01.mkv", {
        stage: "syncing",
        finalized: false,
        outcome: {
          kind: "synced",
          outputPath: "C:\\Media\\Interim.S01E01.fa.synced.srt",
        },
      }),
    ]);

    expect(
      screen.queryByRole("button", { name: "پخش" }),
    ).not.toBeInTheDocument();
  });

  it("keeps movies as individual, readable rows without episode labels", () => {
    renderList([
      item("C:\\Media\\Inception.2010.mkv", {
        outcome: {
          kind: "softSubbed",
          videoPath: "C:\\Media\\Inception.2010.mkv",
        },
      }),
    ]);

    expect(screen.getByText("Inception.2010.mkv")).toBeInTheDocument();
    expect(screen.queryByText(/^قسمت /)).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "پخش" })).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "استخراج زیرنویس" }),
    ).toBeInTheDocument();
  });

  it("shows only actions valid for each result and keeps resync secondary", () => {
    renderList([
      synced("C:\\Media\\Good.mkv", "C:\\Media\\Good.fa.synced.srt"),
      item("C:\\Media\\Broken.mkv", {
        outcome: { kind: "failed", reason: "خطای پردازش" },
      }),
    ]);

    expect(screen.getByRole("button", { name: "پخش" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "زیرنویس" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "تنظیم دوباره" })).toBeInTheDocument();
    expect(screen.getByText("ناموفق")).toBeInTheDocument();
    expect(screen.getByText("خطای پردازش")).toBeInTheDocument();
    expect(screen.getAllByRole("button", { name: "پخش" })).toHaveLength(1);
  });

  it("does not show misleading subtitle actions for a burned-in result", () => {
    renderList([
      item("C:\\Media\\Burned.mkv", { outcome: { kind: "hardsubbed" } }),
    ]);

    expect(screen.getByRole("button", { name: "پخش" })).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "زیرنویس" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "استخراج زیرنویس" }),
    ).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "زیرنویس همراه" })).toBeInTheDocument();
  });

  it("surfaces play failures without opening an embedded player", async () => {
    mocks.playVideo.mockRejectedValueOnce("فایل ویدیو پیدا نشد");
    renderList([
      item("C:\\Media\\Missing.mkv", {
        outcome: { kind: "softSubbed", videoPath: "C:\\Media\\Missing.mkv" },
      }),
    ]);

    fireEvent.click(screen.getByRole("button", { name: "پخش" }));
    await waitFor(() =>
      expect(screen.getByRole("alert")).toHaveTextContent(
        "پخش ممکن نشد: فایل ویدیو پیدا نشد",
      ),
    );
    expect(mocks.playVideo).toHaveBeenCalledWith("C:\\Media\\Missing.mkv");
  });

  it("makes an extracted subtitle available after SoftSub extraction", async () => {
    renderList([
      item("C:\\Media\\Movie.mkv", {
        outcome: { kind: "softSubbed", videoPath: "C:\\Media\\Movie.mkv" },
      }),
    ]);

    fireEvent.click(screen.getByRole("button", { name: "استخراج زیرنویس" }));
    await waitFor(() =>
      expect(mocks.extractSyncedSubtitle).toHaveBeenCalledWith("C:\\Media\\Movie.mkv"),
    );
    await waitFor(() =>
      expect(screen.getByRole("button", { name: "زیرنویس" })).toBeInTheDocument(),
    );
  });
});
