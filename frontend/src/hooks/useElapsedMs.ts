import { useEffect, useRef, useState } from "react";

/**
 * زمان سپری‌شدهٔ واقعی run — پایه از آخرین `snapshot.elapsedMs` بک‌اند و بین
 * رویدادها با ساعت محلی ادامه می‌یابد تا نمایش زنده بماند. مقدار نهایی پس از
 * پایان از `summary.durationMs` خوانده می‌شود (این hook فقط حین اجرا لازم است).
 */
export function useElapsedMs(
  snapshotElapsedMs: number | undefined,
  runActive: boolean,
): number {
  const anchorRef = useRef<{ at: number; elapsed: number }>({ at: 0, elapsed: 0 });
  const [current, setCurrent] = useState(0);

  useEffect(() => {
    const safe = Number.isFinite(snapshotElapsedMs)
      ? Math.max(0, snapshotElapsedMs ?? 0)
      : 0;
    anchorRef.current = { at: performance.now(), elapsed: safe };
    setCurrent(safe);
  }, [snapshotElapsedMs, runActive]);

  useEffect(() => {
    if (!runActive) return;
    const timer = window.setInterval(() => {
      const { at, elapsed } = anchorRef.current;
      setCurrent(elapsed + Math.max(0, performance.now() - at));
    }, 500);
    return () => window.clearInterval(timer);
  }, [runActive]);

  return Math.max(0, Math.floor(current));
}
