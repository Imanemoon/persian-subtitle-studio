import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { SubtitleAppearance } from "../../types";
import type { PipelineItemSnapshot } from "../../types/pipeline";
import { SubtitleAppearanceModal } from "./SubtitleAppearanceModal";

const mocks = vi.hoisted(() => ({
  settings: {
    subtitleAppearance: null as SubtitleAppearance | null,
  } as { subtitleAppearance: SubtitleAppearance | null } | null,
  reloadSettings: vi.fn(async () => {}),
  listSubtitleFonts: vi.fn(async () => ["Tahoma", "Vazirmatn", "Segoe UI"] as string[]),
  saveSubtitleAppearance: vi.fn(async (appearance: SubtitleAppearance) => appearance),
  applySubtitleAppearance: vi.fn(
    async (
      paths: string[],
      _appearance: SubtitleAppearance,
    ) => ({
      items: paths.map((path) => ({
        videoPath: path,
        videoFileName: path.split("\\").pop()!,
        status: "assSidecar" as const,
        outputPath: path.replace(/\.mkv$/i, ".styled.ass"),
        format: "ass",
        reason: "فایل ASS کنار ویدیو ساخته شد.",
      })),
    }),
  ),
  onClose: vi.fn(),
}));

vi.mock("../../hooks/useAppData", () => ({
  useAppData: () => ({
    settings: mocks.settings,
    reloadSettings: mocks.reloadSettings,
  }),
}));

vi.mock("../../lib/api", () => ({
  api: {
    listSubtitleFonts: mocks.listSubtitleFonts,
    saveSubtitleAppearance: mocks.saveSubtitleAppearance,
    applySubtitleAppearance: mocks.applySubtitleAppearance,
  },
}));

const PRESET: SubtitleAppearance = {
  fontName: "Vazirmatn",
  fontSize: 60,
  primaryColor: "#FFFFFF",
  outlineColor: "#000000",
  outline: 3,
  shadow: 0,
  backgroundColor: "#000000",
  backgroundOpacity: 65,
  alignment: 2,
  marginV: 56,
};

function synced(path: string): PipelineItemSnapshot {
  return {
    videoPath: path,
    videoFileName: path.split("\\").pop()!,
    stage: "done",
    stageStatus: { kind: "done" },
    finalized: true,
    outcome: { kind: "synced", outputPath: path.replace(/\.mkv$/i, ".srt") },
  };
}

function softsubbed(path: string): PipelineItemSnapshot {
  return {
    videoPath: path,
    videoFileName: path.split("\\").pop()!,
    stage: "done",
    stageStatus: { kind: "done" },
    finalized: true,
    outcome: { kind: "softSubbed", videoPath: path },
  };
}

function hardsubbed(path: string): PipelineItemSnapshot {
  return {
    videoPath: path,
    videoFileName: path.split("\\").pop()!,
    stage: "done",
    stageStatus: { kind: "done" },
    finalized: true,
    outcome: { kind: "hardsubbed" },
  };
}

function renderModal(
  items: PipelineItemSnapshot[] = [
    synced("C:\\Media\\Show.S01E01.mkv"),
    softsubbed("C:\\Media\\Show.S01E02.mkv"),
    hardsubbed("C:\\Media\\Show.S01E03.mkv"),
  ],
  initialTargetPath: string | null = null,
) {
  return render(
    <SubtitleAppearanceModal
      open
      items={items}
      initialTargetPath={initialTargetPath}
      onClose={mocks.onClose}
    />,
  );
}

