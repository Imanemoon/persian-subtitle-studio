import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useState,
  type ReactNode,
} from "react";
import { listen } from "@tauri-apps/api/event";
import { api } from "../lib/api";
import type {
  ExtractionPlan,
  ExtractionPlanItem,
  HomeSelection,
  LogEntry,
  OpsProgress,
  ScanProgress,
  ScanSummary,
  Settings,
  ToolInfo,
  VideoEntry,
} from "../types";

interface AppDataState {
  library: VideoEntry[];
  lastScan: ScanSummary | null;
  progress: ScanProgress | null;
  scanning: boolean;
  tools: ToolInfo[];
  toolsLoading: boolean;
  settings: Settings | null;
  logs: LogEntry[];
  error: string | null;
  opsRunning: boolean;
  opsProgress: OpsProgress | null;
  opsSummary: string | null;
  /** انتخاب صفحهٔ خانه — پوشه یا چند فایل (دو هم‌زمان نه) */
  selection: HomeSelection | null;
  setFolderSelection: (path: string) => void;
  setFileSelection: (paths: string[]) => void;
  clearSelection: () => void;
  setError: (message: string | null) => void;
  applyEntry: (entry: VideoEntry) => void;
  refreshLibrary: () => Promise<void>;
  refreshTools: () => Promise<void>;
  refreshLogs: () => Promise<void>;
  reloadSettings: () => Promise<void>;
  startScan: (root: string) => Promise<void>;
  stopScan: () => Promise<void>;
  analyzeVideo: (path: string) => Promise<void>;
  analyzeAll: () => Promise<void>;
  extractTrack: (path: string, streamIndex: number) => Promise<void>;
  extractTrackForReview: (path: string, streamIndex: number) => Promise<void>;
  promoteReview: (path: string, streamIndex: number) => Promise<void>;
  planExtractionAll: () => Promise<ExtractionPlan | null>;
  executeExtractionPlan: (items: ExtractionPlanItem[]) => Promise<void>;
  cancelOps: () => Promise<void>;
}

const AppDataContext = createContext<AppDataState | null>(null);

const LOG_CAP = 1000;

