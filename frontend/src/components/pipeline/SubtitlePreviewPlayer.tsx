import { useCallback, useEffect, useRef, useState } from "react";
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
const VIDEO_START_TIMEOUT_MS = 12_000;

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
  /** false = پخش ویدیوی معمولی بدون رندر/خطای زیرنویس */
  subtitleEnabled?: boolean;
}

/**
 * هستهٔ مشترک پخش داخلی: HTML5 video + JASSUB (libass WASM).
 * - تا آماده‌شدن اولین فریم ویدیو، وضعیت بارگذاری/خطای روشن نمایش داده می‌شود
 *   (هرگز صفحهٔ سیاه بی‌توضیح).
 * - JASSUB فقط پس از آماده‌شدن ویدیو و ASS ساخته می‌شود؛ تغییر استایل فقط
 *   روی همان نمونهٔ واحد track/font را به‌روز می‌کند.
 * - هنگام unmount/تغییر ویدیو ابتدا منبع ویدیو جدا و سپس توکن آزاد می‌شود.
 */
export default function SubtitlePreviewPlayer({
  videoPath,
  subtitlePath,
  appearance,
  onOpenExternal,
  subtitleEnabled = true,
}: SubtitlePreviewPlayerProps) {
  const videoRef = useRef<HTMLVideoElement>(null);
  const jassubRef = useRef<JASSUB | null>(null);
  const destroyPromiseRef = useRef<Promise<void>>(Promise.resolve());
  const loadedFontsRef = useRef<Set<string>>(new Set());
  const latestAssRef = useRef("");
  const latestAppearanceRef = useRef(appearance);
  const assRequestSeqRef = useRef(0);
  const renderSeqRef = useRef(0);
  const frameCallbackRef = useRef<number | null>(null);
  const videoReadyRef = useRef(false);

  const [mediaInfo, setMediaInfo] = useState<PreviewMediaInfo | null>(null);
  const [mediaPath, setMediaPath] = useState<string | null>(null);
  const [mediaLoading, setMediaLoading] = useState(true);
  const [mediaError, setMediaError] = useState<string | null>(null);
  const [videoReady, setVideoReady] = useState(false);
  const [subtitle, setSubtitle] = useState<SubtitlePreviewAss | null>(null);
  const [subtitlePathBuilt, setSubtitlePathBuilt] = useState<string | null>(null);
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

  /**
   * لغو انتظار فریم ویدیو (اگر rVFC در دسترس باشد). تا فریم واقعاً به
   * compositor تحویل داده نشود، وضعیت «آماده» اعلام نمی‌شود؛ چون در برخی
   * کدک‌ها/کانتینرها WebView2 فقط صدا را پخش می‌کند و تصویر سیاه می‌ماند.
   */
  const cancelFrameWait = useCallback(() => {
    const video = videoRef.current;
    const handle = frameCallbackRef.current;
    frameCallbackRef.current = null;
    if (
      video &&
      handle !== null &&
      typeof video.cancelVideoFrameCallback === "function"
    ) {
      try {
        video.cancelVideoFrameCallback(handle);
      } catch {
        // لغو callback پس از آزادسازی منبع بی‌ضرر است.
      }
    }
  }, []);

  const markVideoFrameReady = useCallback(() => {
    const video = videoRef.current;
    if (!video || video.videoWidth <= 0 || video.videoHeight <= 0) return;
    videoReadyRef.current = true;
    setVideoReady(true);
    setCurrentTime(video.currentTime || 0);
  }, []);

  const requestFirstVideoFrame = useCallback(() => {
    const video = videoRef.current;
    if (!video || videoReadyRef.current || frameCallbackRef.current !== null) {
      return;
    }
    cancelFrameWait();
    if (typeof video.requestVideoFrameCallback === "function") {
      frameCallbackRef.current = video.requestVideoFrameCallback(() => {
        frameCallbackRef.current = null;
        if (!video.getAttribute("src")) return;
        if (video.videoWidth > 0 && video.videoHeight > 0) {
          markVideoFrameReady();
        } else {
          requestFirstVideoFrame();
        }
      });
      return;
    }
    // محیط‌های بدون rVFC (jsdom/مرورگر قدیمی): همان شرط واقعی ابعاد+داده.
    if (
      video.readyState >= 2 &&
      video.videoWidth > 0 &&
      video.videoHeight > 0
    ) {
      markVideoFrameReady();
    }
  }, [cancelFrameWait, markVideoFrameReady]);

  // ۱) آماده‌سازی امن ویدیو + جداکردن منبع و آزادسازی توکن در cleanup.
  useEffect(() => {
    let disposed = false;
    let tokenToRelease: string | null = null;
    const video = videoRef.current;
    setMediaLoading(true);
    setMediaError(null);
    setMediaInfo(null);
    setMediaPath(null);
    videoReadyRef.current = false;
    cancelFrameWait();
    setVideoReady(false);
    setSubtitle(null);
    setSubtitlePathBuilt(null);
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
    if (video) {
      video.pause();
      video.removeAttribute("src");
      video.load();
    }

    api
      .preparePreviewMedia(videoPath)
      .then((info) => {
        if (disposed) {
          if (info.token) void api.releasePreviewMedia(info.token).catch(() => {});
          return;
        }
        setMediaInfo(info);
        setMediaPath(videoPath);
        setMediaLoading(false);
        if (info.playable) {
          if (!info.token) {
            setMediaError("نشانی امن پیش‌نمایش دریافت نشد؛ دوباره تلاش کنید.");
            return;
          }
          tokenToRelease = info.token;
          const target = videoRef.current;
          if (target) {
            target.src = localMediaUrl(info.token);
            target.load();
            requestFirstVideoFrame();
          } else {
            setMediaError("پخش‌کنندهٔ داخلی آماده نشد؛ پنجره را دوباره باز کنید.");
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
      cancelFrameWait();
      // ابتدا منبع را از <video> جدا می‌کنیم تا handle فایل بسته شود، سپس
      // توکن/فایل موقت را آزاد می‌کنیم (جلوگیری از حذف هم‌زمان با پخش/خطا).
      const current = videoRef.current;
      if (current) {
        current.pause();
        current.removeAttribute("src");
        current.load();
      }
      if (tokenToRelease) {
        const token = tokenToRelease;
        tokenToRelease = null;
        void api.releasePreviewMedia(token).catch(() => {});
      }
    };
  }, [videoPath, cancelFrameWait, requestFirstVideoFrame]);

  // ۲) ساخت ASS واقعی با همان مولد خروجی — با تغییر تنظیمات دوباره ساخته می‌شود.
  useEffect(() => {
    if (!subtitleEnabled) {
      setSubtitle(null);
      setSubtitlePathBuilt(null);
      setSubtitleError(null);
      setSubtitleLoading(false);
      return;
    }
    if (!mediaInfo?.playable || mediaPath !== videoPath) return;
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
          setSubtitlePathBuilt(videoPath);
          setSubtitleLoading(false);
        })
        .catch((error) => {
          if (disposed || seq !== assRequestSeqRef.current) return;
          setSubtitle(null);
          setSubtitlePathBuilt(null);
          setSubtitleError(errorText(error));
          setSubtitleLoading(false);
        });
    }, 40);
    return () => {
      disposed = true;
      window.clearTimeout(timer);
    };
  }, [videoPath, subtitlePath, mediaInfo?.playable, mediaPath, appearance, subtitleEnabled]);

  // ۲.۵) اگر فریم واقعی ویدیو در زمان معقول تحویل داده نشد، به‌جای صفحهٔ
  // سیاه یا پخش فقط-صدا، خطای روشن بده و پخش را متوقف کن.
  useEffect(() => {
    if (!mediaInfo?.playable || videoReady || mediaError || playerError) return;
    const timer = window.setTimeout(() => {
      const current = videoRef.current;
      if (!current || videoReadyRef.current) return;
      current.pause();
      setVideoReady(false);
      setPlayerError(
        "تصویر این ویدیو در پیش‌نمایش نمایش داده نشد (فقط پخش صدا کافی نیست)؛ ممکن است این فرمت در پخش‌کنندهٔ داخلی پشتیبانی نشود. از پخش‌کنندهٔ بیرونی استفاده کنید.",
      );
    }, VIDEO_START_TIMEOUT_MS);
    return () => window.clearTimeout(timer);
  }, [mediaInfo?.playable, videoReady, mediaError, playerError]);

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
      // خطای رندر یک فریم نباید پخش را متوقف کند؛ خطای اصلی جدا نمایش داده می‌شود.
    }
  }, []);

  // ۳) به‌روزرسانی ASS/فونت روی همان یک نمونهٔ JASSUB — بدون ساخت instance دوم.
  const hasSubtitle = subtitle !== null && subtitlePathBuilt === videoPath;
  useEffect(() => {
    if (!rendererReady || !subtitleEnabled || !hasSubtitle || !subtitle) return;
    const instance = jassubRef.current;
    if (!instance) return;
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
        setSubtitleError(null);
        await renderAtCurrentTime(true);
      } catch (error) {
        if (!disposed && seq === renderSeqRef.current) {
          setSubtitleError(`رندر زیرنویس در پیش‌نمایش ناموفق بود: ${errorText(error)}`);
        }
      }
    })();
    return () => {
      disposed = true;
    };
  }, [rendererReady, hasSubtitle, subtitle, renderAtCurrentTime, subtitleEnabled, videoPath]);

  // ۴) ساخت یک نمونهٔ JASSUB فقط بعد از آماده‌شدن فریم ویدیو و ASS.
  useEffect(() => {
    if (
      !subtitleEnabled ||
      !mediaInfo?.playable ||
      !mediaInfo.token ||
      mediaPath !== videoPath ||
      !hasSubtitle
    ) {
      return;
    }
    if (!videoReady) return;
    const video = videoRef.current;
    if (!video) return;
    let disposed = false;
    let instance: JASSUB | null = null;

    (async () => {
      try {
        // اطمینان از تخریب کامل نمونهٔ قبلی/worker قبلی پیش از ساخت نمونهٔ جدید.
        await destroyPromiseRef.current;
        if (disposed) return;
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
        // بوم JASSUB فقط لایهٔ شفاف زیرنویس روی ویدیو است؛ هرگز نباید پس‌زمینهٔ
        // مات یا روی ویدیو بدون ابعاد درست قرار بگیرد.
        const canvas = video.nextElementSibling;
        if (canvas instanceof HTMLCanvasElement) {
          canvas.dataset.testid = "preview-subtitle-canvas";
          canvas.dataset.jassubCanvas = "true";
          canvas.style.zIndex = "10";
          canvas.style.pointerEvents = "none";
          canvas.style.background = "transparent";
        }
        await created.ready;
        if (disposed) {
          await created.destroy().catch(() => {});
          return;
        }
        try {
          await created.resize(true);
        } catch {
          // ResizeObserver خود JASSUB نیز بعداً اندازه را هماهنگ می‌کند.
        }
        setRendererReady(true);
        await renderAtCurrentTime(true);
      } catch (error) {
        if (!disposed) {
          setSubtitleError(
            `موتور نمایش زیرنویس داخلی راه‌اندازی نشد: ${errorText(error)}`,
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
      setRendererReady(false);
      const current = instance ?? jassubRef.current;
      if (jassubRef.current === current) jassubRef.current = null;
      if (current) {
        destroyPromiseRef.current = current.destroy().catch(() => {});
      }
    };
  }, [
    subtitleEnabled,
    mediaInfo?.playable,
    mediaInfo?.token,
    mediaPath,
    videoPath,
    hasSubtitle,
    videoReady,
    renderAtCurrentTime,
  ]);

  const refreshFromVideo = useCallback(() => {
    const video = videoRef.current;
    if (!video) return;
    setCurrentTime(video.currentTime || 0);
  }, []);

  const handleLoadedMetadata = () => {
    const video = videoRef.current;
    if (!video) return;
    const nextDuration = Number.isFinite(video.duration) ? video.duration : 0;
    setDuration(nextDuration);
    setCurrentTime(video.currentTime || 0);
    requestFirstVideoFrame();
  };
  const handleLoadedData = () => {
    refreshFromVideo();
    requestFirstVideoFrame();
    const video = videoRef.current;
    if (video && videoReadyRef.current && !video.paused) {
      void renderAtCurrentTime(true);
    }
  };
  const handleVideoError = () => {
    const video = videoRef.current;
    if (!video || !video.getAttribute("src")) return;
    cancelFrameWait();
    videoReadyRef.current = false;
    setVideoReady(false);
    video.pause();
    setPlayerError(
      "مرورگر داخلی نتوانست این ویدیو را پخش کند؛ فایل اصلی دست‌نخورده است — از پخش‌کنندهٔ بیرونی استفاده کنید.",
    );
  };
  const handleSeeked = () => {
    refreshFromVideo();
    requestFirstVideoFrame();
    if (videoReadyRef.current) void renderAtCurrentTime(true);
  };

  const canControl = Boolean(mediaInfo?.playable && mediaInfo.token) &&
    videoReady &&
    !mediaError &&
    !playerError;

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
      video.pause();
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
    onOpenExternal?.();
  };

  const failureMessage =
    mediaError ??
    playerError ??
    (mediaInfo && !mediaInfo.playable ? mediaInfo.reason : null);
  const showLoading =
    !failureMessage &&
    (mediaLoading ||
      (Boolean(mediaInfo?.playable) && !videoReady));
  const showSubtitleStatus =
    !failureMessage &&
    subtitleEnabled &&
    Boolean(mediaInfo?.playable) &&
    (subtitleLoading || Boolean(subtitleError));

  return (
    <div
      data-testid="preview-player"
      data-video-frame-ready={videoReady ? "true" : "false"}
      className="space-y-2.5"
    >
      <div
        data-testid="preview-stage"
        className="subtitle-preview-stage relative mx-auto aspect-video w-full overflow-hidden rounded-xl border border-line bg-black shadow-inner"
        style={{ maxWidth: "min(100%, calc(52vh * 16 / 9))" }}
      >
        <div className="absolute inset-0 z-0">
          <video
            ref={videoRef}
            data-testid="preview-video"
            className="absolute inset-0 z-0 h-full w-full cursor-pointer bg-black object-contain"
            playsInline
            preload="auto"
            onClick={() => void togglePlay()}
            onLoadedMetadata={handleLoadedMetadata}
            onLoadedData={handleLoadedData}
            onCanPlay={handleLoadedData}
            onPlaying={() => {
              setPaused(false);
              if (!videoReadyRef.current) requestFirstVideoFrame();
            }}
            onTimeUpdate={() => {
              const video = videoRef.current;
              if (video) setCurrentTime(video.currentTime || 0);
            }}
            onSeeking={() => {
              const video = videoRef.current;
              if (video) setCurrentTime(video.currentTime || 0);
            }}
            onSeeked={handleSeeked}
            onPlay={() => setPaused(false)}
            onPause={() => setPaused(true)}
            onEnded={() => setPaused(true)}
            onError={handleVideoError}
          />
        </div>

        {showLoading && (
          <div
            data-testid={mediaLoading ? "preview-loading" : "preview-video-loading"}
            className="absolute inset-0 z-20 flex flex-col items-center justify-center gap-2 bg-black/75 text-center text-xs text-ink-2"
          >
            <Loader2 className="size-5 animate-spin text-accent" aria-hidden />
            <span>
              {mediaLoading
                ? "در حال آماده‌سازی پیش‌نمایش ویدیو…"
                : "در حال بارگذاری تصویر ویدیو…"}
            </span>
          </div>
        )}

        {failureMessage && !mediaLoading && (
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

        {showSubtitleStatus && (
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

      <div
        className="mx-auto flex w-full items-center gap-2 rounded-xl border border-line bg-surface-2/45 px-3 py-2"
        style={{ maxWidth: "min(100%, calc(52vh * 16 / 9))" }}
      >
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
