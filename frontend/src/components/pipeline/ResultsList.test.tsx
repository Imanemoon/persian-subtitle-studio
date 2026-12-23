import { useState } from "react";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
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

function listElement(
  items: PipelineItemSnapshot[],
  runActive = false,
  runId = "run-1",
) {
  return (
    <ResultsList
      items={items}
      runId={runId}
      runActive={runActive}
      hardsubSelectMode={false}
      checked={new Set()}
      onToggleHardsub={vi.fn()}
      onRequestHardsub={vi.fn()}
      onImport={vi.fn()}
      onRedo={vi.fn()}
      redoBusy={new Set()}
      onRetry={vi.fn()}
      retryBusy={new Set()}
    />
  );
}

function renderList(items: PipelineItemSnapshot[], runActive = false) {
  return render(listElement(items, runActive));
}

const synced = (path: string, output: string) =>
  item(path, { outcome: { kind: "synced", outputPath: output } });

function episodeItems(count: number): PipelineItemSnapshot[] {
  return Array.from({ length: count }, (_, index) => {
    const episode = String(index + 1).padStart(2, "0");
    const path = `C:\\Media\\Show.S01E${episode}.mkv`;
    return synced(path, `C:\\Media\\Show.S01E${episode}.fa.synced.srt`);
  });
}

