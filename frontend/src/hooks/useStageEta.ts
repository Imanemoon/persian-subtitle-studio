import { useEffect, useRef, useState } from "react";
import type { PipelineSnapshot } from "../types/pipeline";
import {
  createStageEtaTracker,
  observeStageEta,
  type StageEtaTracker,
} from "../lib/eta";

/**
 * تخمین زندهٔ زمان باقی‌ماندهٔ مرحلهٔ جاری.
 *
 * فقط با snapshotهای واقعی کار می‌کند؛ هیچ interval یک‌ثانیه‌ای برای «حرکت
 * دادن» عدد ساخته نمی‌شود. نبود دادهٔ کافی = null = عدم نمایش ETA.
 */
export function useStageEta(
  snapshot: PipelineSnapshot | null,
  runActive: boolean,
  waiting: boolean,
): number | null {
  const trackerRef = useRef<StageEtaTracker>(createStageEtaTracker());
  const [seconds, setSeconds] = useState<number | null>(null);

  useEffect(() => {
    if (!runActive || !snapshot) {
      trackerRef.current = createStageEtaTracker();
      setSeconds((previous) => (previous === null ? previous : null));
      return;
    }

    const result = observeStageEta(trackerRef.current, {
      runId: snapshot.runId,
      stage: snapshot.stage,
      status: snapshot.status,
      cancelling: snapshot.cancelling,
      paused: waiting,
      stageProgress: snapshot.stageProgress ?? null,
      nowMs: Date.now(),
    });
    trackerRef.current = result.tracker;
    setSeconds((previous) =>
      previous === result.estimateSeconds ? previous : result.estimateSeconds,
    );
  }, [runActive, snapshot, waiting]);

  return seconds;
}
