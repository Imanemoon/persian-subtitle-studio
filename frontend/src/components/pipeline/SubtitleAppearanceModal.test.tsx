import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { BundledFontStatus, SubtitleAppearance } from "../../types";
import type { PipelineItemSnapshot } from "../../types/pipeline";
import { SubtitleAppearanceModal } from "./SubtitleAppearanceModal";

const mocks = vi.hoisted(() => ({
  settings: {
    subtitleAppearance: null as SubtitleAppearance | null,
  } as { subtitleAppearance: SubtitleAppearance | null } | null,
  reloadSettings: vi.fn(async () => {}),
  listSubtitleFonts: vi.fn(
    async () =>
      ["Tahoma", "Vazirmatn", "Estedad", "Sahel", "Segoe UI"] as string[],
  ),
  listBundledSubtitleFonts: vi.fn(
    async (): Promise<BundledFontStatus[]> => [
      {
        family: "Vazirmatn",
        displayNameFa: "وزیرمتن",
        bundledReady: true,
        windowsAvailable: true,
        owned: true,
      },
      {
        family: "Estedad",
        displayNameFa: "استعداد",
        bundledReady: true,
        windowsAvailable: true,
        owned: false,
        detail: "از قبل نصب بود",
      },
      {
        family: "Sahel",
        displayNameFa: "ساحل",
        bundledReady: true,
        windowsAvailable: true,
        owned: true,
      },
    ],
  ),
  saveSubtitleAppearance: vi.fn(async (appearance: SubtitleAppearance) => appearance),
  applySubtitleAppearance: vi.fn(
    async (paths: string[], _appearance: SubtitleAppearance) => ({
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
  playVideo: vi.fn(async () => {}),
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
    listBundledSubtitleFonts: mocks.listBundledSubtitleFonts,
    saveSubtitleAppearance: mocks.saveSubtitleAppearance,
    applySubtitleAppearance: mocks.applySubtitleAppearance,
    playVideo: mocks.playVideo,
  },
}));

vi.mock("./SubtitlePreviewPlayer", () => ({
  default: ({
    videoPath,
    subtitlePath,
    appearance,
  }: {
    videoPath: string;
    subtitlePath: string | null;
    appearance: SubtitleAppearance;
  }) => (
    <div
      data-testid="mock-preview-player"
      data-video={videoPath}
      data-subtitle={subtitlePath ?? ""}
      data-font={appearance.fontName}
      data-size={String(appearance.fontSize)}
      data-primary={appearance.primaryColor}
      data-background={appearance.backgroundColor}
      data-opacity={String(appearance.backgroundOpacity)}
      data-outline-color={appearance.outlineColor}
      data-outline={String(appearance.outline)}
      data-shadow={String(appearance.shadow)}
      data-alignment={String(appearance.alignment)}
      data-margin={String(appearance.marginV)}
    />
  ),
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
    mocks.listSubtitleFonts.mockResolvedValue([
      "Tahoma",
      "Vazirmatn",
      "Estedad",
      "Sahel",
      "Segoe UI",
    ]);
    mocks.listBundledSubtitleFonts.mockResolvedValue([
      {
        family: "Vazirmatn",
        displayNameFa: "وزیرمتن",
        bundledReady: true,
        windowsAvailable: true,
        owned: true,
      },
      {
        family: "Estedad",
        displayNameFa: "استعداد",
        bundledReady: true,
        windowsAvailable: true,
        owned: false,
      },
      {
        family: "Sahel",
        displayNameFa: "ساحل",
        bundledReady: true,
        windowsAvailable: true,
        owned: true,
      },
    ]);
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

  it("renders a preview-first editor with real player props, Persian font labels and immediate control updates", async () => {
    renderModal();
    const preview = await screen.findByTestId("mock-preview-player");
    expect(screen.getByTestId("appearance-preview-caption")).toHaveTextContent(
      "پیش‌نمایش همان ویدیو",
    );
    expect(screen.getByTestId("bundled-font-status")).toHaveTextContent(
      "وزیرمتن",
    );
    expect(screen.getByTestId("bundled-font-status")).toHaveTextContent(
      "استعداد",
    );
    expect(screen.getByTestId("bundled-font-status")).toHaveTextContent("ساحل");

    // پیش‌نمایش/پخش‌کننده قبل از کنترل‌های ظاهر در DOM قرار دارد.
    const fontControl = screen.getByTestId("appearance-font");
    expect(
      preview.compareDocumentPosition(fontControl) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();

    const fontLabels = [...(fontControl as HTMLSelectElement).options].map(
      (option) => option.textContent ?? "",
    );
    expect(fontLabels.some((label) => label.includes("Vazirmatn — وزیرمتن"))).toBe(
      true,
    );
    expect(fontLabels.some((label) => label.includes("Estedad — استعداد"))).toBe(
      true,
    );
    expect(fontLabels.some((label) => label.includes("Sahel — ساحل"))).toBe(true);

    expect(preview).toHaveAttribute(
      "data-video",
      "C:\\Media\\Show.S01E01.mkv",
    );
    expect(preview).toHaveAttribute(
      "data-subtitle",
      "C:\\Media\\Show.S01E01.srt",
    );
    expect(preview).toHaveAttribute("data-font", "Vazirmatn");
    expect(preview).toHaveAttribute("data-size", "60");

    fireEvent.change(fontControl, { target: { value: "Estedad" } });
    expect(preview).toHaveAttribute("data-font", "Estedad");
    fireEvent.change(screen.getByTestId("appearance-font-size"), {
      target: { value: "80" },
    });
    expect(preview).toHaveAttribute("data-size", "80");
    fireEvent.change(screen.getByTestId("appearance-primary-color"), {
      target: { value: "#ff0000" },
    });
    expect(preview).toHaveAttribute("data-primary", "#FF0000");
    fireEvent.change(screen.getByTestId("appearance-background-color"), {
      target: { value: "#0000ff" },
    });
    fireEvent.change(screen.getByTestId("appearance-background-opacity"), {
      target: { value: "100" },
    });
    expect(preview).toHaveAttribute("data-background", "#0000FF");
    expect(preview).toHaveAttribute("data-opacity", "100");
    fireEvent.change(screen.getByTestId("appearance-outline-color"), {
      target: { value: "#00ff00" },
    });
    fireEvent.change(screen.getByTestId("appearance-outline"), {
      target: { value: "8" },
    });
    fireEvent.change(screen.getByTestId("appearance-shadow"), {
      target: { value: "3" },
    });
    expect(preview).toHaveAttribute("data-outline-color", "#00FF00");
    expect(preview).toHaveAttribute("data-outline", "8");
    expect(preview).toHaveAttribute("data-shadow", "3");
    fireEvent.change(screen.getByTestId("appearance-horizontal"), {
      target: { value: "left" },
    });
    fireEvent.change(screen.getByTestId("appearance-vertical"), {
      target: { value: "top" },
    });
    expect(preview).toHaveAttribute("data-alignment", "7");
    fireEvent.change(screen.getByTestId("appearance-margin-v"), {
      target: { value: "96" },
    });
    expect(preview).toHaveAttribute("data-margin", "96");
  });

  it("populates editable settings from appearance presets", async () => {
    renderModal();
    const preview = await screen.findByTestId("mock-preview-player");
    fireEvent.click(screen.getByTestId("appearance-preset-cinematic"));
    expect(screen.getByTestId("appearance-font")).toHaveValue("Estedad");
    expect(preview).toHaveAttribute("data-font", "Estedad");
    expect(preview).toHaveAttribute("data-primary", "#FFE7A3");
    expect(preview).toHaveAttribute("data-opacity", "45");
    expect(screen.getByTestId("appearance-preset-cinematic")).toHaveAttribute(
      "aria-pressed",
      "true",
    );

    fireEvent.click(screen.getByTestId("appearance-preset-noBackground"));
    expect(preview).toHaveAttribute("data-opacity", "0");
    expect(screen.getByTestId("appearance-preset-noBackground")).toHaveAttribute(
      "aria-pressed",
      "true",
    );

    fireEvent.click(screen.getByTestId("appearance-preset-classic"));
    expect(screen.getByTestId("appearance-font")).toHaveValue("Tahoma");
    expect(screen.getByTestId("appearance-font-size")).toHaveValue("56");
  });

  it("handles unavailable fonts gracefully and resets defaults locally", async () => {
    mocks.settings = {
      subtitleAppearance: { ...PRESET, fontName: "Missing Font" },
    };
    renderModal();
    await waitFor(() =>
      expect(
        screen.getByTestId("appearance-font-fallback-warning"),
      ).toBeVisible(),
    );
    const preview = screen.getByTestId("mock-preview-player");
    expect(preview).toHaveAttribute("data-font", "Missing Font");

    fireEvent.click(screen.getByTestId("appearance-reset"));
    expect(screen.getByTestId("appearance-font")).toHaveValue("Tahoma");
    expect(screen.getByTestId("appearance-font-size")).toHaveValue("56");
    expect(preview).toHaveAttribute("data-font", "Tahoma");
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
    expect(screen.getByTestId("mock-preview-player")).toHaveAttribute(
      "data-primary",
      "#FFFFFF",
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
    expect(
      await screen.findByText("ظاهر پیش‌فرض زیرنویس ذخیره شد."),
    ).toBeVisible();
  });

  it("applies to one selected episode or all styleable episodes, maps subtitle hints and excludes hardsub", async () => {
    renderModal(
      [
        synced("C:\\Media\\Show.S01E01.mkv"),
        softsubbed("C:\\Media\\Show.S01E02.mkv"),
        hardsubbed("C:\\Media\\Show.S01E03.mkv"),
      ],
      "C:\\Media\\Show.S01E02.mkv",
    );
    const preview = await screen.findByTestId("mock-preview-player");
    await waitFor(() =>
      expect(screen.getByTestId("appearance-font")).toHaveValue("Vazirmatn"),
    );
    // softSubbed درخواست زیرنویس خارجی ندارد؛ بک‌اند از Track داخلی استخراج می‌کند.
    expect(preview).toHaveAttribute("data-video", "C:\\Media\\Show.S01E02.mkv");
    expect(preview).toHaveAttribute("data-subtitle", "");

    const options = [
      ...(screen.getByTestId("appearance-target") as HTMLSelectElement).options,
    ].map((option) => option.value);
    expect(options).toEqual([
      "C:\\Media\\Show.S01E01.mkv",
      "C:\\Media\\Show.S01E02.mkv",
    ]);
    expect(screen.getByTestId("appearance-hardsub-note")).toBeVisible();
    expect(screen.queryByTestId("appearance-no-targets")).not.toBeInTheDocument();

    fireEvent.change(screen.getByTestId("appearance-target"), {
      target: { value: "C:\\Media\\Show.S01E01.mkv" },
    });
    await waitFor(() =>
      expect(screen.getByTestId("mock-preview-player")).toHaveAttribute(
        "data-subtitle",
        "C:\\Media\\Show.S01E01.srt",
      ),
    );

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
    expect(screen.queryByTestId("mock-preview-player")).not.toBeInTheDocument();
    expect(
      await screen.findByTestId("appearance-preview-no-target"),
    ).toHaveTextContent("هاردساب");
    expect(screen.getByTestId("appearance-no-targets")).toBeVisible();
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
    await screen.findByTestId("mock-preview-player");
    mocks.applySubtitleAppearance.mockRejectedValueOnce("disk full");
    fireEvent.click(screen.getByTestId("appearance-apply-one"));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "اعمال ظاهر ناموفق بود: disk full",
    );
  });
});
