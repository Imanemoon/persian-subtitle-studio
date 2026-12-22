import { useState } from "react";
import {
  ArrowUpCircle,
  Clapperboard,
  Home,
  Settings,
} from "lucide-react";
import type { LucideIcon } from "lucide-react";
import type { PageId } from "../types";
import { useTaskFocus } from "../hooks/useTaskFocus";
import { useUpdater } from "../hooks/useUpdater";
import { UpdateModal } from "./update/UpdateModal";

const NAV_ITEMS: Array<{ id: PageId; title: string; icon: LucideIcon }> = [
  { id: "home", title: "خانه", icon: Home },
  { id: "settings", title: "تنظیمات", icon: Settings },
];

/**
 * هدر سراسری — فقط خانه و تنظیمات در ناوبری عمومی هستند.
 *
 * تاریخچه و ویرایشگر زیرنویس عمداً از ناوبری حذف شده‌اند؛ تاریخچه در
 * Backend برای تشخیص پردازش تکراری و بازیابی باقی می‌ماند و کد ویرایشگر
 * برای استفادهٔ داخلی/آینده حفظ می‌شود، اما هیچ ورودی عمومی به آن‌ها
 * نمایش داده نمی‌شود. لوگو میان‌بر خانه است و آیتم فعال هایلایت می‌شود.
 * ناوبری تسک‌ها از جعبهٔ اعلان‌ها انجام می‌شود.
 */
export function Header({
  onNavigate,
  page,
}: {
  onNavigate: (page: PageId) => void;
  page: PageId;
}) {
  const {
    state,
    checking,
    actionError,
    manualCheck,
    openReleasePage,
    promptOpen,
    openPrompt,
    dismissPrompt,
    installState,
    installError,
    startInstall,
    cancelInstall,
  } = useUpdater();
  const { focus, setFocus } = useTaskFocus();
  const [manualUpdateOpen, setManualUpdateOpen] = useState(false);
  const updateAvailable = state?.status === "updateAvailable";
  const updateModalOpen = Boolean(promptOpen) || manualUpdateOpen;
  const closeUpdateModal = () => {
    setManualUpdateOpen(false);
    dismissPrompt?.();
  };
  const laterUpdate = () => {
    setManualUpdateOpen(false);
    (dismissPrompt ?? closeUpdateModal)();
  };
  const openUpdate = () => {
    setManualUpdateOpen(true);
    openPrompt?.();
  };

  /**
   * از هر صفحه‌ای به Home برمی‌گردد. اگر کاربر همین حالا داخل نمای یک تسک
   * (نتایج/هاردساب) است، فقط همان نما را می‌بندد؛ پردازش پس‌زمینه متوقف نمی‌شود.
   */
  const goHome = () => {
    if (page === "home" && focus !== null) setFocus(null);
    onNavigate("home");
  };

  return (
    <header className="relative z-30 flex h-14 shrink-0 items-center justify-between border-b border-line bg-surface-1 px-4">
      <button
        onClick={goHome}
        className="flex items-center gap-2.5 rounded-lg px-1.5 py-1 transition-colors hover:bg-surface-2"
        title="خانه"
      >
        <div className="flex size-8 items-center justify-center rounded-lg bg-accent text-zinc-950">
          <Clapperboard className="size-4.5" />
        </div>
        <span className="text-sm font-bold text-ink-1">SubSync Studio</span>
      </button>

      <div className="flex items-center gap-1">
        {updateAvailable && (
          <button
            title="نسخهٔ جدید SubSync Studio موجود است"
            aria-label="نسخهٔ جدید SubSync Studio موجود است"
            onClick={openUpdate}
            className="relative flex size-9 items-center justify-center rounded-lg text-amber-400 transition-colors hover:bg-surface-2"
          >
            <ArrowUpCircle className="size-4.5" aria-hidden />
            <span className="absolute end-1 top-1 size-1.5 rounded-full bg-amber-400" />
          </button>
        )}
        {NAV_ITEMS.map(({ id, title, icon: Icon }) => {
          const active = page === id;
          return (
            <button
              key={id}
              title={title}
              aria-label={title}
              aria-current={active ? "page" : undefined}
              onClick={() => (id === "home" ? goHome() : onNavigate(id))}
              className={`flex h-9 items-center gap-2 rounded-lg px-2.5 transition-colors ${
                active
                  ? "bg-surface-2 text-ink-1"
                  : "text-ink-2 hover:bg-surface-2 hover:text-ink-1"
              }`}
            >
              <Icon className="size-4.5" />
              <span className="hidden text-xs sm:inline">{title}</span>
            </button>
          );
        })}
      </div>

      <UpdateModal
        open={updateModalOpen}
        state={state}
        checking={checking}
        actionError={actionError}
        installState={installState}
        installError={installError}
        onManualCheck={() => void manualCheck()}
        onOpenReleasePage={() => void openReleasePage()}
        onInstallNow={() => void (startInstall ?? (async () => {}))()}
        onCancelInstall={() => void (cancelInstall ?? (async () => {}))()}
        onLater={laterUpdate}
        onClose={closeUpdateModal}
      />
    </header>
  );
}
