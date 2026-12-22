import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { SubtitleAppearance } from "../../types";
import type { PipelineItemSnapshot } from "../../types/pipeline";
import { VideoPlayerModal } from "./VideoPlayerModal";

const mocks = vi.hoisted(() => ({
  playVideo: vi.fn(async (_path: string) => {}),
  onClose: vi.fn(),
}));

vi.mock("../../lib/api", () => ({
  api: { playVideo: mocks.playVideo },
}));

vi.mock("./SubtitlePreviewPlayer", () => ({
  default: ({
    videoPath,
    subtitlePath,
    subtitleEnabled,
    onOpenExternal,
  }: {
    videoPath: string;
    subtitlePath: string | null;
    subtitleEnabled?: boolean;
    onOpenExternal?: () => void;
  }) => (
    <div
      data-testid="shared-player-core"
      data-video={videoPath}
      data-subtitle={subtitlePath ?? ""}
      data-subtitle-enabled={String(subtitleEnabled !== false)}
    >
      <button type="button" onClick={onOpenExternal}>
        external-from-core
      </button>
    </div>
  ),
}));

const APPEARANCE: SubtitleAppearance = {
  fontName: "Vazirmatn",
  fontSize: 56,
  primaryColor: "#FFFFFF",
  outlineColor: "#000000",
  outline: 3,
  shadow: 0,
  backgroundColor: "#000000",
  backgroundOpacity: 65,
  alignment: 2,
  marginV: 56,
};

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

function renderModal(target: PipelineItemSnapshot | null) {
  return render(
    <VideoPlayerModal
      open={target !== null}
      item={target}
      appearance={APPEARANCE}
      onClose={mocks.onClose}
    />,
  );
}

beforeEach(() => {
  vi.clearAllMocks();
});

describe("VideoPlayerModal", () => {
  it("reuses the shared preview player core for a synced video with its subtitle", () => {
    renderModal(
      item("C:\\Media\\Show.S01E01.mkv", {
        outcome: {
          kind: "synced",
          outputPath: "C:\\Media\\Show.S01E01.fa.synced.srt",
        },
      }),
    );

    const core = screen.getByTestId("shared-player-core");
    expect(core).toHaveAttribute("data-video", "C:\\Media\\Show.S01E01.mkv");
    expect(core).toHaveAttribute(
      "data-subtitle",
      "C:\\Media\\Show.S01E01.fa.synced.srt",
    );
    expect(core).toHaveAttribute("data-subtitle-enabled", "true");
    expect(screen.getByTestId("internal-player-modal")).toHaveTextContent(
      "پخش داخلی",
    );
  });

  it("plays a hardsubbed video through the same core without loading an external subtitle", () => {
    renderModal(
      item("C:\\Media\\Show.S01E02.mkv", {
        outcome: { kind: "hardsubbed" },
      }),
    );

    const core = screen.getByTestId("shared-player-core");
    expect(core).toHaveAttribute("data-subtitle-enabled", "false");
    expect(core).toHaveAttribute("data-subtitle", "");
    expect(screen.getByTestId("internal-player-modal")).toHaveTextContent(
      "داخل تصویر حک شده",
    );
  });

  it("keeps subtitle rendering enabled for soft-subbed video with automatic embedded-track detection and external fallback", () => {
    renderModal(
      item("C:\\Media\\Show.S01E03.mkv", {
        outcome: {
          kind: "softSubbed",
          videoPath: "C:\\Media\\Show.S01E03.mkv",
        },
        placedPath: "C:\\Media\\Show.S01E03.fa.srt",
      }),
    );
    const core = screen.getByTestId("shared-player-core");
    expect(core).toHaveAttribute("data-subtitle", "");
    expect(core).toHaveAttribute("data-subtitle-enabled", "true");

    fireEvent.click(screen.getByRole("button", { name: /پخش‌کنندهٔ بیرونی/ }));
    expect(mocks.playVideo).toHaveBeenCalledWith("C:\\Media\\Show.S01E03.mkv");
    fireEvent.click(screen.getByText("external-from-core"));
    expect(mocks.playVideo).toHaveBeenCalledTimes(2);
  });
});