export function AppDataProvider({ children }: { children: ReactNode }) {
  const [library, setLibrary] = useState<VideoEntry[]>([]);
  const [lastScan, setLastScan] = useState<ScanSummary | null>(null);
  const [progress, setProgress] = useState<ScanProgress | null>(null);
  const [scanning, setScanning] = useState(false);
  const [tools, setTools] = useState<ToolInfo[]>([]);
  const [toolsLoading, setToolsLoading] = useState(true);
  const [settings, setSettings] = useState<Settings | null>(null);
  const [logs, setLogs] = useState<LogEntry[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [opsRunning, setOpsRunning] = useState(false);
  const [opsProgress, setOpsProgress] = useState<OpsProgress | null>(null);
  const [opsSummary, setOpsSummary] = useState<string | null>(null);
  const [selection, setSelection] = useState<HomeSelection | null>(null);

  // انتخاب پوشه و فایل با هم جمع‌ناپذیرند — هر setter انتخاب قبلی را جایگزین می‌کند
  const setFolderSelection = useCallback((path: string) => {
    setSelection({ kind: "folder", path });
  }, []);

  const setFileSelection = useCallback((paths: string[]) => {
    setSelection({ kind: "files", paths });
  }, []);

  const clearSelection = useCallback(() => setSelection(null), []);

  const applyEntry = useCallback((entry: VideoEntry) => {
    setLibrary((prev) => {
      const index = prev.findIndex((e) => e.id === entry.id);
      if (index === -1) return prev;
      const next = [...prev];
      next[index] = entry;
      return next;
    });
  }, []);

  const refreshLibrary = useCallback(async () => {
    setLibrary(await api.getLibrary());
  }, []);

  const refreshTools = useCallback(async () => {
    setToolsLoading(true);
    try {
      setTools(await api.detectTools());
    } finally {
      setToolsLoading(false);
    }
  }, []);

  const refreshLogs = useCallback(async () => {
    setLogs(await api.getLogs(500));
  }, []);

  const reloadSettings = useCallback(async () => {
    setSettings(await api.getSettings());
  }, []);

  const startScan = useCallback(async (root: string) => {
    setError(null);
    setScanning(true);
    setProgress(null);
    try {
      await api.startScan(root);
    } catch (e) {
      setScanning(false);
      setError(String(e));
      throw e;
    }
  }, []);

  const stopScan = useCallback(async () => {
    try {
      await api.stopScan();
    } catch (e) {
      setError(String(e));
    }
  }, []);

  const analyzeVideo = useCallback(
    async (path: string) => {
      setError(null);
      try {
        const entry = await api.analyzeVideo(path);
        applyEntry(entry);
      } catch (e) {
        setError(String(e));
      }
    },
    [applyEntry],
  );

  const analyzeAll = useCallback(async () => {
    setError(null);
    setOpsSummary(null);
    setOpsRunning(true);
    setOpsProgress(null);
    try {
      await api.analyzeAll();
    } catch (e) {
      setOpsRunning(false);
      setError(String(e));
    }
  }, []);

  const extractTrack = useCallback(async (path: string, streamIndex: number) => {
    setError(null);
    try {
      await api.extractTrack(path, streamIndex);
    } catch (e) {
      setError(String(e));
    }
  }, []);

  const extractTrackForReview = useCallback(async (path: string, streamIndex: number) => {
    setError(null);
    try {
      await api.extractTrackForReview(path, streamIndex);
    } catch (e) {
      setError(String(e));
    }
  }, []);

  const promoteReview = useCallback(async (path: string, streamIndex: number) => {
    setError(null);
    try {
      await api.promoteReview(path, streamIndex);
    } catch (e) {
      setError(String(e));
    }
  }, []);

  const planExtractionAll = useCallback(async (): Promise<ExtractionPlan | null> => {
    setError(null);
    try {
      return await api.planExtractionAll();
    } catch (e) {
      setError(String(e));
      return null;
    }
  }, []);

  const executeExtractionPlan = useCallback(async (items: ExtractionPlanItem[]) => {
    setError(null);
    setOpsSummary(null);
    setOpsRunning(true);
    setOpsProgress(null);
    try {
      await api.executeExtractionPlan(items);
    } catch (e) {
      setOpsRunning(false);
      setError(String(e));
    }
  }, []);

  const cancelOps = useCallback(async () => {
    try {
      await api.cancelSubtitleOps();
    } catch (e) {
      setError(String(e));
    }
  }, []);

  useEffect(() => {
    let disposed = false;
    const unlisteners: Array<() => void> = [];

    // داده‌های ضروری رابط کاربری زودتر و مستقل بارگذاری می‌شوند؛ تشخیص
    // ابزارهای خارجی (پروسه‌های جدا) در پس‌زمینه ادامه می‌یابد و مانع نمایش
    // صفحهٔ اصلی یا پاسخ‌گویی آن نمی‌شود.
    (async () => {
      const fastResults = await Promise.allSettled([
        api.getSettings(),
        api.getLibrary(),
        api.getLastScan(),
        api.isScanning(),
        api.getLogs(500),
      ]);
      if (disposed) return;
      const [settingsR, libraryR, lastScanR, scanningR, logsR] = fastResults;
      if (settingsR.status === "fulfilled") setSettings(settingsR.value);
      if (libraryR.status === "fulfilled") setLibrary(libraryR.value);
      if (lastScanR.status === "fulfilled") setLastScan(lastScanR.value);
      if (scanningR.status === "fulfilled") setScanning(scanningR.value);
      if (logsR.status === "fulfilled") setLogs(logsR.value);
      const firstFailure = fastResults.find(
        (result): result is PromiseRejectedResult => result.status === "rejected",
      );
      if (firstFailure) {
        setError(`خطا در بارگذاری اولیه: ${String(firstFailure.reason)}`);
      }
    })();
    (async () => {
      try {
        const toolsResult = await api.detectTools();
        if (!disposed) setTools(toolsResult);
      } catch (error) {
        if (!disposed) {
          setTools([]);
          setError((previous) => previous ?? `بررسی ابزارها ناموفق بود: ${String(error)}`);
        }
      } finally {
        if (!disposed) setToolsLoading(false);
      }
    })();

    const register = async () => {
      unlisteners.push(
        await listen<ScanProgress>("scan:progress", (event) => {
          setProgress(event.payload);
        }),
      );
      unlisteners.push(
        await listen<ScanSummary>("scan:done", (event) => {
          // ابتدا library هم‌نسل را می‌گیریم، بعد «پایان اسکن» را اعلام می‌کنیم؛
          // وگرنه یک فریم، lastScan تازه با library قبلی جفت می‌شود و شمارش
          // ویدیوهای پوشه اشتباه/خالی دیده می‌شود.
          void (async () => {
            const fresh = await api.getLibrary().catch(() => null);
            setScanning(false);
            setProgress(null);
            // بدون library هم‌نسل، lastScan تازه را اعلام نمی‌کنیم تا UI
            // هرگز شمارش ویدیوهای پوشه را از دادهٔ کهنه نسازد.
            if (fresh) {
              setLastScan(event.payload);
              setLibrary(fresh);
            }
          })();
        }),
      );
      unlisteners.push(
        await listen<VideoEntry>("library:entry", (event) => {
          applyEntry(event.payload);
        }),
      );
      // pipeline پس از اسکن انتخاب‌شده، کل کتابخانه را جایگزین می‌کند
      unlisteners.push(
        await listen<VideoEntry[]>("library:replaced", (event) => {
          setLibrary(event.payload);
        }),
      );
      unlisteners.push(
        await listen<OpsProgress>("ops:progress", (event) => {
          setOpsProgress(event.payload);
        }),
      );
      unlisteners.push(
        await listen<OpsProgress>("ops:done", (event) => {
          setOpsRunning(false);
          setOpsProgress(null);
          setOpsSummary(event.payload.message || null);
        }),
      );
      unlisteners.push(
        await listen<LogEntry>("log:new", (event) => {
          setLogs((prev) => {
            const next = [...prev, event.payload];
            return next.length > LOG_CAP ? next.slice(next.length - LOG_CAP) : next;
          });
        }),
      );
    };
    void register();

    return () => {
      disposed = true;
      unlisteners.forEach((u) => u());
    };
  }, [applyEntry]);

  const value: AppDataState = {
    library,
    lastScan,
    progress,
    scanning,
    tools,
    toolsLoading,
    settings,
    logs,
    error,
    opsRunning,
    opsProgress,
    opsSummary,
    selection,
    setFolderSelection,
    setFileSelection,
    clearSelection,
    setError,
    applyEntry,
    refreshLibrary,
    refreshTools,
    refreshLogs,
    reloadSettings,
    startScan,
    stopScan,
    analyzeVideo,
    analyzeAll,
    extractTrack,
    extractTrackForReview,
    promoteReview,
    planExtractionAll,
    executeExtractionPlan,
    cancelOps,
  };

  return <AppDataContext.Provider value={value}>{children}</AppDataContext.Provider>;
}

export function useAppData(): AppDataState {
  const ctx = useContext(AppDataContext);
  if (!ctx) throw new Error("useAppData must be used within AppDataProvider");
  return ctx;
}