describe("SubtitleAppearanceModal", () => {
  beforeEach(() => {
    mocks.settings = { subtitleAppearance: { ...PRESET } };
    mocks.listSubtitleFonts.mockResolvedValue(["Tahoma", "Vazirmatn", "Segoe UI"]);
    mocks.saveSubtitleAppearance.mockImplementation(async (appearance) => appearance);
    mocks.applySubtitleAppearance.mockImplementation(async (paths) => ({
      items: paths.map((path) => ({
        videoPath: path,
        videoFileName: path.split("\\").pop()!,
        status: "assSidecar" as const,
        outputPath: path.replace(/\.mkv$/i, ".styled.ass"),
        format: "ass",
        reason: "فایل ASS کنار ویدیو ساخته شد.",
      })),
    }));
    vi.clearAllMocks();
  });

  it("renders a clearly labeled live preview that updates immediately for every style control", async () => {
    const { container } = renderModal();
    await waitFor(() =>
      expect(screen.getByTestId("appearance-font")).toHaveValue("Vazirmatn"),
    );

    expect(container.querySelector("video")).toBeNull();
    expect(
      screen.getByText(/پیش‌نمایش — پخش واقعی نیست/),
    ).toBeVisible();
    const preview = screen.getByTestId("appearance-preview-text");
    expect(preview).toHaveTextContent("سلام! این یک پیش‌نمایش");
    expect(preview.style.fontFamily).toContain("Vazirmatn");
    expect(preview.style.fontSize).toBe("20px");

    fireEvent.change(screen.getByTestId("appearance-font"), {
      target: { value: "Tahoma" },
    });
    expect(preview.style.fontFamily).toContain("Tahoma");

    fireEvent.change(screen.getByTestId("appearance-font-size"), {
      target: { value: "80" },
    });
    expect(preview.style.fontSize).toBe("27px");

    fireEvent.change(screen.getByTestId("appearance-primary-color"), {
      target: { value: "#ff0000" },
    });
    expect(preview.style.color).toBe("rgb(255, 0, 0)");

    fireEvent.change(screen.getByTestId("appearance-background-color"), {
      target: { value: "#0000ff" },
    });
    fireEvent.change(screen.getByTestId("appearance-background-opacity"), {
      target: { value: "100" },
    });
    expect(preview.style.backgroundColor).toBe("rgb(0, 0, 255)");

    fireEvent.change(screen.getByTestId("appearance-outline-color"), {
      target: { value: "#00ff00" },
    });
    fireEvent.change(screen.getByTestId("appearance-outline"), {
      target: { value: "8" },
    });
    const styleText = preview.getAttribute("style") ?? "";
    expect(styleText).toContain("-webkit-text-stroke");
    expect(styleText).toContain("rgb(0, 255, 0)");

    fireEvent.change(screen.getByTestId("appearance-horizontal"), {
      target: { value: "right" },
    });
    fireEvent.change(screen.getByTestId("appearance-vertical"), {
      target: { value: "top" },
    });
    expect(screen.getByTestId("appearance-preview-text").parentElement).toHaveStyle({
      textAlign: "right",
    });
    expect(screen.getByTestId("appearance-preview")).toHaveStyle({
      justifyContent: "flex-start",
    });
  });

  it("handles unavailable fonts gracefully and resets defaults locally", async () => {
    mocks.settings = {
      subtitleAppearance: { ...PRESET, fontName: "Missing Font" },
    };
    renderModal();
    expect(
      await screen.findByTestId("appearance-font-fallback-warning"),
    ).toBeVisible();
    const preview = screen.getByTestId("appearance-preview-text");
    expect(preview.style.fontFamily).toContain("Missing Font");
    expect(preview.style.fontFamily).toContain("Tahoma");

    fireEvent.click(screen.getByTestId("appearance-reset"));
    expect(screen.getByTestId("appearance-font")).toHaveValue("Tahoma");
    expect(screen.getByTestId("appearance-font-size")).toHaveValue("56");
    expect(preview.style.fontFamily).toContain("Tahoma");
    expect(
      screen.queryByTestId("appearance-font-fallback-warning"),
    ).not.toBeInTheDocument();
    expect(mocks.saveSubtitleAppearance).not.toHaveBeenCalled();
  });

  it("normalizes invalid saved appearance before editing", async () => {
    mocks.settings = {
      subtitleAppearance: {
        ...PRESET,
        fontName: "bad,name",
        primaryColor: "not-a-color",
        fontSize: 999,
        alignment: 0,
      },
    };
    renderModal();
    await waitFor(() =>
      expect(screen.getByTestId("appearance-font")).toHaveValue("Tahoma"),
    );
    expect(screen.getByTestId("appearance-font-size")).toHaveValue("160");
    expect(screen.getByTestId("appearance-primary-color")).toHaveValue("#ffffff");
    expect(screen.getByTestId("appearance-preview-text").style.color).toBe(
      "rgb(255, 255, 255)",
    );
  });

  it("saves the default preset through the settings command and reloads settings", async () => {
    renderModal();
    await waitFor(() =>
      expect(screen.getByTestId("appearance-font")).toHaveValue("Vazirmatn"),
    );
    fireEvent.change(screen.getByTestId("appearance-font-size"), {
      target: { value: "76" },
    });
    fireEvent.click(screen.getByTestId("appearance-save"));
    await waitFor(() =>
      expect(mocks.saveSubtitleAppearance).toHaveBeenCalledWith(
        expect.objectContaining({ fontName: "Vazirmatn", fontSize: 76 }),
      ),
    );
    await waitFor(() => expect(mocks.reloadSettings).toHaveBeenCalledTimes(1));
    expect(await screen.findByText("ظاهر پیش‌فرض زیرنویس ذخیره شد.")).toBeVisible();
  });

  it("applies to one selected episode or all styleable episodes and excludes hardsub", async () => {
    renderModal();
    await waitFor(() =>
      expect(screen.getByTestId("appearance-font")).toHaveValue("Vazirmatn"),
    );
    const options = [...screen.getByTestId("appearance-target").querySelectorAll("option")].map(
      (option) => option.value,
    );
    expect(options).toEqual([
      "C:\\Media\\Show.S01E01.mkv",
      "C:\\Media\\Show.S01E02.mkv",
    ]);
    expect(
      screen.getByTestId("appearance-hardsub-note"),
    ).toHaveTextContent("هاردساب");
    expect(screen.queryByTestId("appearance-no-targets")).not.toBeInTheDocument();

    fireEvent.click(screen.getByTestId("appearance-apply-one"));
    await waitFor(() =>
      expect(mocks.applySubtitleAppearance).toHaveBeenCalledWith(
        ["C:\\Media\\Show.S01E01.mkv"],
        expect.objectContaining({ fontName: "Vazirmatn" }),
      ),
    );
    expect(await screen.findByTestId("appearance-apply-result")).toHaveTextContent(
      "خروجی ساخته‌شده: 1",
    );

    fireEvent.change(screen.getByTestId("appearance-target"), {
      target: { value: "C:\\Media\\Show.S01E02.mkv" },
    });
    fireEvent.click(screen.getByTestId("appearance-apply-one"));
    await waitFor(() =>
      expect(mocks.applySubtitleAppearance).toHaveBeenLastCalledWith(
        ["C:\\Media\\Show.S01E02.mkv"],
        expect.any(Object),
      ),
    );

    fireEvent.click(screen.getByTestId("appearance-apply-all"));
    await waitFor(() =>
      expect(mocks.applySubtitleAppearance).toHaveBeenLastCalledWith(
        ["C:\\Media\\Show.S01E01.mkv", "C:\\Media\\Show.S01E02.mkv"],
        expect.any(Object),
      ),
    );
  });

  it("does not offer styling for hardsub-only results and reports apply failures", async () => {
    const { rerender } = render(
      <SubtitleAppearanceModal
        open
        items={[hardsubbed("C:\\Media\\OnlyHardsub.mkv")]}
        onClose={mocks.onClose}
      />,
    );
    await waitFor(() =>
      expect(screen.getByTestId("appearance-no-targets")).toBeVisible(),
    );
    expect(screen.getByTestId("appearance-hardsub-note")).toBeVisible();
    expect(screen.getByTestId("appearance-apply-one")).toBeDisabled();
    expect(screen.getByTestId("appearance-apply-all")).toBeDisabled();

    rerender(
      <SubtitleAppearanceModal
        open
        items={[synced("C:\\Media\\Fail.S01E01.mkv")]}
        onClose={mocks.onClose}
      />,
    );
    mocks.applySubtitleAppearance.mockRejectedValueOnce("disk full");
    fireEvent.click(screen.getByTestId("appearance-apply-one"));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "اعمال ظاهر ناموفق بود: disk full",
    );
  });
});
