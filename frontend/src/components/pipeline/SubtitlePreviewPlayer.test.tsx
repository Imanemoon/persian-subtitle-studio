import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { SubtitleAppearance } from "../../types";
import SubtitlePreviewPlayer from "./SubtitlePreviewPlayer";

const mocks = vi.hoisted(() => {
  const instances: Array<{
    options: Record<string, unknown>;
    ready: Promise<void>;
    renderer: {
      setTrack: ReturnType<typeof vi.fn>;
      addFonts: ReturnType<typeof vi.fn>;
      setDefaultFont: ReturnType<typeof vi.fn>;
      setTrackByUrl: ReturnType<typeof vi.fn>;
      _resizeCanvas: ReturnType<typeof vi.fn>;
    };
    destroy: ReturnType<typeof vi.fn>;
    resize: ReturnType<typeof vi.fn>;
    manualRender: ReturnType<typeof vi.fn>;
  }> = [];
  class FakeJASSUB {
    options: Record<string, unknown>;
    ready = Promise.resolve();
    renderer = {
      setTrack: vi.fn(async () => {}),
      addFonts: vi.fn(async () => {}),
      setDefaultFont: vi.fn(async () => {}),
      setTrackByUrl: vi.fn(async () => {}),
      _resizeCanvas: vi.fn(async () => {}),
    };
    destroy = vi.fn(async () => {});
    resize = vi.fn(async () => {});
    manualRender = vi.fn(async () => {});
    constructor(options: Record<string, unknown>) {
      this.options = options;
      instances.push(this);
      const video = options.video as HTMLVideoElement | undefined;
      if (video) {
        const canvas = document.createElement("canvas");
        canvas.className = "JASSUB";
        video.insertAdjacentElement("afterend", canvas);
      }
    }
  }
  return {
    instances,
    FakeJASSUB,
    preparePreviewMedia: vi.fn(),
    releasePreviewMedia: vi.fn(async () => true),
    buildSubtitlePreviewAss: vi.fn(),
    previewFontToken: vi.fn(async () => null as string | null),
    playVideo: vi.fn(async () => {}),
  };
});

vi.mock("jassub", () => ({
  default: mocks.FakeJASSUB,
}));

vi.mock("../../lib/api", () => ({
  api: {
    preparePreviewMedia: mocks.preparePreviewMedia,
    releasePreviewMedia: mocks.releasePreviewMedia,
    buildSubtitlePreviewAss: mocks.buildSubtitlePreviewAss,
    previewFontToken: mocks.previewFontToken,
    playVideo: mocks.playVideo,
  },
}));

