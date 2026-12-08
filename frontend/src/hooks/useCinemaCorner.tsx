import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { usePipeline } from "./usePipeline";
import { CINEMA_FACTS } from "../content/cinema/facts";
import {
  CINEMA_ROTATION_INTERVAL_MS,
  loadRotationState,
  pickNextCinemaFact,
  saveRotationState,
  totalRotatableFacts,
  type CinemaRotationState,
} from "../content/cinema/rotation";
import type { CinemaFact } from "../content/cinema/types";

interface CinemaCornerState {
  /** فکت جاری برای نمایش در کارت؛ فقط در طول پردازش فعال دیده می‌شود. */
  currentFact: CinemaFact | null;
  /** تعداد فکت‌های دیده‌شده در چرخهٔ جاری. */
  seenCount: number;
  /** زمان انتخاب فکت بعدی (میلی‌ثانیهٔ یونیکس)؛ در حالت غیرفعال null است. */
  nextFactAt: number | null;
  /** فقط وقتی پردازش فعال است، کارت دیده می‌شود و تایمر می‌چرخد. */
  active: boolean;
  total: number;
}

const CinemaCornerContext = createContext<CinemaCornerState | null>(null);

/**
 * چرخهٔ سراسری گوشهٔ سینما.
 *
 * یک تایمر واحد برای کل تجربهٔ پردازش؛ نه برای هر فایل و نه برای هر صفحه.
 * وضعیت چرخه در localStorage نگه داشته می‌شود، اما تنها وضعیت کمینه:
 * شناسهٔ فکت‌های دیده‌شده و آخرین فکت. هیچ متن یا رسانه‌ای ذخیره نمی‌شود.
 *
 * وقتی پردازش متوقف شود، تایمر پاک می‌شود ولی چرخه ریست نمی‌شود. با شروع
 * دوبارهٔ پردازش، همان چرخه ادامه پیدا می‌کند. هنگام مخفی شدن پنجره نیز
 * تایمر متوقف می‌شود و در بازگشت، اگر زمان مقرر گذشته باشد، فقط یک فکت
 * تازه انتخاب می‌شود؛ بنابراین تأخیر مرورگر باعث پرش چند فکت نمی‌شود.
 */
export function CinemaCornerProvider({ children }: { children: ReactNode }) {
  const { runActive } = usePipeline();
  const [rotation, setRotation] = useState<CinemaRotationState>(() =>
    loadRotationState(CINEMA_FACTS),
  );
  const [currentFact, setCurrentFact] = useState<CinemaFact | null>(null);
  const [nextFactAt, setNextFactAt] = useState<number | null>(null);
  const [isVisible, setIsVisible] = useState(
    () => typeof document === "undefined" || !document.hidden,
  );

  const rotationRef = useRef(rotation);
  const activeRef = useRef(runActive);
  /** هر دورهٔ فعال‌بودن فقط یک انتخاب فوری دارد؛ در StrictMode هم تکرار نمی‌شود. */
  const activationHandledRef = useRef(false);
  rotationRef.current = rotation;
  activeRef.current = runActive;

  const showNextFact = useCallback((at: number) => {
    const next = pickNextCinemaFact(rotationRef.current, CINEMA_FACTS);
    rotationRef.current = next.state;
    saveRotationState(next.state);
    setRotation(next.state);
    setCurrentFact(next.fact);
    setNextFactAt(at + CINEMA_ROTATION_INTERVAL_MS);
  }, []);

  // هر شروع تازهٔ پردازش فوراً یک فکت unseen نشان می‌دهد؛ اگر همین چرخه قبلاً
  // متوقف شده باشد، فکت قبلی دوباره نمایش داده نمی‌شود. ناوبری در طول همان
  // پردازش، این افکت را دوباره اجرا نمی‌کند چون runActive تغییر نمی‌کند.
  useEffect(() => {
    if (!runActive) {
      activationHandledRef.current = false;
      setNextFactAt(null);
      return;
    }
    if (activationHandledRef.current) return;
    activationHandledRef.current = true;
    showNextFact(Date.now());
  }, [runActive, showNextFact]);

  // تنها تایمر چرخش. با هر تغییر وضعیت/فعال‌بودن/دیده‌شدن، تایمر قبلی
  // پاک و دوباره زمان‌بندی می‌شود؛ هیچ تایمر همزمان دومی ساخته نمی‌شود.
  useEffect(() => {
    if (!runActive || !isVisible || nextFactAt === null) return;
    const delay = Math.max(0, nextFactAt - Date.now());
    const timer = window.setTimeout(() => {
      if (!activeRef.current) return;
      showNextFact(Date.now());
    }, delay);
    return () => window.clearTimeout(timer);
  }, [isVisible, nextFactAt, runActive, showNextFact]);

  // کاهش مصرف در حالت مینیمایز/مخفی: زمان‌بندی متوقف می‌شود و در بازگشت
  // وضعیت واقعی زمان بررسی می‌شود. رویداد visibility فقط یک شنونده دارد.
  useEffect(() => {
    const syncVisibility = () => setIsVisible(!document.hidden);
    document.addEventListener("visibilitychange", syncVisibility);
    return () =>
      document.removeEventListener("visibilitychange", syncVisibility);
  }, []);

  const value = useMemo<CinemaCornerState>(
    () => ({
      currentFact,
      seenCount: rotation.seenIds.length,
      nextFactAt,
      active: runActive,
      total: totalRotatableFacts(CINEMA_FACTS),
    }),
    [currentFact, nextFactAt, rotation.seenIds.length, runActive],
  );

  return (
    <CinemaCornerContext.Provider value={value}>
      {children}
    </CinemaCornerContext.Provider>
  );
}

export function useCinemaCorner(): CinemaCornerState {
  const ctx = useContext(CinemaCornerContext);
  if (!ctx) {
    throw new Error("useCinemaCorner must be used within CinemaCornerProvider");
  }
  return ctx;
}
