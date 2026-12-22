import {
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import JASSUB from "jassub";
import jassubWorkerUrl from "jassub/dist/worker/worker.js?worker&url";
import {
  AlertTriangle,
  ExternalLink,
  Film,
  Loader2,
  Pause,
  Play,
  Volume2,
  VolumeX,
} from "lucide-react";
import { Button } from "../ui";
import { api } from "../../lib/api";
import { bundledFontFiles } from "../../lib/appearance";
import type {
  PreviewMediaInfo,
  SubtitleAppearance,
  SubtitlePreviewAss,
} from "../../types";

const BUNDLED_AVAILABLE_FONTS: Record<string, string> = {
  vazirmatn: "/fonts/Vazirmatn-Regular.ttf",
  "vazirmatn bold": "/fonts/Vazirmatn-Bold.ttf",
  estedad: "/fonts/Estedad-Regular.ttf",
  "estedad bold": "/fonts/Estedad-Bold.ttf",
  sahel: "/fonts/Sahel.ttf",
  "sahel bold": "/fonts/Sahel-Bold.ttf",
};

const FALLBACK_FONT_URL = "/fonts/Vazirmatn-Regular.ttf";
const FALLBACK_FONT_FAMILY = "Vazirmatn";

function errorText(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return String(error ?? "");
}

function localMediaUrl(token: string): string {
  try {
    return convertFileSrc(token, "subsyncmedia");
  } catch {
    // jsdom/محیط تست بدون IPC — همان شکل آدرس ویندوز برای تست‌پذیری.
    return `http://subsyncmedia.localhost/${encodeURIComponent(token)}`;
  }
}

function bundledRegularUrl(family: string): string | null {
  return bundledFontFiles(family)?.regular ?? null;
}

async function resolveFontUrl(family: string): Promise<string | null> {
  const trimmed = family.trim();
  if (!trimmed) return null;
  const bundled = bundledRegularUrl(trimmed);
  if (bundled) return bundled;
  try {
    const token = await api.previewFontToken(trimmed);
    return token ? localMediaUrl(token) : null;
  } catch {
    return null;
  }
}

function formatMediaTime(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) return "00:00";
  const total = Math.floor(seconds);
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const secs = total % 60;
  const base = `${String(minutes).padStart(2, "0")}:${String(secs).padStart(2, "0")}`;
  return hours > 0 ? `${hours}:${base}` : base;
}

export interface SubtitlePreviewPlayerProps {
  videoPath: string;
  subtitlePath: string | null;
  appearance: SubtitleAppearance;
  onOpenExternal?: () => void;
}

