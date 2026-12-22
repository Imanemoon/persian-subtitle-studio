import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { listen } from "@tauri-apps/api/event";
import { api } from "../lib/api";
import type { UpdateInstallState, UpdateState } from "../types/update";

/** فاصلهٔ بازبینی دوره‌ای هنگام بازبودن برنامه (cooldown واقعی ۲۴ساعته در بک‌اند است). */
export const UPDATE_RECHECK_INTERVAL_MS = 30 * 60 * 1000;

interface UpdaterState {
  state: UpdateState | null;
  checking: boolean;
  actionError: string | null;
  /** پنجرهٔ برجستهٔ به‌روزرسانی (خودکار در شروع یا دستی) */
  promptOpen: boolean;
  openPrompt: () => void;
  /** «بعداً» — فقط برای همین session؛ در اجرای بعدی دوباره نمایش داده می‌شود */
  dismissPrompt: () => void;
  manualCheck: () => Promise<void>;
  openReleasePage: () => Promise<void>;
  clearActionError: () => void;
  installState: UpdateInstallState | null;
  installError: string | null;
  startInstall: () => Promise<void>;
  cancelInstall: () => Promise<void>;
}

const UpdaterContext = createContext<UpdaterState | null>(null);

/**
 * وضعیت به‌روزرسانی:
 * - بررسی اولیه غیرمسدودکننده در پس‌زمینه (بدون تأخیر startup).
 * - بازبینی دوره‌ای در همان session؛ شکست شبکه بی‌صدا/امن است.
 * - «بعداً» فقط در حافظهٔ همین session نگه داشته می‌شود و persist نمی‌شود.
 */
export function UpdateProvider({ children }: { children: ReactNode }) {
  const [state, setState] = useState<UpdateState | null>(null);
  const [checking, setChecking] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [promptOpen, setPromptOpen] = useState(false);
  const [installState, setInstallState] = useState<UpdateInstallState | null>(null);
  const [installError, setInstallError] = useState<string | null>(null);
  const dismissedVersionRef = useRef<string | null>(null);
  const promptedVersionRef = useRef<string | null>(null);

  // بررسی اولیه + بازبینی دوره‌ای + دریافت رویداد پیشرفت نصب.
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    (async () => {
      try {
        const un = await listen<UpdateInstallState>("update:install", (event) => {
          if (!disposed) setInstallState(event.payload);
        });
        if (disposed) un();
        else unlisten = un;
      } catch {
        // محیط تست بدون event bridge
      }
      try {
        const current = await api.getUpdateInstallState?.();
        if (!disposed && current) setInstallState(current);
      } catch {
        // وضعیت نصب غیرحیاتی است
      }
      setChecking(true);
      try {
        const next = await api.getUpdateState();
        if (!disposed) setState(next);
      } catch (error) {
        // شکست بررسی خودکار startup را نمی‌شکند و اعلان خطا هم نمی‌دهد.
        if (!disposed) setActionError(String(error));
      } finally {
        if (!disposed) setChecking(false);
      }
    })();

    const timer = window.setInterval(() => {
      if (disposed) return;
      // بررسی دوره‌ای واقعی (بدون cooldown ذخیره‌شده) تا نسخهٔ تازه در همان
      // نشست هم دیده شود؛ خطای شبکه بی‌صدا نادیده گرفته می‌شود.
      void api
        .checkForUpdates()
        .then((next) => {
          if (!disposed) setState(next);
        })
        .catch(() => {});
    }, UPDATE_RECHECK_INTERVAL_MS);

    return () => {
      disposed = true;
      window.clearInterval(timer);
      unlisten?.();
    };
  }, []);

  // نمایش خودکار یک‌بار برای هر نسخه در session — نسخهٔ «بعداً» شده تا restart
  // در حافظه نمی‌ماند و در اجرای بعدی دوباره پیشنهاد می‌شود.
  useEffect(() => {
    if (state?.status !== "updateAvailable" || !state.latestVersion) return;
    const version = state.latestVersion;
    if (dismissedVersionRef.current === version) return;
    if (promptedVersionRef.current === version) return;
    promptedVersionRef.current = version;
    setPromptOpen(true);
  }, [state?.status, state?.latestVersion]);

  const openPrompt = useCallback(() => {
    setPromptOpen(true);
  }, []);

  const dismissPrompt = useCallback(() => {
    if (state?.latestVersion) dismissedVersionRef.current = state.latestVersion;
    setPromptOpen(false);
  }, [state?.latestVersion]);

  const manualCheck = useCallback(async () => {
    setActionError(null);
    setChecking(true);
    try {
      const next = await api.checkForUpdates();
      setState(next);
    } catch (error) {
      setActionError(String(error));
    } finally {
      setChecking(false);
    }
  }, []);

  const openReleasePage = useCallback(async () => {
    const url = state?.releasePageUrl;
    if (!url) return;
    try {
      await api.openReleasePage(url);
    } catch (error) {
      setActionError(String(error));
    }
  }, [state?.releasePageUrl]);

  const startInstall = useCallback(async () => {
    setInstallError(null);
    try {
      const initial = await api.startUpdateInstall();
      setInstallState(initial);
    } catch (error) {
      setInstallError(String(error));
    }
  }, []);

  const cancelInstall = useCallback(async () => {
    try {
      await api.cancelUpdateInstall();
    } catch (error) {
      setInstallError(String(error));
    }
  }, []);

  const value: UpdaterState = {
    state,
    checking,
    actionError,
    promptOpen,
    openPrompt,
    dismissPrompt,
    manualCheck,
    openReleasePage,
    clearActionError: () => setActionError(null),
    installState,
    installError,
    startInstall,
    cancelInstall,
  };

  return <UpdaterContext.Provider value={value}>{children}</UpdaterContext.Provider>;
}

export function useUpdater(): UpdaterState {
  const ctx = useContext(UpdaterContext);
  if (!ctx) throw new Error("useUpdater must be used within UpdateProvider");
  return ctx;
}
