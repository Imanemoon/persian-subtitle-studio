import { useEffect, useMemo, useState } from "react";
import { api } from "../lib/api";
import type { MediaIdentity, MediaPoster } from "../types/metadata";

export interface MediaMetadataState {
  identity: MediaIdentity | null;
  poster: MediaPoster | null;
  loadingPoster: boolean;
}

/**
 * تشخیص زودهنگام عنوان (سریع/محلی) و سپس پوستر (شبکهٔ اختیاری با fallback).
 *
 * دو فراخوانی عمداً جدا هستند: عنوان از نام فایل تقریباً فوری برمی‌گردد و
 * کارت UI را همان ابتدای پردازش پر می‌کند؛ پوستر بعداً می‌رسد و اگر شبکه یا
 * منبع در دسترس نبود، عنوان و جایگزین پوستر دست‌نخورده باقی می‌مانند.
 */
export function useMediaMetadata(paths: string[]): MediaMetadataState {
  const key = useMemo(() => {
    const unique = Array.from(
      new Set(paths.map((path) => path.trim()).filter(Boolean)),
    );
    unique.sort((a, b) => a.localeCompare(b));
    return unique.join("\n");
  }, [paths]);

  const [identity, setIdentity] = useState<MediaIdentity | null>(null);
  const [poster, setPoster] = useState<MediaPoster | null>(null);
  const [loadingPoster, setLoadingPoster] = useState(false);

  useEffect(() => {
    if (!key) {
      setIdentity(null);
      setPoster(null);
      setLoadingPoster(false);
      return;
    }
    const list = key.split("\n");
    let disposed = false;
    setIdentity(null);
    setPoster(null);

    if (typeof api.detectMediaIdentity === "function") {
      api
        .detectMediaIdentity(list)
        .then((value) => {
          if (!disposed && value) setIdentity(value);
        })
        .catch(() => {
          // تشخیص عنوان اختیاری است؛ نبود آن UI را نمی‌شکند.
        });
    }
    if (typeof api.resolveMediaPoster === "function") {
      setLoadingPoster(true);
      api
        .resolveMediaPoster(list)
        .then((value) => {
          if (!disposed && value) setPoster(value);
        })
        .catch(() => {
          if (!disposed) setPoster(null);
        })
        .finally(() => {
          if (!disposed) setLoadingPoster(false);
        });
    }
    return () => {
      disposed = true;
    };
  }, [key]);

  return { identity, poster, loadingPoster };
}