export default function SubtitlePreviewPlayer({
  videoPath,
  subtitlePath,
  appearance,
  onOpenExternal,
}: SubtitlePreviewPlayerProps) {
  const videoRef = useRef<HTMLVideoElement>(null);
  const jassubRef = useRef<JASSUB | null>(null);
  const loadedFontsRef = useRef<Set<string>>(new Set());
  const latestAssRef = useRef("");
  const latestAppearanceRef = useRef(appearance);
  const assRequestSeqRef = useRef(0);
  const renderSeqRef = useRef(0);

  const [mediaInfo, setMediaInfo] = useState<PreviewMediaInfo | null>(null);
  const [mediaLoading, setMediaLoading] = useState(true);
  const [mediaError, setMediaError] = useState<string | null>(null);
  const [subtitle, setSubtitle] = useState<SubtitlePreviewAss | null>(null);
  const [subtitleError, setSubtitleError] = useState<string | null>(null);
  const [subtitleLoading, setSubtitleLoading] = useState(false);
  const [playerError, setPlayerError] = useState<string | null>(null);
  const [rendererReady, setRendererReady] = useState(false);
  const [duration, setDuration] = useState(0);
  const [currentTime, setCurrentTime] = useState(0);
  const [paused, setPaused] = useState(true);
  const [muted, setMuted] = useState(false);

  latestAppearanceRef.current = appearance;
  latestAssRef.current = subtitle?.ass ?? "";

  // ۱) آماده‌سازی امن ویدیو + آزادسازی توکن/فایل موقت در cleanup.
  useEffect(() => {
    let disposed = false;
    let tokenToRelease: string | null = null;
    setMediaLoading(true);
    setMediaError(null);
    setMediaInfo(null);
    setSubtitle(null);
    setSubtitleError(null);
    setSubtitleLoading(false);
    setPlayerError(null);
    setRendererReady(false);
    setDuration(0);
    setCurrentTime(0);
    setPaused(true);
    setMuted(false);
    loadedFontsRef.current.clear();
    latestAssRef.current = "";
    const video = videoRef.current;
    if (video) {
      video.pause();
      video.removeAttribute("src");
      video.load();
    }

    api
      .preparePreviewMedia(videoPath)
      .then((info) => {
        if (disposed) {
          if (info.token) void api.releasePreviewMedia(info.token);
          return;
        }
        setMediaInfo(info);
        setMediaLoading(false);
        if (info.playable && info.token) {
          tokenToRelease = info.token;
          const target = videoRef.current;
          if (target) {
            target.src = localMediaUrl(info.token);
            target.load();
          }
        }
      })
      .catch((error) => {
        if (disposed) return;
        setMediaError(errorText(error));
        setMediaLoading(false);
      });

    return () => {
      disposed = true;
      if (tokenToRelease) {
        void api.releasePreviewMedia(tokenToRelease).catch(() => {});
      }
      const current = videoRef.current;
      if (current) {
        current.pause();
        current.removeAttribute("src");
        current.load();
      }
    };
  }, [videoPath]);

  // ۲) ساخت ASS واقعی با همان مولد خروجی — با تغییر هر تنظیم دوباره ساخته می‌شود.
  useEffect(() => {
    if (!mediaInfo?.playable) return;
    const seq = ++assRequestSeqRef.current;
    let disposed = false;
    setSubtitleLoading(true);
    setSubtitleError(null);
    const timer = window.setTimeout(() => {
      api
        .buildSubtitlePreviewAss(videoPath, subtitlePath, appearance)
        .then((result) => {
          if (disposed || seq !== assRequestSeqRef.current) return;
          setSubtitle(result);
          setSubtitleLoading(false);
        })
        .catch((error) => {
          if (disposed || seq !== assRequestSeqRef.current) return;
          setSubtitleError(errorText(error));
          setSubtitleLoading(false);
        });
    }, 40);
    return () => {
      disposed = true;
      window.clearTimeout(timer);
    };
  }, [videoPath, subtitlePath, mediaInfo?.playable, appearance]);

  // ۳) رویدادهای ویدیو و کنترل‌های پخش.
  useEffect(() => {
    const video = videoRef.current;
    if (!video) return;
    const onTime = () => setCurrentTime(video.currentTime || 0);
    const onMetadata = () => {
      const nextDuration = Number.isFinite(video.duration) ? video.duration : 0;
      setDuration(nextDuration);
      setCurrentTime(video.currentTime || 0);
    };
    const onPlay = () => setPaused(false);
    const onPause = () => setPaused(true);
    const onEnded = () => setPaused(true);
    const onError = () => {
      if (!video.getAttribute("src")) return;
      setPlayerError(
        "مرورگر داخلی نتوانست این ویدیو را پخش کند؛ فایل اصلی دست‌نخورده است — از پخش‌کنندهٔ بیرونی استفاده کنید.",
      );
    };
    video.addEventListener("timeupdate", onTime);
    video.addEventListener("seeking", onTime);
    video.addEventListener("loadedmetadata", onMetadata);
    video.addEventListener("durationchange", onMetadata);
    video.addEventListener("play", onPlay);
    video.addEventListener("pause", onPause);
    video.addEventListener("ended", onEnded);
    video.addEventListener("error", onError);
    return () => {
      video.removeEventListener("timeupdate", onTime);
      video.removeEventListener("seeking", onTime);
      video.removeEventListener("loadedmetadata", onMetadata);
      video.removeEventListener("durationchange", onMetadata);
      video.removeEventListener("play", onPlay);
      video.removeEventListener("pause", onPause);
      video.removeEventListener("ended", onEnded);
      video.removeEventListener("error", onError);
    };
  }, [videoPath]);

  const renderAtCurrentTime = useCallback(async (force = false) => {
    const instance = jassubRef.current;
    const video = videoRef.current;
    if (!instance || !video) return;
    try {
      await instance.ready;
      if (video.videoWidth > 0 && video.videoHeight > 0) {
        await instance.manualRender(
          {
            expectedDisplayTime: performance.now(),
            width: video.videoWidth,
            height: video.videoHeight,
            mediaTime: video.currentTime || 0,
          },
          force,
        );
      } else {
        await instance.resize(force);
      }
    } catch {
      // خطای رندر یک فریم نباید پخش را متوقف کند؛ fallback/خطای اصلی جدا نمایش داده می‌شود.
    }
  }, []);

  // ۴) به‌روزرسانی ASS/فونت روی همان یک نمونهٔ JASSUB — بدون ساخت instance دوم.
  const hasSubtitle = subtitle !== null;
  useEffect(() => {
    if (!rendererReady) return;
    const instance = jassubRef.current;
    if (!instance || !subtitle) return;
    const seq = ++renderSeqRef.current;
    let disposed = false;
    (async () => {
      try {
        await instance.ready;
        if (disposed || seq !== renderSeqRef.current) return;
        const family = latestAppearanceRef.current.fontName;
        const fontUrl = await resolveFontUrl(family);
        if (disposed || seq !== renderSeqRef.current) return;
        if (fontUrl && !loadedFontsRef.current.has(fontUrl)) {
          await instance.renderer.addFonts([fontUrl]);
          if (disposed || seq !== renderSeqRef.current) return;
          loadedFontsRef.current.add(fontUrl);
        }
        const defaultFamily = fontUrl ? family : FALLBACK_FONT_FAMILY;
        await instance.renderer.setDefaultFont(defaultFamily);
        if (disposed || seq !== renderSeqRef.current) return;
        await instance.renderer.setTrack(subtitle.ass);
        if (disposed || seq !== renderSeqRef.current) return;
        await renderAtCurrentTime(true);
      } catch (error) {
        if (!disposed && seq === renderSeqRef.current) {
          setPlayerError(`رندر زیرنویس در پیش‌نمایش ناموفق بود: ${errorText(error)}`);
        }
      }
    })();
    return () => {
      disposed = true;
    };
  }, [rendererReady, subtitle, renderAtCurrentTime]);

  // ۵) ساخت یک نمونهٔ JASSUB برای همین ویدیو و تخریب کامل آن هنگام بستن/تغییر ویدیو.
  useEffect(() => {
    if (!mediaInfo?.playable || !mediaInfo.token || !hasSubtitle) return;
    const video = videoRef.current;
    if (!video) return;
    let disposed = false;
    let instance: JASSUB | null = null;

    (async () => {
      try {
        const family = latestAppearanceRef.current.fontName;
        const selectedUrl = await resolveFontUrl(family);
        if (disposed) return;
        const availableFonts: Record<string, string> = {
          ...BUNDLED_AVAILABLE_FONTS,
        };
        if (selectedUrl) {
          availableFonts[family.trim().toLowerCase()] = selectedUrl;
        }
        const preload = Array.from(
          new Set(
            [selectedUrl ?? FALLBACK_FONT_URL, FALLBACK_FONT_URL].filter(
              (value): value is string => Boolean(value),
            ),
          ),
        );
        const defaultFont = selectedUrl ? family : FALLBACK_FONT_FAMILY;
        const created = new JASSUB({
          video,
          subContent: latestAssRef.current || "",
          workerUrl: jassubWorkerUrl,
          wasmUrl: "/jassub/jassub-worker.wasm",
          modernWasmUrl: "/jassub/jassub-worker-modern.wasm",
          wasmWorkerUrl: "/jassub/jassub-worker.js",
          modernWasmWorkerUrl: "/jassub/jassub-worker-modern.js",
          fonts: preload,
          availableFonts,
          defaultFont,
          queryFonts: false,
          prescaleFactor: 1,
          maxRenderHeight: 1080,
        });
        instance = created;
        jassubRef.current = created;
        preload.forEach((url) => loadedFontsRef.current.add(url));
        await created.ready;
        if (disposed) {
          await created.destroy().catch(() => {});
          return;
        }
        const canvas = video.nextElementSibling;
        if (canvas instanceof HTMLCanvasElement) {
          canvas.dataset.testid = "preview-subtitle-canvas";
          canvas.dataset.jassubCanvas = "true";
        }
        setRendererReady(true);
        await renderAtCurrentTime(true);
      } catch (error) {
        if (!disposed) {
          setPlayerError(
            `راه‌اندازی موتور زیرنویس داخلی ناموفق بود: ${errorText(error)}`,
          );
          setRendererReady(false);
        }
        if (instance) {
          await instance.destroy().catch(() => {});
          if (jassubRef.current === instance) jassubRef.current = null;
        }
      }
    })();

    return () => {
      disposed = true;
      const current = instance ?? jassubRef.current;
      if (jassubRef.current === current) jassubRef.current = null;
      if (current) {
        void current.destroy().catch(() => {});
      }
    };
  }, [mediaInfo?.playable, mediaInfo?.token, hasSubtitle, videoPath, renderAtCurrentTime]);

  // ۵.۵) repaint هنگام seek متوقف‌شده.
  useEffect(() => {
    const video = videoRef.current;
    if (!video) return;
    const onSeeked = () => {
      setCurrentTime(video.currentTime || 0);
      void renderAtCurrentTime(true);
    };
    video.addEventListener("seeked", onSeeked);
    return () => video.removeEventListener("seeked", onSeeked);
  }, [videoPath, renderAtCurrentTime]);

  const canControl =
    Boolean(mediaInfo?.playable) && Boolean(mediaInfo?.token) && !mediaError && !playerError;

  const togglePlay = async () => {
    const video = videoRef.current;
    if (!video || !canControl) return;
    try {
      if (video.paused) {
        await video.play();
      } else {
        video.pause();
      }
    } catch (error) {
      setPlayerError(`پخش ویدیو در پیش‌نمایش ناموفق بود: ${errorText(error)}`);
    }
  };

  const seekTo = (value: number) => {
    const video = videoRef.current;
    if (!video || !canControl || !Number.isFinite(value)) return;
    const target = Math.max(0, Math.min(duration || value, value));
    try {
      video.currentTime = target;
      setCurrentTime(target);
    } catch {
      // برخی فرمت‌ها تا آماده‌شدن متادیتا seek نمی‌شوند؛ کنترل غیرفعال می‌ماند.
    }
  };

  const toggleMute = () => {
    const video = videoRef.current;
    if (!video) return;
    video.muted = !video.muted;
    setMuted(video.muted);
  };

  const openExternal = () => {
    if (onOpenExternal) onOpenExternal();
  };

  const failureMessage =
    mediaError ??
    playerError ??
    (mediaInfo && !mediaInfo.playable ? mediaInfo.reason : null);

  return (
    <div data-testid="preview-player" className="space-y-2.5">
      <div
        data-testid="preview-stage"
        className="subtitle-preview-stage relative mx-auto aspect-video w-full overflow-hidden rounded-xl border border-line bg-black shadow-inner"
        style={{ maxWidth: "min(100%, calc(52vh * 16 / 9))" }}
      >
        <div className="absolute inset-0">
          <video
            ref={videoRef}
            data-testid="preview-video"
            className="absolute inset-0 h-full w-full cursor-pointer object-contain"
            playsInline
            preload="metadata"
            onClick={() => void togglePlay()}
          />
        </div>

        {mediaLoading && (
          <div
            data-testid="preview-loading"
            className="absolute inset-0 z-20 flex flex-col items-center justify-center gap-2 bg-black/75 text-center text-xs text-ink-2"
          >
            <Loader2 className="size-5 animate-spin text-accent" aria-hidden />
            <span>در حال آماده‌سازی پیش‌نمایش ویدیو…</span>
          </div>
        )}

        {!mediaLoading && failureMessage && (
          <div
            data-testid="preview-error"
            role="alert"
            className="absolute inset-0 z-30 flex flex-col items-center justify-center gap-3 bg-black/85 p-5 text-center"
          >
            <span className="flex size-11 items-center justify-center rounded-full bg-amber-500/15 text-amber-300">
              {mediaInfo && !mediaInfo.playable ? (
                <Film className="size-5" aria-hidden />
              ) : (
                <AlertTriangle className="size-5" aria-hidden />
              )}
            </span>
            <p className="max-w-xl text-xs leading-6 text-ink-2">{failureMessage}</p>
            <Button
              type="button"
              className="h-8 px-3 text-[11px]"
              onClick={openExternal}
              data-testid="preview-external-fallback"
            >
              <ExternalLink className="size-3.5" aria-hidden />
              باز کردن در پخش‌کنندهٔ بیرونی
            </Button>
          </div>
        )}

        {!failureMessage &&
          mediaInfo?.playable &&
          (subtitleLoading || subtitleError) && (
            <div
              data-testid={subtitleError ? "preview-subtitle-error" : "preview-subtitle-loading"}
              role={subtitleError ? "alert" : "status"}
              className={`absolute inset-x-3 bottom-3 z-20 flex items-center justify-between gap-2 rounded-lg border px-3 py-2 text-[11px] ${
                subtitleError
                  ? "border-amber-500/30 bg-black/80 text-amber-200"
                  : "border-line/70 bg-black/70 text-ink-2"
              }`}
            >
              {subtitleError ? (
                <span className="leading-5">
                  پیش‌نمایش زیرنویس ممکن نشد: {subtitleError}
                </span>
              ) : (
                <span className="flex items-center gap-1.5">
                  <Loader2 className="size-3 animate-spin" aria-hidden />
                  در حال به‌روزرسانی رندر زیرنویس…
                </span>
              )}
              {subtitleError && (
                <button
                  type="button"
                  onClick={openExternal}
                  className="shrink-0 rounded border border-white/15 px-2 py-1 text-[10px] text-ink-1 hover:bg-white/10"
                >
                  پخش‌کنندهٔ بیرونی
                </button>
              )}
            </div>
          )}
      </div>

      <div className="mx-auto flex w-full items-center gap-2 rounded-xl border border-line bg-surface-2/45 px-3 py-2" style={{ maxWidth: "min(100%, calc(52vh * 16 / 9))" }}>
        <button
          type="button"
          data-testid="preview-play-toggle"
          aria-label={paused ? "پخش" : "توقف"}
          title={paused ? "پخش (Space)" : "توقف"}
          disabled={!canControl}
          onClick={() => void togglePlay()}
          className="flex size-8 shrink-0 items-center justify-center rounded-lg bg-accent/15 text-accent-strong transition-colors hover:bg-accent/25 disabled:cursor-not-allowed disabled:opacity-40"
        >
          {paused ? (
            <Play className="size-4" aria-hidden />
          ) : (
            <Pause className="size-4" aria-hidden />
          )}
        </button>
        <span
          data-testid="preview-time"
          dir="ltr"
          className="shrink-0 font-mono text-[10px] tabular-nums text-ink-2"
        >
          {formatMediaTime(currentTime)} / {formatMediaTime(duration)}
        </span>
        <input
          data-testid="preview-seek"
          type="range"
          min={0}
          max={duration > 0 ? duration : 0}
          step={0.05}
          value={Math.min(currentTime, duration || 0)}
          disabled={!canControl || duration <= 0}
          onChange={(event) => seekTo(Number(event.target.value))}
          aria-label="زمان پخش پیش‌نمایش"
          className="min-w-0 flex-1 accent-emerald-500 disabled:opacity-40"
        />
        <button
          type="button"
          data-testid="preview-mute-toggle"
          aria-label={muted ? "فعال‌کردن صدا" : "بی‌صدا"}
          title={muted ? "فعال‌کردن صدا" : "بی‌صدا"}
          disabled={!canControl || !mediaInfo?.audioInPreview}
          onClick={toggleMute}
          className="flex size-8 shrink-0 items-center justify-center rounded-lg text-ink-3 transition-colors hover:bg-surface-2 hover:text-ink-1 disabled:cursor-not-allowed disabled:opacity-35"
        >
          {muted ? (
            <VolumeX className="size-4" aria-hidden />
          ) : (
            <Volume2 className="size-4" aria-hidden />
          )}
        </button>
      </div>

      {mediaInfo?.notice && !failureMessage && (
        <p
          data-testid="preview-notice"
          className="mx-auto w-full max-w-4xl rounded-lg border border-line/70 bg-surface-2/30 px-3 py-2 text-[10px] leading-5 text-ink-3"
        >
          {mediaInfo.notice}
        </p>
      )}
    </div>
  );
}