/** پوشش کنترل‌شدهٔ انتخاب — دقیقاً مثل PipelinePanel، تا حالت checked واقعی تست شود. */
function SelectionHarness({
  items,
  runId = "run-selection",
}: {
  items: PipelineItemSnapshot[];
  runId?: string;
}) {
  const [checked, setChecked] = useState<Set<string>>(new Set());
  return (
    <>
      <ResultsList
        items={items}
        runId={runId}
        runActive={false}
        hardsubSelectMode
        checked={checked}
        onToggleHardsub={(path) =>
          setChecked((previous) => {
            const next = new Set(previous);
            if (next.has(path)) next.delete(path);
            else next.add(path);
            return next;
          })
        }
        onRequestHardsub={vi.fn()}
        onImport={vi.fn()}
        onRedo={vi.fn()}
        redoBusy={new Set()}
        onRetry={vi.fn()}
        retryBusy={new Set()}
      />
      <output data-testid="checked-paths">{[...checked].sort().join("|")}</output>
    </>
  );
}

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
    expect(screen.getByText("فصل 1 · 3 قسمت")).toBeInTheDocument();
    const episodes = screen.getAllByText(/^قسمت /).map((el) => el.textContent);
    expect(episodes).toEqual(["قسمت 1", "قسمت 2", "قسمت 3"]);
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

  it("puts the permitted subtitle-import recovery directly on the result row", () => {
    const needsReview = item("C:\\Media\\Uncertain.mkv", {
      outcome: { kind: "needsReview", reason: "انتخاب مطمئن نبود" },
      recovery: {
        internetSearch: true,
        importSubtitle: true,
        message: "یک زیرنویس را برای این ویدیو انتخاب کنید.",
      },
    });
    const onImport = vi.fn();
    render(
      <ResultsList
        items={[needsReview]}
        runId="run-1"
        runActive={false}
        hardsubSelectMode={false}
        checked={new Set()}
        onToggleHardsub={vi.fn()}
        onRequestHardsub={vi.fn()}
        onImport={onImport}
        onRedo={vi.fn()}
        redoBusy={new Set()}
        onRetry={vi.fn()}
        retryBusy={new Set()}
      />,
    );

    const action = screen.getByRole("button", { name: "افزودن زیرنویس" });
    fireEvent.click(action);
    expect(onImport).toHaveBeenCalledWith(needsReview);
    expect(action.closest("details")).not.toHaveAttribute("open");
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
    expect(
      screen.queryByRole("button", { name: "زیرنویس همراه" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "تنظیم دوباره" }),
    ).not.toBeInTheDocument();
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

  it("keeps the list collapsed to five videos and expands/collapses on demand", () => {
    const movies = (count: number) =>
      Array.from({ length: count }, (_, index) =>
        item(`C:\\Media\\Film${String(index + 1).padStart(2, "0")}.2024.mkv`),
      );

    const { rerender } = renderList(movies(0));
    expect(screen.queryByText("نمایش بیشتر")).not.toBeInTheDocument();

    rerender(listElement(movies(1)));
    expect(screen.getByText("Film01.2024.mkv")).toBeInTheDocument();
    expect(screen.queryByText("نمایش بیشتر")).not.toBeInTheDocument();

    rerender(listElement(movies(5)));
    expect(screen.queryByText("نمایش بیشتر")).not.toBeInTheDocument();

    rerender(listElement(movies(6)));
    expect(screen.getByText("Film05.2024.mkv")).toBeInTheDocument();
    expect(screen.queryByText("Film06.2024.mkv")).not.toBeInTheDocument();
    expect(screen.getByText("نمایش بیشتر")).toBeInTheDocument();

    fireEvent.click(screen.getByText("نمایش بیشتر"));
    expect(screen.getByText("Film06.2024.mkv")).toBeInTheDocument();
    expect(screen.getByText("نمایش کمتر")).toBeInTheDocument();
    expect(screen.getAllByText(/^Film\d{2}\.2024\.mkv$/)).toHaveLength(6);

    fireEvent.click(screen.getByText("نمایش کمتر"));
    expect(screen.queryByText("Film06.2024.mkv")).not.toBeInTheDocument();
    expect(screen.getByText("نمایش بیشتر")).toBeInTheDocument();

    fireEvent.click(screen.getByText("نمایش بیشتر"));
    expect(screen.getByText("Film06.2024.mkv")).toBeInTheDocument();
  });

  it("starts a new run collapsed even when the previous list was expanded", () => {
    const movies = Array.from({ length: 7 }, (_, index) =>
      item(`C:\\Media\\Film${String(index + 1).padStart(2, "0")}.2024.mkv`),
    );
    const { rerender } = renderList(movies, false);

    fireEvent.click(screen.getByText("نمایش بیشتر"));
    expect(screen.getAllByText(/^Film\d{2}\.2024\.mkv$/)).toHaveLength(7);

    rerender(listElement(movies, true, "run-2"));
    expect(screen.getAllByText(/^Film\d{2}\.2024\.mkv$/)).toHaveLength(5);
    expect(screen.queryByText("Film06.2024.mkv")).not.toBeInTheDocument();
    expect(screen.getByText("نمایش بیشتر")).toBeInTheDocument();
  });

  it("keeps the expanded list stable when statuses update and processing finishes", () => {
    const movies = (count: number, runActive: boolean) =>
      Array.from({ length: count }, (_, index) =>
        item(`C:\\Media\\Film${String(index + 1).padStart(2, "0")}.2024.mkv`, {
          stage: runActive ? "syncing" : "done",
          stageStatus: runActive ? { kind: "inProgress" } : { kind: "done" },
          finalized: !runActive,
          outcome: runActive
            ? null
            : { kind: "failed", reason: "خطای تست" },
        }),
      );

    const { rerender } = renderList(movies(6, true), true);
    fireEvent.click(screen.getByText("نمایش بیشتر"));
    expect(screen.getAllByText(/^Film\d{2}\.2024\.mkv$/)).toHaveLength(6);

    rerender(listElement(movies(6, false), false));
    expect(screen.getAllByText(/^Film\d{2}\.2024\.mkv$/)).toHaveLength(6);
    expect(screen.getAllByText("ناموفق")).toHaveLength(6);
    expect(screen.getByText("نمایش کمتر")).toBeInTheDocument();
  });

  it("shows every video exactly once in a large expanded batch", () => {
    const movies = Array.from({ length: 40 }, (_, index) =>
      item(`C:\\Media\\Film${String(index + 1).padStart(2, "0")}.2024.mkv`),
    );
    renderList(movies);

    expect(screen.getAllByText(/^Film\d{2}\.2024\.mkv$/)).toHaveLength(5);
    fireEvent.click(screen.getByText("نمایش بیشتر"));
    const rows = screen.getAllByText(/^Film\d{2}\.2024\.mkv$/);
    expect(rows).toHaveLength(40);
    expect(new Set(rows.map((row) => row.textContent)).size).toBe(40);
  });

  it("offers Retry only for failed items and keeps successful outputs untouched", () => {
    const onRetry = vi.fn();
    render(
      <ResultsList
        items={[
          synced("C:\\Media\\Good.mkv", "C:\\Media\\Good.srt"),
          item("C:\\Media\\Broken.mkv", {
            outcome: { kind: "failed", reason: "دانلود ناموفق" },
          }),
        ]}
        runId="run-retry"
        runActive={false}
        hardsubSelectMode={false}
        checked={new Set()}
        onToggleHardsub={vi.fn()}
        onRequestHardsub={vi.fn()}
        onImport={vi.fn()}
        onRedo={vi.fn()}
        redoBusy={new Set()}
        onRetry={onRetry}
        retryBusy={new Set()}
      />,
    );
    const retryButtons = screen.getAllByRole("button", { name: "تلاش دوباره" });
    expect(retryButtons).toHaveLength(1);
    fireEvent.click(retryButtons[0]);
    expect(onRetry).toHaveBeenCalledTimes(1);
    expect(onRetry).toHaveBeenCalledWith("C:\\Media\\Broken.mkv");
  });

  it("selects only the exact lower episode after expanding and keeps it across list updates", () => {
    const items = episodeItems(8);
    const { rerender } = render(<SelectionHarness items={items} />);

    expect(
      screen.queryByLabelText("انتخاب Show.S01E07.mkv برای هاردساب"),
    ).not.toBeInTheDocument();
    fireEvent.click(screen.getByText("نمایش بیشتر"));

    const e07 = screen.getByLabelText("انتخاب Show.S01E07.mkv برای هاردساب");
    fireEvent.click(e07);
    expect(e07).toBeChecked();
    expect(
      screen.getByLabelText("انتخاب Show.S01E06.mkv برای هاردساب"),
    ).not.toBeChecked();
    expect(
      screen.getByLabelText("انتخاب Show.S01E08.mkv برای هاردساب"),
    ).not.toBeChecked();
    expect(screen.getByTestId("checked-paths")).toHaveTextContent(
      "C:\\Media\\Show.S01E07.mkv",
    );

    // انتخاب مستقل یک قسمت بالاتر — فقط همان اضافه می‌شود.
    fireEvent.click(
      screen.getByLabelText("انتخاب Show.S01E02.mkv برای هاردساب"),
    );
    expect(screen.getByTestId("checked-paths")).toHaveTextContent(
      "C:\\Media\\Show.S01E02.mkv|C:\\Media\\Show.S01E07.mkv",
    );

    // به‌روزرسانی نتایج/ترتیب ورودی: انتخاب باید روی همان videoPath بماند.
    const updated = [...items].reverse().map((entry) => ({
      ...entry,
      outcome: {
        kind: "softSubbed" as const,
        videoPath: entry.videoPath,
      },
    }));
    rerender(<SelectionHarness items={updated} />);
    expect(
      screen.getByLabelText("انتخاب Show.S01E07.mkv برای هاردساب"),
    ).toBeChecked();
    expect(
      screen.getByLabelText("انتخاب Show.S01E02.mkv برای هاردساب"),
    ).toBeChecked();
    expect(
      screen.getByLabelText("انتخاب Show.S01E03.mkv برای هاردساب"),
    ).not.toBeChecked();
    expect(screen.getByTestId("checked-paths")).toHaveTextContent(
      "C:\\Media\\Show.S01E02.mkv|C:\\Media\\Show.S01E07.mkv",
    );

    // برداشتن تیک یک ردیف فقط همان ردیف را عوض می‌کند.
    fireEvent.click(
      screen.getByLabelText("انتخاب Show.S01E07.mkv برای هاردساب"),
    );
    expect(screen.getByTestId("checked-paths")).toHaveTextContent(
      "C:\\Media\\Show.S01E02.mkv",
    );
  });

  it("never toggles selection from play, subtitle, or row expansion actions", async () => {
    render(<SelectionHarness items={episodeItems(3)} />);

    const e02 = screen.getByLabelText("انتخاب Show.S01E02.mkv برای هاردساب");
    fireEvent.click(e02);
    expect(e02).toBeChecked();
    const row = e02.closest("details");
    expect(row).not.toBeNull();

    fireEvent.click(within(row!).getByRole("button", { name: "پخش" }));
    expect(e02).toBeChecked();
    expect(screen.getByTestId("checked-paths")).toHaveTextContent(
      "C:\\Media\\Show.S01E02.mkv",
    );

    fireEvent.click(within(row!).getByRole("button", { name: "زیرنویس" }));
    await waitFor(() =>
      expect(mocks.revealInStorage).toHaveBeenCalledWith(
        "C:\\Media\\Show.S01E02.fa.synced.srt",
      ),
    );
    expect(e02).toBeChecked();
    expect(screen.getByTestId("checked-paths")).toHaveTextContent(
      "C:\\Media\\Show.S01E02.mkv",
    );

    fireEvent.click(within(row!).getByText("Show.S01E02.mkv"));
    expect(e02).toBeChecked();
    expect(screen.getByTestId("checked-paths")).toHaveTextContent(
      "C:\\Media\\Show.S01E02.mkv",
    );

    const e03 = screen.getByLabelText("انتخاب Show.S01E03.mkv برای هاردساب");
    fireEvent.click(e03);
    expect(e02).toBeChecked();
    expect(e03).toBeChecked();
    expect(screen.getByTestId("checked-paths")).toHaveTextContent(
      "C:\\Media\\Show.S01E02.mkv|C:\\Media\\Show.S01E03.mkv",
    );
  });

  it("renders a large 200-episode series smoothly only after show-more and selects the last episode exactly", () => {
    const items = episodeItems(200);
    render(<SelectionHarness items={items} />);
    expect(screen.queryByLabelText("انتخاب Show.S01E200.mkv برای هاردساب")).not.toBeInTheDocument();
    fireEvent.click(screen.getByText("نمایش بیشتر"));
    expect(document.querySelectorAll("details.result-row")).toHaveLength(200);
    const e200 = screen.getByLabelText("انتخاب Show.S01E200.mkv برای هاردساب");
    fireEvent.click(e200);
    expect(e200).toBeChecked();
    expect(screen.getByTestId("checked-paths")).toHaveTextContent(
      "C:\\Media\\Show.S01E200.mkv",
    );
    expect(document.querySelectorAll("details.result-row")[0].className).toContain("result-row");
  });

  it("labels hardsub rows as non-editable and exposes the appearance action for styleable rows", () => {
    const onAppearance = vi.fn();
    render(
      <ResultsList
        items={[
          synced("C:\\Media\\Show.S01E01.mkv", "C:\\Media\\Show.S01E01.srt"),
          item("C:\\Media\\Show.S01E02.mkv", { outcome: { kind: "hardsubbed" } }),
        ]}
        runId="run-appearance"
        runActive={false}
        hardsubSelectMode={false}
        checked={new Set()}
        onToggleHardsub={vi.fn()}
        onRequestHardsub={vi.fn()}
        onImport={vi.fn()}
        onRedo={vi.fn()}
        redoBusy={new Set()}
        onRetry={vi.fn()}
        retryBusy={new Set()}
        onAppearance={onAppearance}
      />,
    );

    expect(screen.getByTestId("hardsub-appearance-locked")).toHaveTextContent(
      "قابل تغییر نیست",
    );
    const appearanceButtons = screen.getAllByRole("button", {
      name: "ظاهر زیرنویس",
    });
    expect(appearanceButtons).toHaveLength(1);
    fireEvent.click(appearanceButtons[0]);
    expect(onAppearance).toHaveBeenCalledTimes(1);
    expect(onAppearance).toHaveBeenCalledWith("C:\\Media\\Show.S01E01.mkv");
  });

  it("explains group and filename HardSub provenance without claiming per-file OCR", () => {
    renderList([
      item("C:\\Media\\Show.S02E04.mkv", {
        outcome: { kind: "hardsubbed" },
        hardsubProvenance: "group",
      }),
      item("C:\\Media\\Show.S02E05.HardSub.mkv", {
        outcome: { kind: "hardsubbed" },
        hardsubProvenance: "filename",
      }),
    ]);

    expect(screen.getByTestId("hardsub-group-provenance")).toHaveTextContent(
      "سه نمونهٔ مستقل",
    );
    expect(screen.getByTestId("hardsub-group-provenance")).toHaveTextContent(
      "تشخیص تصویری جداگانه‌ای برای این فایل اجرا نشد",
    );
    expect(screen.getByTestId("hardsub-filename-provenance")).toHaveTextContent(
      "نام فایل",
    );
  });

  it("explains uncertain automatic sync without calling the video quality low", () => {
    const technicalReason =
      "اطمینان همگام‌سازی خودکار کم بود — زیرنویس بدون تغییر زمانی ماند (آفست یافت‌شده: 36.110s)";
    renderList([
      item("C:\\Media\\Show.S01E05.mkv", {
        outcome: { kind: "unchangedLowQuality", reason: technicalReason },
      }),
    ]);

    expect(screen.getByText("نیازمند اقدام")).toBeInTheDocument();
    const detail = screen.getByTestId("result-outcome-detail");
    expect(detail).toHaveTextContent("اطمینان همگام‌سازی خودکار کافی نبود");
    expect(detail).toHaveTextContent("زمان‌بندی زیرنویس تغییر نکرد");
    expect(detail).toHaveTextContent("ویدیو دست‌نخورده ماند");
    expect(detail).toHaveAttribute("title", technicalReason);
    expect(detail).not.toHaveTextContent("کیفیت پایین");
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
