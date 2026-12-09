import type { PipelineSnapshot, PipelineStatus } from "../types/pipeline";
import { PIPELINE_STAGES } from "./pipeline";

export interface RunProgress {
  /** درصد مراحل تکمیل‌شده — نه درصد زمان و نه درصد مرحلهٔ جاری. */
  percent: number;
  /** کسر واقعی مرحلهٔ جاری، فقط اگر backend شمارندهٔ معتبر داده باشد. */
  stageFraction: number | null;
  stageIndex: number;
  stageMeasurable: boolean;
}

function clampFraction(completed: number, total: number): number | null {
  if (
    !Number.isFinite(completed) ||
    !Number.isFinite(total) ||
    total <= 0 ||
    completed < 0 ||
    completed > total
  ) {
    return null;
  }
  return Math.max(0, Math.min(1, completed / total));
}

/**
 * پیشرفت کلی run از روی مراحل واقعی طی‌شده ساخته می‌شود.
 *
 * این عدد یک تخمین زمانی نیست: هر مرحله یک واحد ترتیبی است و کسر واقعی
 * `stageProgress` فقط داخل همان مرحله به آن اضافه می‌شود. بنابراین با تغییر
 * مرحله به صفر برنمی‌گردد و تا رسیدن وضعیت completed هرگز ۱۰۰٪ نمی‌شود.
 */
export function runProgress(
  snapshot: PipelineSnapshot | null,
  status: PipelineStatus | undefined,
  runActive: boolean,
): RunProgress {
  const stage = snapshot?.stage;
  const stageIndex = stage ? PIPELINE_STAGES.indexOf(stage) : -1;
  const progress = snapshot?.stageProgress;
  const stageFraction = progress
    ? clampFraction(progress.completed, progress.total)
    : null;
  const totalStages = Math.max(1, PIPELINE_STAGES.length - 1);

  let ratio: number;
  if (!runActive && status === "completed") {
    ratio = 1;
  } else if (stageIndex >= 0) {
    ratio = Math.min(
      0.99,
      Math.max(0, (stageIndex + (stageFraction ?? 0)) / totalStages),
    );
  } else {
    ratio = 0;
  }

  return {
    percent: Math.round(ratio * 100),
    stageFraction,
    stageIndex: Math.max(0, stageIndex),
    stageMeasurable: stageFraction !== null,
  };
}
