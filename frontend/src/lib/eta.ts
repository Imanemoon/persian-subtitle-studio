import type { PipelineStage, PipelineStatus } from "../types/pipeline";
import { formatNumber } from "./format";

/**
 * تخمین زمان باقی‌ماندهٔ «همین مرحله» — نه کل pipeline.
 *
 * مراحل pipeline مدت‌زمان بسیار متفاوتی دارند؛ تقسیم درصد کل مراحل بر زمان
 * سپری‌شده عددی دقیق‌نما ولی بی‌معنا می‌سازد. اینجا فقط وقتی backend برای
 * مرحلهٔ جاری شمارش واقعی آیتم‌ها (`stageProgress`) می‌فرستد و دست‌کم یک بازهٔ
 * پیشرفت با فاصلهٔ زمانی معتبر داریم، تخمین تولید می‌شود. در غیر این صورت
 * `null` برمی‌گردد تا UI عددی نشان ندهد.
 */

export interface StageProgressObservation {
  completed: number;
  total: number;
}

export interface StageEtaTracker {
  runId: string | null;
  stage: PipelineStage | null;
  total: number;
  startedAtMs: number | null;
  lastCompleted: number;
  lastProgressAtMs: number | null;
  /** تعداد بازه‌های معتبری که نرخ هر آیتم از آن‌ها محاسبه شده است. */
  rateSamples: number;
  /** میانگین متحرک ثانیه به‌ازای هر آیتم در همین مرحله. */
  secondsPerItem: number | null;
  /** آخرین تخمینِ نمایش‌داده‌شده؛ برای نرم‌کردن پرش‌ها. */
  lastEstimateSeconds: number | null;
}

export interface StageEtaObservation {
  runId: string;
  stage: PipelineStage;
  status: PipelineStatus;
  cancelling: boolean;
  /** منتظر تصمیم کاربر یا هر توقف موقت دیگری. */
  paused: boolean;
  stageProgress?: StageProgressObservation | null;
  nowMs: number;
}

export interface StageEtaResult {
  tracker: StageEtaTracker;
  estimateSeconds: number | null;
}

/** پیش از این مدت، حتی با نمونهٔ معتبر هم عدد نشان نمی‌دهیم. */
export const MIN_STAGE_ETA_RUNTIME_MS = 10_000;
/** یک بازهٔ واقعی با حداقل زمان مشاهده، شاهد کافی برای تخمین مرحله است. */
export const MIN_STAGE_ETA_RATE_SAMPLES = 1;
/** تک‌آیتمی هنوز نرخ قابل مشاهده ندارد؛ دو آیتم اولین تخمین واقعی است. */
export const MIN_STAGE_ETA_TOTAL = 2;
/** فاصلهٔ کمتر از این مقدار نویز event است؛ در نرخ‌گیری ادغام می‌شود. */
export const MIN_STAGE_ETA_SAMPLE_GAP_MS = 1_000;
/** محافظ علیه اعداد منفی/صفر یا جهش‌های غیرواقعی. */
const MIN_SECONDS_PER_ITEM = 0.2;
const MAX_SECONDS_PER_ITEM = 30 * 60;
const MAX_ETA_SECONDS = 24 * 60 * 60;
/** نرخ جدید با وزن کم وارد می‌شود تا ETA یک‌باره نپرد. */
const RATE_SMOOTHING = 0.45;
/** تخمین نمایشی هم بین نمونه‌ها نرم می‌شود. */
const ESTIMATE_SMOOTHING = 0.4;

/**
 * مقدار کوتاه ETA: فقط عدد + واحد زمان، بدون جملهٔ توضیحی. برچسب «زمان
 * تقریبی» در UI کنار همین مقدار نمایش داده می‌شود. همهٔ ارقام غربی‌اند.
 */
export function formatStageEta(seconds: number): string {
  const total = Math.max(1, Math.round(seconds));
  if (total < 45) return `${formatNumber(total)} ثانیه`;
  const minutes = Math.round(total / 60);
  if (minutes < 60) return `${formatNumber(minutes)} دقیقه`;
  const hours = Math.floor(minutes / 60);
  const restMinutes = minutes % 60;
  const hourLabel = `${formatNumber(hours)} ساعت`;
  if (restMinutes === 0) return hourLabel;
  return `${hourLabel} و ${formatNumber(restMinutes)} دقیقه`;
}

export function createStageEtaTracker(): StageEtaTracker {
  return {
    runId: null,
    stage: null,
    total: 0,
    startedAtMs: null,
    lastCompleted: 0,
    lastProgressAtMs: null,
    rateSamples: 0,
    secondsPerItem: null,
    lastEstimateSeconds: null,
  };
}

function readProgress(
  progress: StageProgressObservation | null | undefined,
): StageProgressObservation | null {
  if (!progress) return null;
  const { completed, total } = progress;
  if (!Number.isInteger(completed) || !Number.isInteger(total)) return null;
  if (total <= 0 || completed < 0 || completed > total) return null;
  return { completed, total };
}

function freshTrackerFor(
  observation: StageEtaObservation,
  progress?: StageProgressObservation | null,
): StageEtaTracker {
  return {
    runId: observation.runId,
    stage: observation.stage,
    total: progress?.total ?? 0,
    startedAtMs: observation.nowMs,
    lastCompleted: progress?.completed ?? 0,
    lastProgressAtMs: progress ? observation.nowMs : null,
    rateSamples: 0,
    secondsPerItem: null,
    lastEstimateSeconds: null,
  };
}

