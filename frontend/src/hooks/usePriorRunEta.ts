import { useEffect, useState } from "react";
import { api } from "../lib/api";
import type { HistoryEntry } from "../types/history";
import type { PipelineItemSnapshot, PipelineSnapshot } from "../types/pipeline";

export interface PriorRunEta {
  seconds: number;
  /** منبع تخمین صریح است: اجرای قبلی همین فایل، نه مرحلهٔ جاری. */
  source: "previousRun";
}

const MAX_FALLBACK_SECONDS = 24 * 60 * 60;
const MIN_FALLBACK_SECONDS = 5;
/** حتی تخمین تاریخی هم بلافاصله پس از شروع نمایش داده نمی‌شود. */
const MIN_FALLBACK_ELAPSED_MS = 2_000;

function normalizedPath(path: string | null | undefined): string | null {
  const value = path?.trim();
  return value ? value.replaceAll("/", "\\").toLowerCase() : null;
}

function latestSuccessfulDurations(
  entries: HistoryEntry[],
): Map<string, { durationMs: number; completedAtMs: number }> {
  const durations = new Map<string, { durationMs: number; completedAtMs: number }>();
  for (const entry of entries) {
    if (entry.status !== "success" || entry.durationMs <= 0) continue;
    const key = normalizedPath(entry.videoPath);
    if (!key) continue;
    const previous = durations.get(key);
    if (!previous || entry.completedAtMs >= previous.completedAtMs) {
      durations.set(key, {
        durationMs: entry.durationMs,
        completedAtMs: entry.completedAtMs,
      });
    }
  }
  return durations;
}

/**
 * تخمین کلِ تک‌فایل از مدت واقعی اجرای قبلی همان فایل.
 *
 * این فقط fallback است وقتی ETA مرحله‌ای دادهٔ کافی ندارد (مثلاً مرحلهٔ
 * تک‌آیتمی) و کاربر قبلاً همین فایل را کامل پردازش کرده است. هیچ عددی از
 * مراحل دیگر یا درصد کل مراحل ساخته نمی‌شود و مدت سپری‌شده از backend می‌آید.
 */
export function usePriorRunEta(
  snapshot: PipelineSnapshot | null,
  items: PipelineItemSnapshot[],
  stageEtaSeconds: number | null,
  runActive: boolean,
  waiting: boolean,
): PriorRunEta | null {
  const [durations, setDurations] = useState<
    Map<string, { durationMs: number; completedAtMs: number }>
  >(new Map());
  const runId = snapshot?.runId ?? null;

  useEffect(() => {
    if (!runActive || !runId) return;
    let disposed = false;
    Promise.resolve()
      .then(() => api.getHistory())
      .then((entries) => {
        if (!disposed) setDurations(latestSuccessfulDurations(entries));
      })
      .catch(() => {
        // تاریخچه اختیاری است؛ نبود آن فقط ETA fallback را پنهان می‌کند.
      });
    return () => {
      disposed = true;
    };
  }, [runActive, runId]);

  if (
    !runActive ||
    !snapshot ||
    waiting ||
    snapshot.cancelling ||
    snapshot.status !== "running" ||
    stageEtaSeconds !== null ||
    snapshot.total !== 1
  ) {
    return null;
  }

  const path =
    items.length === 1
      ? items[0].videoPath
      : (snapshot.currentFile ?? items[0]?.videoPath);
  const key = normalizedPath(path);
  if (!key) return null;

  const prior = durations.get(key);
  if (!prior) return null;

  const elapsedMs = Number.isFinite(snapshot.elapsedMs)
    ? Math.max(0, snapshot.elapsedMs ?? 0)
    : 0;
  if (elapsedMs < MIN_FALLBACK_ELAPSED_MS) return null;
  const remainingSeconds = Math.round((prior.durationMs - elapsedMs) / 1000);
  if (
    remainingSeconds < MIN_FALLBACK_SECONDS ||
    remainingSeconds > MAX_FALLBACK_SECONDS
  ) {
    return null;
  }

  return { seconds: remainingSeconds, source: "previousRun" };
}
