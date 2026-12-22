import { useEffect, useRef, useState } from "react";
import { AppDataProvider, useAppData } from "./hooks/useAppData";
import { PipelineProvider } from "./hooks/usePipeline";
import { CinemaCornerProvider } from "./hooks/useCinemaCorner";
import { HardsubProvider } from "./hooks/useHardsub";
import { TaskFocusProvider, useTaskFocus } from "./hooks/useTaskFocus";
import { UpdateProvider } from "./hooks/useUpdater";
import { TaskDock } from "./components/tasks/TaskDock";
import { SoftsubAddModal } from "./components/pipeline/SoftsubAddModal";
import { Header } from "./components/Header";
import { Home } from "./pages/Home";
import { SettingsPage } from "./pages/SettingsPage";
import { SetupPage } from "./pages/SetupPage";
import { api } from "./lib/api";
import type { PageId } from "./types";

export default function App() {
  return (
    <AppDataProvider>
      <PipelineProvider>
        <CinemaCornerProvider>
          <HardsubProvider>
            <TaskFocusProvider>
              <UpdateProvider>
                <Shell />
              </UpdateProvider>
            </TaskFocusProvider>
          </HardsubProvider>
        </CinemaCornerProvider>
      </PipelineProvider>
    </AppDataProvider>
  );
}

/**
 * پوستهٔ برنامه — مسیریابی.
 * معاونت راه‌اندازی فقط یک‌بار: اگر setupCompleted نباشد و ابزارهای حیاتی
 * (ffmpeg/ffprobe) نباشند، صفحهٔ setup پیش از هر چیز می‌آید. تصمیم فقط با
 * دادهٔ واقعی بک‌اند گرفته می‌شود و یک‌بار است — تغییر ابزارها در میانهٔ
 * کارِ کاربر، مسیر را عوض نمی‌کند.
 */
function Shell() {
  const [page, setPage] = useState<PageId>("home");
  const { settings, tools, toolsLoading, reloadSettings } = useAppData();
  const { softsubPaths, closeSoftsub } = useTaskFocus();
  const decidedRef = useRef(false);
  // کار ناتمام تنظیمات با تغییر صفحه از بین نرود — وقتی تغییرات
  // ذخیره‌نشده دارد، پنهان (نه unmount) باقی می‌ماند. تاریخچه و ویرایشگر
  // زیرنویس عمداً مسیر عمومی ندارند؛ منطق داخلی تاریخچه در Backend حفظ شده
  // است و فایل‌های ویرایشگر برای استفادهٔ داخلی/آینده باقی می‌مانند.
  const [settingsDirty, setSettingsDirty] = useState(false);

  useEffect(() => {
    // صفحهٔ راه‌اندازی (inline در index.html) فقط تا اولین رنگ‌آمیزی رابط
    // اصلی باقی می‌ماند؛ پنجره از همان ابتدا پس‌زمینهٔ تیره دارد.
    requestAnimationFrame(() => {
      document.getElementById("boot")?.remove();
      document.documentElement.dataset.appReady = "true";
    });
  }, []);

  useEffect(() => {
    if (decidedRef.current || toolsLoading) return;
    decidedRef.current = true;
    const setupDone = settings?.setupCompleted ?? false;
    const coreMissing = tools
      .filter((t) => t.id === "ffmpeg" || t.id === "ffprobe")
      .some((t) => t.status !== "found");
    // preview فقط-dev برای دیدن معاونت روی ماشین‌های کامل (در بیلد نهایی حذف می‌شود)
    const forceSetup =
      import.meta.env.DEV && new URLSearchParams(window.location.search).has("setup");
    if (forceSetup || (!setupDone && coreMissing)) setPage("setup");
  }, [tools, toolsLoading, settings]);

  const enterApp = async () => {
    try {
      const current = await api.getSettings();
      await api.saveSettings({ ...current, setupCompleted: true });
      await reloadSettings();
    } catch {
      // حتی اگر ذخیرهٔ پرچم ناموفق بود، کاربر آزاد است وارد شود
    }
    setPage("home");
  };

  return (
    <div dir="rtl" className="flex h-screen flex-col bg-surface-0 text-ink-1">
      <Header onNavigate={setPage} page={page} />
      <div className="flex min-h-0 flex-1 flex-col">
        <main className="min-h-0 flex-1 overflow-y-auto">
          <SoftsubAddModal
            open={softsubPaths !== null}
            paths={softsubPaths ?? []}
            onClose={closeSoftsub}
          />
          {page === "setup" && <SetupPage onEnter={() => void enterApp()} />}
          {page === "home" && <Home onNavigate={setPage} />}
          {(page === "settings" || settingsDirty) && (
            <div className={page === "settings" ? "" : "hidden"}>
              <SettingsPage onDirtyChange={setSettingsDirty} />
            </div>
          )}
          {/* صفحهٔ تاریخچه/ویرایشگر عمداً route عمومی ندارد. */}
        </main>
        <TaskDock onNavigate={setPage} page={page} />
      </div>
    </div>
  );
}
