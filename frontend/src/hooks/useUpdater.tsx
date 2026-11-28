import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useState,
  type ReactNode,
} from "react";
import { api } from "../lib/api";
import type { UpdateState } from "../types/update";

interface UpdaterState {
  state: UpdateState | null;
  /** بررسی در جریان است — جلوی درخواست تکراری را هم می‌گیرد */
  checking: boolean;
  /** خطای کنش بررسی (مثل درخواست هم‌زمان) — جدا از status=failed */
  actionError: string | null;
  /** بررسی دستی صریح — همیشه شبکه */
  manualCheck: () => Promise<void>;
  /** باز کردن صفحهٔ انتشار — URL بک‌اندی، دوباره اعتبارسنجی می‌شود */
  openReleasePage: () => Promise<void>;
  clearActionError: () => void;
}

const UpdaterContext = createContext<UpdaterState | null>(null);

/**
 * وضعیت به‌روزرسانی — یک‌بار هنگام mount بررسی با cooldown انجام می‌شود
 * (بک‌اند درون cooldown نتیجهٔ ذخیره‌شده می‌دهد؛ شکست هرگز مانع باز شدن
 * برنامه نیست و فقط وضعیت نمایشی است). بررسی دستی همیشه شبکه می‌زند.
 */
export function UpdateProvider({ children }: { children: ReactNode }) {
  const [state, setState] = useState<UpdateState | null>(null);
  const [checking, setChecking] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);

  useEffect(() => {
    let disposed = false;
    (async () => {
      setChecking(true);
      try {
        const next = await api.getUpdateState();
        if (!disposed) setState(next);
      } catch (e) {
        // شکست بررسی خودکار غیرمسدودکننده است — فقط خطای کنش نمایش می‌شود
        if (!disposed) setActionError(String(e));
      } finally {
        if (!disposed) setChecking(false);
      }
    })();
    return () => {
      disposed = true;
    };
  }, []);

  const manualCheck = useCallback(async () => {
    setActionError(null);
    setChecking(true);
    try {
      const next = await api.checkForUpdates();
      setState(next);
    } catch (e) {
      setActionError(String(e));
    } finally {
      setChecking(false);
    }
  }, []);

  const openReleasePage = useCallback(async () => {
    const url = state?.releasePageUrl;
    if (!url) return;
    try {
      await api.openReleasePage(url);
    } catch (e) {
      setActionError(String(e));
    }
  }, [state?.releasePageUrl]);

  const value: UpdaterState = {
    state,
    checking,
    actionError,
    manualCheck,
    openReleasePage,
    clearActionError: () => setActionError(null),
  };

  return <UpdaterContext.Provider value={value}>{children}</UpdaterContext.Provider>;
}

export function useUpdater(): UpdaterState {
  const ctx = useContext(UpdaterContext);
  if (!ctx) throw new Error("useUpdater must be used within UpdateProvider");
  return ctx;
}
