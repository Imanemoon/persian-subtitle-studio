import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { PipelineItemSnapshot } from "../../types/pipeline";
import { GlobalRecoveryPanel } from "./GlobalRecoveryPanel";

const mocks = vi.hoisted(() => ({
  openInternetSearch: vi.fn(async (path: string) => ({
    query: `query:${path}`,
    launched: true,
    message: "صفحهٔ جست‌وجو در Chrome باز شد.",
  })),
  onOpenBatchImport: vi.fn(),
  onOpenSingleImport: vi.fn(),
}));

vi.mock("../../lib/api", () => ({
  api: { openInternetSearch: mocks.openInternetSearch },
}));

function failed(path: string, flags = { search: true, import: true }) {
  return {
    videoPath: path,
    videoFileName: path,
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

describe("GlobalRecoveryPanel", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.openInternetSearch.mockImplementation(async (path: string) => ({
      query: `query:${path}`,
      launched: true,
      message: "صفحهٔ جست‌وجو در Chrome باز شد.",
    }));
  });

  it("shows both global actions for a multi-episode missing batch and preserves episode context", async () => {
    const items = [
      failed("C:\\Media\\Show.S01E01.mkv"),
      failed("C:\\Media\\Show.S01E02.mkv"),
    ];
    render(
      <GlobalRecoveryPanel
        items={items}
        onOpenBatchImport={mocks.onOpenBatchImport}
        onOpenSingleImport={mocks.onOpenSingleImport}
      />,
    );

    expect(screen.getByTestId("global-recovery-panel")).toBeInTheDocument();
    const select = screen.getByLabelText("قسمت برای جست‌وجوی اینترنتی");
    expect(select).toHaveValue("C:\\Media\\Show.S01E01.mkv");
    fireEvent.change(select, {
      target: { value: "C:\\Media\\Show.S01E02.mkv" },
    });
    expect(select).toHaveValue("C:\\Media\\Show.S01E02.mkv");

    fireEvent.click(
      screen.getByRole("button", { name: "جست‌وجوی زیرنویس در اینترنت" }),
    );
    await waitFor(() =>
      expect(mocks.openInternetSearch).toHaveBeenCalledWith(
        "C:\\Media\\Show.S01E02.mkv",
      ),
    );
    expect(await screen.findByTestId("global-recovery-message")).toHaveTextContent(
      "query:C:\\Media\\Show.S01E02.mkv",
    );

    fireEvent.click(
      screen.getByRole("button", { name: /افزودن زیرنویس از فایل یا ZIP/ }),
    );
    expect(mocks.onOpenBatchImport).toHaveBeenCalledTimes(1);
    expect(mocks.onOpenSingleImport).not.toHaveBeenCalled();
  });

  it("uses single-import flow and a static episode label for a single failed video", () => {
    const only = failed("C:\\Media\\Movie.2024.mkv");
    render(
      <GlobalRecoveryPanel
        items={[only]}
        onOpenBatchImport={mocks.onOpenBatchImport}
        onOpenSingleImport={mocks.onOpenSingleImport}
      />,
    );
    expect(screen.getByTestId("global-recovery-search-target")).toHaveTextContent(
      "Movie.2024.mkv",
    );
    fireEvent.click(
      screen.getByRole("button", { name: /افزودن زیرنویس از فایل یا ZIP/ }),
    );
    expect(mocks.onOpenSingleImport).toHaveBeenCalledWith(only);
    expect(mocks.onOpenBatchImport).not.toHaveBeenCalled();
  });

  it("reports search failures and hides actions that are not permitted", async () => {
    mocks.openInternetSearch.mockRejectedValueOnce("Chrome unavailable");
    const { rerender } = render(
      <GlobalRecoveryPanel
        items={[failed("C:\\Media\\A.S01E01.mkv")]}
        onOpenBatchImport={mocks.onOpenBatchImport}
        onOpenSingleImport={mocks.onOpenSingleImport}
      />,
    );
    fireEvent.click(
      screen.getByRole("button", { name: "جست‌وجوی زیرنویس در اینترنت" }),
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "آماده‌سازی جست‌وجو ناموفق بود: Chrome unavailable",
    );

    rerender(
      <GlobalRecoveryPanel
        items={[
          failed("C:\\Media\\B.S01E01.mkv", { search: false, import: true }),
        ]}
        onOpenBatchImport={mocks.onOpenBatchImport}
        onOpenSingleImport={mocks.onOpenSingleImport}
      />,
    );
    expect(
      screen.queryByRole("button", { name: "جست‌وجوی زیرنویس در اینترنت" }),
    ).not.toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: /افزودن زیرنویس از فایل یا ZIP/ }),
    ).toBeInTheDocument();

    rerender(
      <GlobalRecoveryPanel
        items={[
          failed("C:\\Media\\C.S01E01.mkv", { search: true, import: false }),
        ]}
        onOpenBatchImport={mocks.onOpenBatchImport}
        onOpenSingleImport={mocks.onOpenSingleImport}
      />,
    );
    expect(
      screen.getByRole("button", { name: "جست‌وجوی زیرنویس در اینترنت" }),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: /افزودن زیرنویس از فایل یا ZIP/ }),
    ).not.toBeInTheDocument();
  });
});