const APPEARANCE: SubtitleAppearance = {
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

function assFor(appearance: SubtitleAppearance): string {
  return `[Script Info]\n[V4+ Styles]\nStyle: Default,${appearance.fontName},${appearance.fontSize}\n[Events]\nDialogue: 0,0:00:00.00,0:00:05.00,Default,,0,0,0,,سلام`;
}

const originalPlay = HTMLMediaElement.prototype.play;
const originalPause = HTMLMediaElement.prototype.pause;
const originalLoad = HTMLMediaElement.prototype.load;

describe("SubtitlePreviewPlayer", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.instances.length = 0;
    mocks.preparePreviewMedia.mockResolvedValue({
      playable: true,
      token: "m-token-1",
      videoFileName: "Show.S01E01.mkv",
      videoCodec: "h264",
      audioCodec: "aac",
      previewContainer: "mp4",
      remuxed: true,
      audioInPreview: true,
      notice: "برای پیش‌نمایش موقتاً به MP4 منتقل شد.",
    });
    mocks.buildSubtitlePreviewAss.mockImplementation(
      async (
        _videoPath: string,
        _subtitlePath: string | null,
        appearance: SubtitleAppearance,
      ) => ({
        ass: assFor(appearance),
        cueCount: 1,
        sourceKind: "srt",
        sourceLabel: "Show.S01E01.srt",
      }),
    );
    mocks.releasePreviewMedia.mockResolvedValue(true);
    HTMLMediaElement.prototype.play = vi.fn(function (this: HTMLMediaElement) {
      Object.defineProperty(this, "paused", {
        configurable: true,
        value: false,
      });
      this.dispatchEvent(new Event("play"));
      return Promise.resolve();
    });
    HTMLMediaElement.prototype.pause = vi.fn(function (this: HTMLMediaElement) {
      Object.defineProperty(this, "paused", {
        configurable: true,
        value: true,
      });
      this.dispatchEvent(new Event("pause"));
    });
    HTMLMediaElement.prototype.load = vi.fn();
  });

  afterEach(() => {
    HTMLMediaElement.prototype.play = originalPlay;
    HTMLMediaElement.prototype.pause = originalPause;
    HTMLMediaElement.prototype.load = originalLoad;
    Reflect.deleteProperty(HTMLVideoElement.prototype, "requestVideoFrameCallback");
    Reflect.deleteProperty(HTMLVideoElement.prototype, "cancelVideoFrameCallback");
  });

  async function markVideoReady(video: HTMLVideoElement) {
    await waitFor(() => expect(video.getAttribute("src")).toBeTruthy());
    Object.defineProperty(video, "videoWidth", {
      configurable: true,
      value: 1280,
    });
    Object.defineProperty(video, "videoHeight", {
      configurable: true,
      value: 720,
    });
    Object.defineProperty(video, "readyState", {
      configurable: true,
      value: 2,
    });
    fireEvent.loadedMetadata(video);
    fireEvent.loadedData(video);
  }

  it("shows a loading state until the first video frame is ready and never exposes a silent black stage", async () => {
    const deferred: { resolve?: (info: Record<string, unknown>) => void } = {};
    const info = {
      playable: true,
      token: "m-token-1",
      videoFileName: "Show.S01E01.mkv",
      videoCodec: "h264",
      audioCodec: "aac",
      previewContainer: "mp4",
      remuxed: true,
      audioInPreview: true,
      notice: null,
    };
    mocks.preparePreviewMedia.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          deferred.resolve = resolve;
        }),
    );
    render(
      <SubtitlePreviewPlayer
        videoPath={"C:\\Media\\Show.S01E01.mkv"}
        subtitlePath={null}
        appearance={APPEARANCE}
        onOpenExternal={vi.fn()}
      />,
    );
    expect(await screen.findByTestId("preview-loading")).toHaveTextContent(
      "در حال آماده‌سازی پیش‌نمایش ویدیو…",
    );
    expect(mocks.preparePreviewMedia).toHaveBeenCalledWith(
      "C:\\Media\\Show.S01E01.mkv",
    );
    expect(screen.queryByTestId("preview-error")).not.toBeInTheDocument();
    deferred.resolve?.(info);
    const video = screen.getByTestId("preview-video") as HTMLVideoElement;
    expect(await screen.findByTestId("preview-video-loading")).toHaveTextContent(
      "در حال بارگذاری تصویر ویدیو…",
    );
    await markVideoReady(video);
    await waitFor(() =>
      expect(screen.queryByTestId("preview-video-loading")).not.toBeInTheDocument(),
    );
    expect(screen.queryByTestId("preview-error")).not.toBeInTheDocument();
  });

  it("shows an actionable fallback when the video element cannot play the stream", async () => {
    const onOpenExternal = vi.fn();
    render(
      <SubtitlePreviewPlayer
        videoPath={"C:\\Media\\Show.S01E01.mkv"}
        subtitlePath={null}
        appearance={APPEARANCE}
        onOpenExternal={onOpenExternal}
      />,
    );
    const video = screen.getByTestId("preview-video") as HTMLVideoElement;
    await waitFor(() => expect(video.getAttribute("src")).toBeTruthy());
    fireEvent.error(video);
    expect(await screen.findByTestId("preview-error")).toHaveTextContent(
      "پخش‌کنندهٔ بیرونی",
    );
    expect(screen.queryByTestId("preview-video-loading")).not.toBeInTheDocument();
    fireEvent.click(screen.getByTestId("preview-external-fallback"));
    expect(onOpenExternal).toHaveBeenCalledTimes(1);
    expect(mocks.instances).toHaveLength(0);
  });

  it("detaches the video source before releasing its preview token on unmount", async () => {
    const order: string[] = [];
    mocks.releasePreviewMedia.mockImplementationOnce(async () => {
      const video = document.querySelector("video");
      order.push(`release:src=${video?.getAttribute("src") ?? "none"}`);
      return true;
    });
    const { unmount } = render(
      <SubtitlePreviewPlayer
        videoPath={"C:\\Media\\Show.S01E01.mkv"}
        subtitlePath={null}
        appearance={APPEARANCE}
      />,
    );
    await waitFor(() =>
      expect(
        (screen.getByTestId("preview-video") as HTMLVideoElement).getAttribute("src"),
      ).toBeTruthy(),
    );
    unmount();
    await waitFor(() =>
      expect(mocks.releasePreviewMedia).toHaveBeenCalledWith("m-token-1"),
    );
    expect(order[0]).toBe("release:src=none");
  });

  it("releases a token that arrives after the modal was already closed", async () => {
    const deferred: { resolve?: (info: Record<string, unknown>) => void } = {};
    mocks.preparePreviewMedia.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          deferred.resolve = resolve;
        }),
    );
    const { unmount } = render(
      <SubtitlePreviewPlayer
        videoPath={"C:\\Media\\Show.S01E01.mkv"}
        subtitlePath={null}
        appearance={APPEARANCE}
      />,
    );
    expect(screen.getByTestId("preview-loading")).toBeInTheDocument();
    unmount();
    deferred.resolve?.({
      playable: true,
      token: "late-token",
      videoFileName: "Show.S01E01.mkv",
      remuxed: true,
      audioInPreview: true,
    });
    await waitFor(() =>
      expect(mocks.releasePreviewMedia).toHaveBeenCalledWith("late-token"),
    );
  });

  it("loads video and ASS, initializes one JASSUB, updates track on style changes and cleans everything on unmount", async () => {
    const onOpenExternal = vi.fn();
    const { rerender, unmount } = render(
      <SubtitlePreviewPlayer
        videoPath={"C:\\Media\\Show.S01E01.mkv"}
        subtitlePath={"C:\\Media\\Show.S01E01.srt"}
        appearance={APPEARANCE}
        onOpenExternal={onOpenExternal}
      />,
    );

    await waitFor(() =>
      expect(mocks.preparePreviewMedia).toHaveBeenCalledWith(
        "C:\\Media\\Show.S01E01.mkv",
      ),
    );
    await waitFor(() =>
      expect(mocks.buildSubtitlePreviewAss).toHaveBeenCalledWith(
        "C:\\Media\\Show.S01E01.mkv",
        "C:\\Media\\Show.S01E01.srt",
        APPEARANCE,
      ),
    );
    await markVideoReady(
      screen.getByTestId("preview-video") as HTMLVideoElement,
    );
    await waitFor(() => expect(mocks.instances).toHaveLength(1));
    const instance = mocks.instances[0];
    expect(instance.options.queryFonts).toBe(false);
    expect(instance.options.fonts).toEqual(
      expect.arrayContaining(["/fonts/Vazirmatn-Regular.ttf"]),
    );
    expect(instance.options.workerUrl).toBeTruthy();
    expect(instance.options.modernWasmUrl).toBe("/jassub/jassub-worker-modern.wasm");
    expect(instance.options.wasmUrl).toBe("/jassub/jassub-worker.wasm");
    await waitFor(() =>
      expect(screen.getByTestId("preview-notice")).toHaveTextContent(
        "MP4",
      ),
    );
    await waitFor(() =>
      expect(instance.renderer.setTrack).toHaveBeenCalledWith(
        expect.stringContaining("Style: Default,Vazirmatn,60"),
      ),
    );
    await waitFor(() =>
      expect(
        document.querySelector('[data-testid="preview-subtitle-canvas"]'),
      ).toBeTruthy(),
    );

    // تغییر تنظیمات: همان instance می‌ماند و فقط ASS/فونت به‌روزرسانی می‌شود.
    rerender(
      <SubtitlePreviewPlayer
        videoPath={"C:\\Media\\Show.S01E01.mkv"}
        subtitlePath={"C:\\Media\\Show.S01E01.srt"}
        appearance={{ ...APPEARANCE, fontName: "Sahel", fontSize: 72 }}
        onOpenExternal={onOpenExternal}
      />,
    );
    await waitFor(() =>
      expect(mocks.buildSubtitlePreviewAss).toHaveBeenLastCalledWith(
        "C:\\Media\\Show.S01E01.mkv",
        "C:\\Media\\Show.S01E01.srt",
        expect.objectContaining({ fontName: "Sahel", fontSize: 72 }),
      ),
    );
    await waitFor(() =>
      expect(instance.renderer.setTrack).toHaveBeenCalledWith(
        expect.stringContaining("Style: Default,Sahel,72"),
      ),
    );
    expect(mocks.instances).toHaveLength(1);

    unmount();
    expect(
      (document.querySelector("video") as HTMLVideoElement | null)?.getAttribute(
        "src",
      ) ?? null,
    ).toBeNull();
    await waitFor(() =>
      expect(mocks.releasePreviewMedia).toHaveBeenCalledWith("m-token-1"),
    );
    await waitFor(() => expect(instance.destroy).toHaveBeenCalledTimes(1));
  });

  it("supports play/pause, seek, time display and mute controls", async () => {
    render(
      <SubtitlePreviewPlayer
        videoPath={"C:\\Media\\Show.S01E01.mkv"}
        subtitlePath={null}
        appearance={APPEARANCE}
      />,
    );
    const video = screen.getByTestId("preview-video") as HTMLVideoElement;
    await markVideoReady(video);
    await waitFor(() =>
      expect(screen.queryByTestId("preview-video-loading")).not.toBeInTheDocument(),
    );
    Object.defineProperty(video, "duration", {
      configurable: true,
      value: 120,
    });
    Object.defineProperty(video, "paused", {
      configurable: true,
      writable: true,
      value: true,
    });
    Object.defineProperty(video, "currentTime", {
      configurable: true,
      writable: true,
      value: 0,
    });
    video.dispatchEvent(new Event("loadedmetadata"));
    await waitFor(() =>
      expect(screen.getByTestId("preview-time")).toHaveTextContent("00:00 / 02:00"),
    );

    fireEvent.click(screen.getByTestId("preview-play-toggle"));
    expect(HTMLMediaElement.prototype.play).toHaveBeenCalled();
    await waitFor(() =>
      expect(screen.getByTestId("preview-play-toggle")).toHaveAttribute(
        "aria-label",
        "توقف",
      ),
    );

    const seek = screen.getByTestId("preview-seek") as HTMLInputElement;
    fireEvent.change(seek, { target: { value: "65" } });
    expect(video.currentTime).toBe(65);
    video.dispatchEvent(new Event("timeupdate"));
    await waitFor(() =>
      expect(screen.getByTestId("preview-time")).toHaveTextContent(
        "01:05 / 02:00",
      ),
    );

    fireEvent.click(screen.getByTestId("preview-play-toggle"));
    expect(HTMLMediaElement.prototype.pause).toHaveBeenCalled();
    fireEvent.click(screen.getByTestId("preview-mute-toggle"));
    expect(video.muted).toBe(true);
  });

  it("waits for a real presented video frame before starting JASSUB or enabling playback", async () => {
    const frameCallbacks: Array<(now: number, meta: { mediaTime: number; width: number; height: number }) => void> = [];
    const requestVideoFrameCallback = vi.fn(
      (callback: (now: number, meta: { mediaTime: number; width: number; height: number }) => void) => {
        frameCallbacks.push(callback);
        return frameCallbacks.length;
      },
    );
    const cancelVideoFrameCallback = vi.fn();
    Object.defineProperty(HTMLVideoElement.prototype, "requestVideoFrameCallback", {
      configurable: true,
      writable: true,
      value: requestVideoFrameCallback,
    });
    Object.defineProperty(HTMLVideoElement.prototype, "cancelVideoFrameCallback", {
      configurable: true,
      writable: true,
      value: cancelVideoFrameCallback,
    });

    render(
      <SubtitlePreviewPlayer
        videoPath={"C:\\Media\\Show.S01E01.mkv"}
        subtitlePath={"C:\\Media\\Show.S01E01.srt"}
        appearance={APPEARANCE}
      />,
    );
    const video = screen.getByTestId("preview-video") as HTMLVideoElement;
    await waitFor(() =>
      expect(mocks.buildSubtitlePreviewAss).toHaveBeenCalledWith(
        "C:\\Media\\Show.S01E01.mkv",
        "C:\\Media\\Show.S01E01.srt",
        APPEARANCE,
      ),
    );
    await waitFor(() => expect(requestVideoFrameCallback).toHaveBeenCalled());
    Object.defineProperty(video, "videoWidth", { configurable: true, value: 1280 });
    Object.defineProperty(video, "videoHeight", { configurable: true, value: 720 });
    Object.defineProperty(video, "readyState", { configurable: true, value: 4 });
    fireEvent.loadedMetadata(video);
    fireEvent.loadedData(video);
    fireEvent.canPlay(video);

    // readyState=4 و loadeddata/canplay به‌تنهایی کافی نیستند؛ ممکن است صدا
    // آماده باشد ولی هنوز فریم تصویری تحویل داده نشده باشد.
    expect(screen.getByTestId("preview-video-loading")).toBeInTheDocument();
    expect(screen.getByTestId("preview-play-toggle")).toBeDisabled();
    expect(screen.getByTestId("preview-player")).toHaveAttribute(
      "data-video-frame-ready",
      "false",
    );
    expect(mocks.instances).toHaveLength(0);

    await act(async () => {
      frameCallbacks.shift()?.(0, { mediaTime: 0, width: 1280, height: 720 });
    });
    await waitFor(() =>
      expect(screen.queryByTestId("preview-video-loading")).not.toBeInTheDocument(),
    );
    expect(screen.getByTestId("preview-player")).toHaveAttribute(
      "data-video-frame-ready",
      "true",
    );
    expect(screen.getByTestId("preview-play-toggle")).not.toBeDisabled();
    await waitFor(() => expect(mocks.instances).toHaveLength(1));
  });

  it("pauses audio and shows the external fallback when no video frame arrives", async () => {
    vi.useFakeTimers();
    try {
      render(
        <SubtitlePreviewPlayer
          videoPath={"C:\\Media\\Show.S01E01.mkv"}
          subtitlePath={null}
          appearance={APPEARANCE}
          onOpenExternal={vi.fn()}
        />,
      );
      const video = screen.getByTestId("preview-video") as HTMLVideoElement;
      await act(async () => {
        await Promise.resolve();
        await Promise.resolve();
      });
      expect(video.getAttribute("src")).toBeTruthy();
      Object.defineProperty(video, "videoWidth", { configurable: true, value: 1280 });
      Object.defineProperty(video, "videoHeight", { configurable: true, value: 720 });
      // WebView2 ممکن است readyState را ۴ اعلام کند اما هیچ فریم تصویری ندهد.
      Object.defineProperty(video, "readyState", { configurable: true, value: 4 });
      await act(async () => {
        vi.advanceTimersByTime(12_500);
        await Promise.resolve();
      });
      expect(screen.getByTestId("preview-error")).toHaveTextContent(
        "پخش‌کنندهٔ بیرونی",
      );
      expect(screen.getByTestId("preview-error")).toHaveTextContent("فقط پخش صدا");
      expect(HTMLMediaElement.prototype.pause).toHaveBeenCalled();
      expect(screen.getByTestId("preview-play-toggle")).toBeDisabled();
    } finally {
      vi.useRealTimers();
    }
  });

  it("shows a clear unsupported-format fallback without starting JASSUB", async () => {
    mocks.preparePreviewMedia.mockResolvedValueOnce({
      playable: false,
      videoFileName: "Old.Codec.mkv",
      videoCodec: "hevc",
      audioCodec: "aac",
      remuxed: false,
      audioInPreview: false,
      reason: "کدک ویدیوی HEVC در پخش‌کنندهٔ داخلی پشتیبانی نمی‌شود.",
    });
    const onOpenExternal = vi.fn();
    render(
      <SubtitlePreviewPlayer
        videoPath={"C:\\Media\\Old.Codec.mkv"}
        subtitlePath={null}
        appearance={APPEARANCE}
        onOpenExternal={onOpenExternal}
      />,
    );
    expect(await screen.findByTestId("preview-error")).toHaveTextContent(
      "HEVC",
    );
    expect(mocks.buildSubtitlePreviewAss).not.toHaveBeenCalled();
    expect(mocks.instances).toHaveLength(0);
    fireEvent.click(screen.getByTestId("preview-external-fallback"));
    expect(onOpenExternal).toHaveBeenCalledTimes(1);
  });

  it("uses Vazirmatn fallback when the selected font is missing", async () => {
    mocks.previewFontToken.mockResolvedValueOnce(null);
    render(
      <SubtitlePreviewPlayer
        videoPath={"C:\\Media\\Show.S01E01.mkv"}
        subtitlePath={null}
        appearance={{ ...APPEARANCE, fontName: "Missing Font" }}
      />,
    );
    await markVideoReady(
      screen.getByTestId("preview-video") as HTMLVideoElement,
    );
    await waitFor(() => expect(mocks.instances).toHaveLength(1));
    const instance = mocks.instances[0];
    expect(mocks.previewFontToken).toHaveBeenCalledWith("Missing Font");
    expect(instance.options.defaultFont).toBe("Vazirmatn");
    expect(instance.options.fonts).toEqual(
      expect.arrayContaining(["/fonts/Vazirmatn-Regular.ttf"]),
    );
    expect(instance.options.queryFonts).toBe(false);
  });

  it("keeps video fallback controls available when subtitle preparation fails", async () => {
    mocks.buildSubtitlePreviewAss.mockRejectedValueOnce(
      "زیرنویس متنی قابل پیش‌نمایش پیدا نشد.",
    );
    render(
      <SubtitlePreviewPlayer
        videoPath={"C:\\Media\\Show.S01E01.mkv"}
        subtitlePath={null}
        appearance={APPEARANCE}
        onOpenExternal={vi.fn()}
      />,
    );
    expect(
      await screen.findByTestId("preview-subtitle-error"),
    ).toHaveTextContent("زیرنویس متنی قابل پیش‌نمایش پیدا نشد");
    expect(mocks.instances).toHaveLength(0);
    expect(screen.queryByTestId("preview-external-fallback")).not.toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "پخش‌کنندهٔ بیرونی" }),
    ).toBeVisible();
  });
});