function computeEstimate(
  tracker: StageEtaTracker,
  nowMs: number,
): number | null {
  if (
    tracker.total < MIN_STAGE_ETA_TOTAL ||
    tracker.rateSamples < MIN_STAGE_ETA_RATE_SAMPLES ||
    tracker.secondsPerItem === null ||
    tracker.startedAtMs === null
  ) {
    return null;
  }
  if (nowMs - tracker.startedAtMs < MIN_STAGE_ETA_RUNTIME_MS) {
    return null;
  }
  const remaining = tracker.total - tracker.lastCompleted;
  if (remaining <= 0) return null;

  const rawEta = remaining * tracker.secondsPerItem;
  if (!Number.isFinite(rawEta) || rawEta <= 0) return null;

  const smoothed =
    tracker.lastEstimateSeconds === null
      ? rawEta
      : tracker.lastEstimateSeconds * (1 - ESTIMATE_SMOOTHING) +
        rawEta * ESTIMATE_SMOOTHING;
  if (!Number.isFinite(smoothed) || smoothed <= 0) return null;
  // عددی بزرگ‌تر از سقف هم نشان نمی‌دهیم؛ «۲۴ ساعت» یک تخمین دقیق‌نما ولی
  // بی‌اعتبار است، نه یک ETA قابل اتکا.
  if (smoothed > MAX_ETA_SECONDS) return null;

  return Math.max(1, Math.round(smoothed));
}

/**
 * یک observation واقعی را وارد tracker می‌کند. خروجی immutable است تا در
 * تست‌ها بتوان سناریوهای زمانی را بدون clock واقعی ساخت.
 */
export function observeStageEta(
  tracker: StageEtaTracker,
  observation: StageEtaObservation,
): StageEtaResult {
  // توقف/انتظار/لغو = عدم اعتبار زمانی؛ با ادامه، نمونه‌گیری از نو شروع می‌شود
  // تا مدت توقف در نرخ مرحله حساب نشود.
  if (
    observation.status !== "running" ||
    observation.cancelling ||
    observation.paused
  ) {
    return { tracker: createStageEtaTracker(), estimateSeconds: null };
  }
  if (!Number.isFinite(observation.nowMs)) {
    return { tracker, estimateSeconds: null };
  }

  const progress = readProgress(observation.stageProgress);
  const keyChanged =
    tracker.runId !== observation.runId || tracker.stage !== observation.stage;

  if (keyChanged) {
    return {
      tracker: freshTrackerFor(observation, progress),
      estimateSeconds: null,
    };
  }

  if (!progress) {
    return { tracker, estimateSeconds: null };
  }

  // تغییر total یعنی مرحله/دستهٔ متفاوتی در همان stage؛ نمونه‌های قبلی
  // نباید با نرخ تازه مخلوط شوند.
  if (tracker.total > 0 && progress.total !== tracker.total) {
    return {
      tracker: freshTrackerFor(observation, progress),
      estimateSeconds: null,
    };
  }

  // اولین شمارش این stage — مبنای زمانی است، نه یک نمونهٔ نرخ.
  if (tracker.total === 0) {
    return {
      tracker: freshTrackerFor(observation, progress),
      estimateSeconds: null,
    };
  }

  if (
    tracker.lastProgressAtMs !== null &&
    observation.nowMs < tracker.lastProgressAtMs
  ) {
    return {
      tracker: freshTrackerFor(observation, progress),
      estimateSeconds: null,
    };
  }

  // شمارنده عقب رفته = restart/دستهٔ تازه در همان stage.
  if (progress.completed < tracker.lastCompleted) {
    return {
      tracker: freshTrackerFor(observation, progress),
      estimateSeconds: null,
    };
  }

  let next = tracker;

  if (progress.completed > tracker.lastCompleted) {
    const deltaCompleted = progress.completed - tracker.lastCompleted;
    const previousProgressAt = tracker.lastProgressAtMs;

    if (previousProgressAt !== null) {
      const deltaMs = observation.nowMs - previousProgressAt;
      if (deltaMs >= MIN_STAGE_ETA_SAMPLE_GAP_MS) {
        const rawSecondsPerItem = deltaMs / 1000 / deltaCompleted;
        if (Number.isFinite(rawSecondsPerItem) && rawSecondsPerItem > 0) {
          const bounded = Math.min(
            MAX_SECONDS_PER_ITEM,
            Math.max(MIN_SECONDS_PER_ITEM, rawSecondsPerItem),
          );
          const secondsPerItem =
            tracker.secondsPerItem === null
              ? bounded
              : tracker.secondsPerItem * (1 - RATE_SMOOTHING) +
                bounded * RATE_SMOOTHING;
          next = {
            ...next,
            rateSamples: tracker.rateSamples + 1,
            secondsPerItem,
            lastProgressAtMs: observation.nowMs,
          };
        }
      }
      // فاصلهٔ خیلی کوتاه: lastProgressAt را عمداً جلو نمی‌بریم تا بازهٔ
      // بعدی، چند به‌روزرسانی پرنویز را با هم پوشش دهد.
    } else {
      next = { ...next, lastProgressAtMs: observation.nowMs };
    }
    next = { ...next, lastCompleted: progress.completed };
  }

  // تا وقتی هیچ پیشرفت تازه‌ای نیامده، تخمین قبلی را با هر event بی‌ربط
  // دوباره نرم نمی‌کنیم؛ وگرنه عدد بدون اطلاعات تازه «حرکت» می‌کند.
  if (
    tracker.lastEstimateSeconds !== null &&
    progress.completed === tracker.lastCompleted
  ) {
    return { tracker: next, estimateSeconds: tracker.lastEstimateSeconds };
  }

  const estimateSeconds = computeEstimate(next, observation.nowMs);
  return {
    tracker: { ...next, lastEstimateSeconds: estimateSeconds },
    estimateSeconds,
  };
}
