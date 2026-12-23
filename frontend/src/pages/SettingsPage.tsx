import { useEffect, useRef, useState } from "react";
import { ask } from "@tauri-apps/plugin-dialog";
import { listen } from "@tauri-apps/api/event";
import {
  AlertTriangle,
  Bell,
  Check,
  ChevronDown,
  ExternalLink,
  Film,
  FolderOpen,
  FolderSync,
  KeyRound,
  RefreshCw,
  Save,
  Settings as SettingsIcon,
  ShieldCheck,
  Trash2,
  Type,
  Wrench,
  X,
} from "lucide-react";
import { useAppData } from "../hooks/useAppData";
import { useUpdater } from "../hooks/useUpdater";
import { formatNumber, formatTimestamp } from "../lib/format";
import type { WatchStatus } from "../types/watch";
import { Badge, Button, Card, SectionTitle, Toggle } from "../components/ui";
import { api, type SetupProgressPayload, type SetupToolStatus } from "../lib/api";
import type { HardsubSettings, Settings } from "../types";

/** فهرست بخش‌های تنظیمات — نوار پرش سریع بالای صفحه */
const SETTINGS_SECTIONS: Array<{ id: string; label: string }> = [
  { id: "sec-prereq", label: "پیش‌نیازها" },
  { id: "sec-keys", label: "کلیدهای API" },
  { id: "sec-processing", label: "پردازش" },
  { id: "sec-update", label: "بروزرسانی" },
  { id: "sec-watch", label: "پوشهٔ نظارت" },
  { id: "sec-notifications", label: "اعلان‌ها" },
  { id: "sec-hardsub", label: "هاردساب" },
  { id: "sec-typography", label: "تایپوگرافی" },
];

function jumpToSection(id: string) {
  const el = document.getElementById(id);
  if (!el) return;
  const reduced = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  el.scrollIntoView({ behavior: reduced ? "auto" : "smooth", block: "start" });
}

/** رنگ ASS (&H[AA]BBGGRR) → #RRGGBB برای نمایش در رنگ‌انتخابگر — نامعتبر → null */
function assColorToHex(value: string): string | null {
  const match = value.trim().match(/^&H(?:[0-9A-Fa-f]{2})?([0-9A-Fa-f]{6})$/);
  if (!match) return null;
  const bbggrr = match[1];
  return `#${bbggrr.slice(4)}${bbggrr.slice(2, 4)}${bbggrr.slice(0, 2)}`.toUpperCase();
}

/** رنگ‌انتخابگر → فرمت ASS با آلفای صفر — خروجی همیشه معتبر است */
function hexToAssColor(hex: string): string {
  const r = hex.slice(1, 3);
  const g = hex.slice(3, 5);
  const b = hex.slice(5, 7);
  return `&H00${b}${g}${r}`.toUpperCase();
}

/** برچسب فارسی وضعیت ابزارها — قرینه SetupToolStatus بک‌اند */
const PREREQ_STATE: Record<
  string,
  { label: string; tone: "success" | "warn" | "danger" }
> = {
  found: { label: "آماده", tone: "success" },
  missing: { label: "نصب نشده", tone: "warn" },
  broken: { label: "خراب — نیاز به تعمیر", tone: "danger" },
};

/** نتیجهٔ بازخوانی وضعیت کلید — همان چیزی که واقعاً دیده شد، نه صرفاً «درخواست موفق بود» */
type KeyStatusRefresh = { state: "stored" | "missing" | "unknown"; error: string | null };

export function SettingsPage({
  onDirtyChange,
}: {
  /** گزارش «تغییرات ذخیره‌نشده» به پوسته — تا تغییر صفحه پیش‌نویس را دور نریزد */
  onDirtyChange?: (dirty: boolean) => void;
} = {}) {
  const { settings, reloadSettings } = useAppData();
  const [draft, setDraft] = useState<Settings | null>(null);
  const [saving, setSaving] = useState(false);
  const [message, setMessage] = useState<{ tone: "success" | "danger"; text: string } | null>(null);

  // ---- SubSource API key — کاملاً مستقل از draft و دکمهٔ ذخیرهٔ تنظیمات؛
  // مقدار کلید فقط در این input محلی می‌ماند و هرگز به Settings/draft نمی‌رود ----
  const [keyStatus, setKeyStatus] = useState<"checking" | "stored" | "missing" | "unknown">(
    "checking",
  );
  const [keyInput, setKeyInput] = useState("");
  const [keyBusy, setKeyBusy] = useState<"save" | "delete" | null>(null);
  const [keyMessage, setKeyMessage] = useState<{ tone: "success" | "danger"; text: string } | null>(
    null,
  );
  // نمایش فقط‌UI: SubSource در همین صفحه «منبع اصلی» است و تنظیمات هیچ فیلد
  // provider فعال/ترجیحی جداگانه‌ای ندارد؛ پس دو منبع اختیاریِ کلیدمحور به‌صورت
  // پیش‌فرض جمع می‌شوند تا اولویت اجرایی یا تنظیمات ذخیره‌شده تغییر نکند.
  const [otherProvidersOpen, setOtherProvidersOpen] = useState(false);

  useEffect(() => {
    let cancelled = false;
    api
      .hasSubsourceApiKey()
      .then((stored) => {
        if (!cancelled) setKeyStatus(stored ? "stored" : "missing");
      })
      .catch((e) => {
        if (!cancelled) {
          // خطای زیرساخت هرگز به «ذخیره نشده» تبدیل نمی‌شود — وضعیت نامشخص می‌ماند
          setKeyStatus("unknown");
          setKeyMessage({
            tone: "danger",
            text: `خواندن وضعیت کلید از Credential Manager ناموفق بود — وضعیت نامشخص است: ${String(e)}`,
          });
        }
      });
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    if (settings && draft === null) {
      setDraft(structuredClone(settings));
    }
  }, [settings, draft]);

  const dirty = JSON.stringify(draft) !== JSON.stringify(settings);

  useEffect(() => {
    onDirtyChange?.(dirty);
  }, [dirty, onDirtyChange]);

  useEffect(() => {
    if (message?.tone !== "success") return;
    const timer = window.setTimeout(() => setMessage(null), 5_000);
    return () => window.clearTimeout(timer);
  }, [message]);

  useEffect(() => {
    if (keyMessage?.tone !== "success") return;
    const timer = window.setTimeout(() => setKeyMessage(null), 5_000);
    return () => window.clearTimeout(timer);
  }, [keyMessage]);

  // ---- همهٔ hookها قبل از هر early return — ترتیب hookها بین renderها ثابت است ----

  if (!draft) {
    return (
      <div className="mx-auto max-w-4xl p-6">
        <h1 className="text-xl font-bold">تنظیمات</h1>
        <p className="mt-2 text-sm text-ink-3">در حال بارگذاری…</p>
      </div>
    );
  }

  const patch = (partial: Partial<Settings>) => {
    setDraft((d) => (d ? { ...d, ...partial } : d));
    setMessage(null);
  };

  const save = async () => {
    setSaving(true);
    setMessage(null);
    try {
      // Tool paths are also updated by prerequisite installs while this draft
      // is open, so preserve the current backend-owned paths when saving it.
      const current = await api.getSettings();
      const saved = await api.saveSettings({
        ...draft,
        toolPaths: current.toolPaths,
      });
      await reloadSettings();
      setDraft(structuredClone(saved));
      setMessage({ tone: "success", text: "تنظیمات با موفقیت ذخیره شد." });
    } catch (e) {
      setMessage({ tone: "danger", text: `ذخیره ناموفق بود: ${String(e)}` });
    } finally {
      setSaving(false);
    }
  };

  // ---- کنش‌های API key — مستقل از save عمومی تنظیمات ----

  /** بازخوانی وضعیت کلید — خروجی همان وضعیت مشاهده‌شده است. */
  const refreshKeyStatus = async (): Promise<KeyStatusRefresh> => {
    try {
      const stored = await api.hasSubsourceApiKey();
      const state = stored ? "stored" : "missing";
      setKeyStatus(state);
      return { state, error: null };
    } catch (e) {
      setKeyStatus("unknown");
      return { state: "unknown", error: String(e) };
    }
  };

  const saveKey = async () => {
    const value = keyInput.trim();
    if (!value) {
      setKeyMessage({ tone: "danger", text: "مقدار API key خالی است." });
      return;
    }
    setKeyBusy("save");
    setKeyMessage(null);
    try {
      await api.setSubsourceApiKey(value);
      setKeyInput("");
      const refresh = await refreshKeyStatus();
      if (refresh.state === "stored") {
        setKeyMessage({ tone: "success", text: "API key در Credential Manager ذخیره شد." });
      } else if (refresh.state === "missing") {
        setKeyMessage({
          tone: "danger",
          text: "ذخیرهٔ API key انجام شد، اما بررسی بلافاصلهٔ وضعیت نشان می‌دهد کلید ذخیره نشده است — لطفاً دوباره تلاش کنید.",
        });
      } else {
        setKeyMessage({
          tone: "danger",
          text: `ذخیرهٔ API key انجام شد، اما خواندن مجدد وضعیت ناموفق بود — وضعیت کلید فعلاً نامشخص است: ${refresh.error ?? ""}`,
        });
      }
    } catch (e) {
      setKeyMessage({ tone: "danger", text: `ذخیرهٔ API key ناموفق بود: ${String(e)}` });
    } finally {
      setKeyBusy(null);
    }
  };

  const deleteKey = async () => {
    const ok = await ask(
      "کلید ذخیره‌شدهٔ SubSource حذف شود؟\n\nخود کلید هرگز نمایش داده نمی‌شود و برنامه بدون آن هم کار می‌کند.",
      { title: "حذف SubSource API key", kind: "warning" },
    );
    if (!ok) return;
    setKeyBusy("delete");
    setKeyMessage(null);
    try {
      await api.deleteSubsourceApiKey();
      setKeyInput("");
      const refresh = await refreshKeyStatus();
      if (refresh.state === "missing") {
        setKeyMessage({ tone: "success", text: "API key حذف شد — دانلود ناشناس فعال است." });
      } else if (refresh.state === "stored") {
        setKeyMessage({
          tone: "danger",
          text: "حذف API key انجام شد، اما بررسی بلافاصلهٔ وضعیت همچنان کلید ذخیره‌شده‌ای می‌بیند — ظاهراً حذف کامل نشده است.",
        });
      } else {
        setKeyMessage({
          tone: "danger",
          text: `حذف API key انجام شد، اما خواندن مجدد وضعیت ناموفق بود — وضعیت کلید فعلاً نامشخص است: ${refresh.error ?? ""}`,
        });
      }
    } catch (e) {
      setKeyMessage({ tone: "danger", text: `حذف API key ناموفق بود: ${String(e)}` });
    } finally {
      setKeyBusy(null);
    }
  };

  return (
    <div className="mx-auto max-w-4xl space-y-6 p-6">
      {/* نوار پرش سریع */}
      <div className="sticky top-0 z-20 -mt-2 rounded-xl border border-line/70 bg-surface-1/95 p-1.5 shadow-lg">
        <nav className="flex flex-wrap gap-1" aria-label="پرش به بخش‌های تنظیمات">
          {SETTINGS_SECTIONS.map((section) => (
            <button
              key={section.id}
              onClick={() => jumpToSection(section.id)}
              className="rounded-lg px-2.5 py-1 text-[11px] text-ink-3 transition-colors hover:bg-surface-2 hover:text-ink-1"
            >
              {section.label}
            </button>
          ))}
        </nav>
      </div>

      <div className="flex items-center justify-between">
        <div>
          <h1 className="text-xl font-bold">تنظیمات</h1>
          <p className="mt-1 text-sm text-ink-3">پس از بستن و بازکردن برنامه حفظ می‌شوند.</p>
        </div>
        <div className="flex items-center gap-3">
          {dirty && <Badge tone="warn">تغییرات ذخیره‌نشده</Badge>}
          <Button
            variant="primary"
            onClick={save}
            loading={saving}
            disabled={!dirty && !saving}
            title={dirty ? undefined : "تغییری برای ذخیره وجود ندارد"}
          >
            <Save className="size-4" />
            ذخیره
          </Button>
        </div>
      </div>

      {message && (
        <div
          className={`flex items-center justify-between gap-3 rounded-lg px-4 py-3 text-sm ${
            message.tone === "success"
              ? "border border-emerald-500/30 bg-emerald-500/10 text-emerald-300"
              : "border border-red-500/30 bg-red-500/10 text-red-300"
          }`}
        >
          <span>{message.text}</span>
          <button
            onClick={() => setMessage(null)}
            aria-label="بستن پیام"
            title="بستن پیام"
            className="rounded-md p-1 transition-colors hover:bg-black/20"
          >
            <X className="size-3.5" />
          </button>
        </div>
      )}

      <div id="sec-prereq" className="scroll-mt-24">
        <PrerequisitesSection />
      </div>

      <Card id="sec-keys" className="p-5">
        <SectionTitle icon={KeyRound} title="کلیدهای API (اختیاری)" />
        <div className="space-y-4">
          <div className="space-y-3">
            <h3 className="text-sm font-semibold text-ink-1">SubSource — منبع اصلی دانلود</h3>
            <p className="text-xs leading-6 text-ink-3">
              برای استفادهٔ عادی به کلید نیاز نداری — دانلود زیرنویس بدون کلید هم به‌صورت
              ناشناس کار می‌کند. اگر کلید وارد کنی، دانلود با حساب شخصی خودت انجام می‌شود
              (مثلاً وقتی سهمیهٔ ناشناس محدود است). برای گرفتن کلید: در سایت SubSource
              ثبت‌نام کن و از صفحهٔ پروفایل، یک API key بساز؛ بعد همان را اینجا وارد کن.
            </p>
            <div className="flex flex-wrap items-center gap-2">
              <span className="w-40 shrink-0 text-sm text-ink-2">وضعیت کلید</span>
              {keyStatus === "checking" ? (
                <Badge tone="warn">در حال بررسی…</Badge>
              ) : keyStatus === "stored" ? (
                <Badge tone="success">ذخیره‌شده — دانلود با حساب شما</Badge>
              ) : keyStatus === "missing" ? (
                <Badge tone="success">تنظیم نشده — دانلود ناشناس فعال است</Badge>
              ) : (
                <Badge tone="danger">نامشخص — خطا در خواندن وضعیت</Badge>
              )}
              <Button
                variant="ghost"
                className="h-8 px-3 text-xs"
                onClick={() => void api.openProviderApiPage("subsource")}
                title="بازکردن سایت رسمی SubSource در مرورگر"
              >
                <ExternalLink className="size-3.5" />
                سایت رسمی SubSource
              </Button>
            </div>
            <div className="flex flex-wrap items-center gap-2">
              <span className="w-40 shrink-0 text-sm text-ink-2">کلید جدید</span>
              <input
                type="password"
                dir="ltr"
                autoComplete="new-password"
                value={keyInput}
                disabled={keyBusy !== null}
                onChange={(e) => {
                  setKeyInput(e.target.value);
                  setKeyMessage(null);
                }}
                placeholder="API key را اینجا وارد کنید…"
                className="h-10 min-w-0 flex-1 rounded-lg border border-line bg-surface-2 px-3 text-start font-mono text-xs outline-none focus:border-accent disabled:cursor-not-allowed disabled:opacity-50"
              />
            </div>
            <div className="flex flex-wrap gap-2">
              <Button
                variant="primary"
                onClick={saveKey}
                loading={keyBusy === "save"}
                disabled={keyBusy !== null || !keyInput.trim()}
              >
                <Save className="size-4" />
                ذخیره کلید
              </Button>
              <Button
                variant="danger"
                onClick={deleteKey}
                loading={keyBusy === "delete"}
                disabled={keyBusy !== null || keyStatus !== "stored"}
                title="حذف کلید ذخیره‌شده"
              >
                <Trash2 className="size-4" />
                حذف کلید
              </Button>
            </div>
            {keyMessage && (
              <div
                className={`flex items-center justify-between gap-3 rounded-lg px-4 py-3 text-sm ${
                  keyMessage.tone === "success"
                    ? "border border-emerald-500/30 bg-emerald-500/10 text-emerald-300"
                    : "border border-red-500/30 bg-red-500/10 text-red-300"
                }`}
              >
                <span>{keyMessage.text}</span>
                <button
                  onClick={() => setKeyMessage(null)}
                  aria-label="بستن پیام"
                  title="بستن پیام"
                  className="rounded-md p-1 transition-colors hover:bg-black/20"
                >
                  <X className="size-3.5" />
                </button>
              </div>
            )}
          </div>

          <div className="border-t border-line pt-4">
            <div className="flex flex-wrap items-start justify-between gap-3">
              <div className="min-w-0">
                <h3 className="text-sm font-semibold text-ink-1">سایر منابع (اختیاری)</h3>
                <p className="mt-1 text-[11px] leading-5 text-ink-3">
                  OpenSubtitles و SubDL فقط با کلید API خودت فعال می‌شوند؛ بدون کلید
                  به‌طور کامل نادیده گرفته می‌شوند.
                </p>
              </div>
              <Button
                type="button"
                variant="ghost"
                className="h-8 shrink-0 px-3 text-xs"
                aria-expanded={otherProvidersOpen}
                aria-controls="other-api-providers"
                onClick={() => setOtherProvidersOpen((open) => !open)}
              >
                <ChevronDown
                  className={`size-3.5 transition-transform ${otherProvidersOpen ? "rotate-180" : ""}`}
                  aria-hidden
                />
                {otherProvidersOpen ? "پنهان کردن APIهای دیگر" : "نمایش APIهای دیگر"}
              </Button>
            </div>

            <div
              id="other-api-providers"
              hidden={!otherProvidersOpen}
              className="mt-4"
            >
              <div className="space-y-5 rounded-xl border border-line bg-surface-2/25 p-4">
                <section
                  aria-labelledby="provider-opensubtitles-title"
                  className="space-y-3"
                >
                  <h3
                    id="provider-opensubtitles-title"
                    className="text-sm font-semibold text-ink-1"
                  >
                    OpenSubtitles — منبع اختیاری
                  </h3>
                  <p className="text-xs leading-6 text-ink-3">
                    برنامه همیشه منابع کلید-آزاد (SubSource و Podnapisi) را بررسی می‌کند.
                    OpenSubtitles یک منبع اختیاری با کلید API رایگان است: در سایت رسمی
                    ثبت‌نام کن، از صفحهٔ API keys کلید بساز و اینجا وارد کن. بدون کلید این
                    منبع نادیده گرفته می‌شود و بقیهٔ برنامه بی‌تأثیر است. کلیدها فقط در
                    Credential Manager ویندوز ذخیره می‌شوند — هرگز در فایل تنظیمات یا لاگ.
                  </p>
                  <div className="flex flex-wrap items-center gap-2">
                    <Button
                      variant="ghost"
                      className="h-8 px-3 text-xs"
                      onClick={() => void api.openProviderApiPage("opensubtitles")}
                      title="بازکردن صفحهٔ رسمی API keys در مرورگر"
                    >
                      <ExternalLink className="size-3.5" />
                      صفحهٔ رسمی API keys
                    </Button>
                  </div>
                  <ProviderKeySection
                    label="OpenSubtitles"
                    placeholder="OpenSubtitles API key"
                    missingText="تنظیم نشده — OpenSubtitles در جست‌وجو نیست"
                    hasKey={api.hasOpenSubtitlesApiKey}
                    saveKey={api.setOpenSubtitlesApiKey}
                    removeKey={api.deleteOpenSubtitlesApiKey}
                  />
                </section>

                <section
                  aria-labelledby="provider-subdl-title"
                  className="space-y-3 border-t border-line pt-5"
                >
                  <h3
                    id="provider-subdl-title"
                    className="text-sm font-semibold text-ink-1"
                  >
                    SubDL — منبع اختیاری
                  </h3>
                  <p className="text-xs leading-6 text-ink-3">
                    SubDL یک منبع اختیاری دیگر برای پوشش بیشتر سریال‌ها و فیلم‌هاست و
                    کلید API رایگان می‌خواهد. بدون کلید به‌طور کامل نادیده گرفته می‌شود.
                    کلید فقط در Credential Manager ویندوز ذخیره می‌شود — هرگز در فایل
                    تنظیمات یا لاگ.
                  </p>
                  <div className="flex flex-wrap items-center gap-2">
                    <Button
                      variant="ghost"
                      className="h-8 px-3 text-xs"
                      onClick={() => void api.openProviderApiPage("subdl")}
                      title="بازکردن صفحهٔ رسمی دریافت کلید در مرورگر"
                    >
                      <ExternalLink className="size-3.5" />
                      صفحهٔ رسمی API
                    </Button>
                  </div>
                  <ProviderKeySection
                    label="SubDL"
                    placeholder="SubDL API key"
                    missingText="تنظیم نشده — SubDL در جست‌وجو نیست"
                    hasKey={api.hasSubdlApiKey}
                    saveKey={api.setSubdlApiKey}
                    removeKey={api.deleteSubdlApiKey}
                  />
                </section>
              </div>
            </div>
          </div>
        </div>
      </Card>

      <Card id="sec-processing" className="p-5">
        <SectionTitle icon={SettingsIcon} title="پردازش" />
        <div className="space-y-3">
          <p className="text-xs leading-6 text-ink-3">
            پردازش به‌صورت خودکار انجام می‌شود: استراتژی سینک، انتخاب زیرنویس و حل ابهام‌ها
            با برنامه است و موارد نامطمئن در نتیجه با برچسب «نیازمند بررسی» مشخص می‌شوند.
          </p>
          <div className="flex flex-wrap items-center gap-3">
            <label htmlFor="subtitle-output-mode" className="w-56 shrink-0 text-sm text-ink-2">
              نحوهٔ ذخیرهٔ زیرنویس
            </label>
            <select
              id="subtitle-output-mode"
              value={draft.processing.subtitleOutputMode}
              onChange={(e) =>
                patch({
                  processing: {
                    ...draft.processing,
                    subtitleOutputMode: e.target.value as "softSub" | "sidecar",
                  },
                })
              }
              className="h-10 min-w-52 rounded-lg border border-line bg-surface-2 px-3 text-sm outline-none focus:border-accent"
            >
              <option value="softSub">داخل فایل ویدیو — SoftSub (پیش‌فرض)</option>
              <option value="sidecar">فایل جدا کنار ویدیو — سازگار با تلویزیون‌ها</option>
            </select>
          </div>
          <p className="text-xs leading-6 text-ink-3">
            در حالت SoftSub، زیرنویس فارسیِ سینک‌شده داخل ویدیو قرار می‌گیرد. نام خروجی همیشه
            هم‌نام خود ویدیو است و فایل‌های موجود هرگز بازنویسی نمی‌شوند.
          </p>
        </div>
      </Card>

      <div id="sec-update" className="scroll-mt-24">
        <UpdateSection />
      </div>

      <div id="sec-watch" className="scroll-mt-24">
        <WatchSection />
      </div>

      <Card id="sec-notifications" className="p-5">
        <SectionTitle icon={Bell} title="اعلان‌ها" />
        <div className="space-y-3">
          <p className="text-xs leading-6 text-ink-3">
            وقتی یک کار طولانی تمام می‌شود (هم‌زمان‌سازی، هاردساب، افزودن زیرنویس چسبیده)
            یک اعلان سیستمی ویندوز با نام و آیکون SubSync Studio می‌آید — حتی وقتی
            پنجره بسته یا کوچک شده است.
          </p>
          <Toggle
            checked={draft.notifications.enabled}
            onChange={(v) => patch({ notifications: { ...draft.notifications, enabled: v } })}
            label="اعلان‌های سیستمی"
            hint="کلید اصلی همهٔ اعلان‌ها (پیش‌فرض: فعال)"
          />
          <Toggle
            checked={draft.notifications.pipelineDone}
            onChange={(v) => patch({ notifications: { ...draft.notifications, pipelineDone: v } })}
            label="پایان سینک"
            hint="اعلان پس از پایان یا توقف پردازش"
          />
          <Toggle
            checked={draft.notifications.hardsubDone}
            onChange={(v) => patch({ notifications: { ...draft.notifications, hardsubDone: v } })}
            label="پایان هاردساب"
            hint="اعلان پس از پایان حک کردن زیرنویس داخل تصویر"
          />
          <Toggle
            checked={draft.notifications.softsubDone}
            onChange={(v) => patch({ notifications: { ...draft.notifications, softsubDone: v } })}
            label="پایان افزودن زیرنویس چسبیده"
            hint="اعلان پس از دانلود و جانمایی زیرنویس چسبیده"
          />
        </div>
      </Card>

      <Card id="sec-hardsub" className="p-5">
        <SectionTitle icon={Film} title="هاردساب" />
        <div className="space-y-3">
          <p className="text-xs leading-6 text-ink-3">
            هاردساب یعنی حک کردن زیرنویس داخل تصویر ویدیو — به‌صورت اختیاری پس از
            پایان هم‌زمان‌سازی، از پنجرهٔ نتیجه اجرا انجام می‌شود. خروجی همیشه
            فایل جدید کنار ویدیو است (<span dir="ltr" className="font-mono">&lt;نام&gt;.fa.hardsubbed</span>
            ) و فایل اصلی دست‌نخورده می‌ماند.
          </p>
          <div className="flex flex-wrap items-center gap-3">
            <label htmlFor="hardsub-encoder" className="w-56 shrink-0 text-sm text-ink-2">
              انکودر ویدیو
            </label>
            <select
              id="hardsub-encoder"
              value={draft.hardsub.encoder}
              onChange={(e) =>
                patch({
                  hardsub: {
                    ...draft.hardsub,
                    encoder: e.target.value as HardsubSettings["encoder"],
                  },
                })
              }
              className="h-10 min-w-52 rounded-lg border border-line bg-surface-2 px-3 text-sm outline-none focus:border-accent"
            >
              <option value="auto">خودکار — بهترین GPU موجود، در نبود آن CPU (پیش‌فرض)</option>
              <option value="nvidia">فقط NVIDIA</option>
              <option value="intel">فقط Intel</option>
              <option value="amd">فقط AMD</option>
              <option value="cpu">همیشه CPU</option>
            </select>
          </div>
          <div className="flex flex-wrap items-center gap-3">
            <label htmlFor="hardsub-quality" className="w-56 shrink-0 text-sm text-ink-2">
              کیفیت خروجی
            </label>
            <select
              id="hardsub-quality"
              value={draft.hardsub.quality}
              onChange={(e) =>
                patch({
                  hardsub: {
                    ...draft.hardsub,
                    quality: e.target.value as HardsubSettings["quality"],
                  },
                })
              }
              className="h-10 min-w-52 rounded-lg border border-line bg-surface-2 px-3 text-sm outline-none focus:border-accent"
            >
              <option value="fast">سریع — سرعت اول (پیش‌فرض)</option>
              <option value="balanced">متعادل</option>
              <option value="high">باکیفیت — کندتر</option>
            </select>
          </div>
          <p className="text-xs leading-6 text-ink-3">
            در حالت خودکار، بهترین انکودر GPU با یک آزمایش کوتاه تشخیص داده می‌شود؛ اگر
            هاردساب روی کارت گرافیک شما مشکل داشت، انکودر را روی CPU بگذارید.
          </p>
          <div className="rounded-lg border border-line bg-surface-2/40 px-3 py-2.5">
            <Toggle
              checked={draft.hardsub.forceHardsub}
              onChange={(v) =>
                patch({ hardsub: { ...draft.hardsub, forceHardsub: v } })
              }
              label="بررسی کامل هاردساب برای همهٔ قسمت‌ها"
              hint="بدون این گزینه، پس از تأیید مستقل سه قسمت اول یک گروه، بقیهٔ قسمت‌های همان گروه بدون تکرار بررسی تصویری هاردساب شناسایی می‌شوند. با روشن‌کردن این گزینه میان‌برها کنار گذاشته می‌شوند و هر قسمت جداگانه بررسی می‌شود؛ برای بازبینی فایل‌های مشکوک مناسب است."
            />
          </div>
        </div>
      </Card>

      <Card id="sec-typography" className="p-5">
        <SectionTitle icon={Type} title="تایپوگرافی هاردساب" />
        <div className="space-y-3">
          <p className="text-xs leading-6 text-ink-3">
            ظاهر هاردساب را سفارشی کن — فونت، اندازه، رنگ و جای متن. اتصال حروف فارسی
            و راست‌به‌چپ خودکار انجام می‌شود.
          </p>
          <Toggle
            checked={draft.hardsubTypography.enabled}
            onChange={(v) =>
              patch({ hardsubTypography: { ...draft.hardsubTypography, enabled: v } })
            }
            label="فونت و رنگ سفارشی برای هاردساب"
            hint="خاموش = ظاهر پیش‌فرض پخش‌کننده‌ها (پیش‌فرض)"
          />
          {draft.hardsubTypography.enabled && (
            <>
              <div className="flex flex-wrap items-center gap-2">
                <span className="w-56 shrink-0 text-sm text-ink-2">نام فونت</span>
                <input
                  dir="ltr"
                  value={draft.hardsubTypography.fontName}
                  onChange={(e) =>
                    patch({
                      hardsubTypography: {
                        ...draft.hardsubTypography,
                        fontName: e.target.value,
                      },
                    })
                  }
                  placeholder="مثلاً Vazirmatn"
                  className="h-10 min-w-56 flex-1 rounded-lg border border-line bg-surface-2 px-3 text-sm outline-none focus:border-accent"
                />
              </div>
              <div className="flex flex-wrap items-center gap-2">
                <span className="w-56 shrink-0 text-sm text-ink-2">فایل فونت (پیشنهادی)</span>
                <span
                  dir="ltr"
                  className="min-w-40 flex-1 truncate rounded-lg border border-line bg-surface-2 px-3 py-2 font-mono text-xs text-ink-2"
                  title={draft.hardsubTypography.fontPath ?? ""}
                >
                  {draft.hardsubTypography.fontPath ?? "— بدون فایل: از فونت‌های نصب‌شدهٔ ویندوز"}
                </span>
                <Button
                  variant="ghost"
                  onClick={async () => {
                    const picked = await api.pickFont();
                    if (picked) {
                      patch({ hardsubTypography: { ...draft.hardsubTypography, fontPath: picked } });
                    }
                  }}
                >
                  انتخاب فایل فونت…
                </Button>
                {draft.hardsubTypography.fontPath && (
                  <Button
                    variant="danger"
                    className="h-10 px-3"
                    onClick={() =>
                      patch({ hardsubTypography: { ...draft.hardsubTypography, fontPath: null } })
                    }
                    title="حذف فایل فونت"
                  >
                    <Trash2 className="size-4" />
                  </Button>
                )}
              </div>
              <p className="text-xs leading-6 text-ink-3">
                با انتخاب فایل فونت، نتیجهٔ رندر قطعی است؛ بدون آن اگر فونت روی ویندوز نصب
                نباشد، ظاهر پیش‌فرض استفاده می‌شود.
              </p>
              <div className="flex flex-wrap items-center gap-2">
                <span className="w-56 shrink-0 text-sm text-ink-2">اندازهٔ متن</span>
                <input
                  type="number"
                  min={10}
                  max={96}
                  value={draft.hardsubTypography.fontSize}
                  onChange={(e) =>
                    patch({
                      hardsubTypography: {
                        ...draft.hardsubTypography,
                        fontSize: Number(e.target.value) || 28,
                      },
                    })
                  }
                  className="h-10 w-24 rounded-lg border border-line bg-surface-2 px-3 text-sm outline-none focus:border-accent"
                />
                <span className="w-40 shrink-0 text-sm text-ink-2">فاصله از پایین (پیکسل)</span>
                <input
                  type="number"
                  min={0}
                  max={400}
                  value={draft.hardsubTypography.marginV}
                  onChange={(e) =>
                    patch({
                      hardsubTypography: {
                        ...draft.hardsubTypography,
                        marginV: Number(e.target.value) || 0,
                      },
                    })
                  }
                  className="h-10 w-24 rounded-lg border border-line bg-surface-2 px-3 text-sm outline-none focus:border-accent"
                />
              </div>
              <div className="flex flex-wrap items-center gap-2">
                <AssColorField
                  label="رنگ متن"
                  value={draft.hardsubTypography.primaryColor}
                  onChange={(v) =>
                    patch({
                      hardsubTypography: { ...draft.hardsubTypography, primaryColor: v },
                    })
                  }
                />
              </div>
              <div className="flex flex-wrap items-center gap-2">
                <AssColorField
                  label="رنگ خط دور"
                  value={draft.hardsubTypography.outlineColor}
                  onChange={(v) =>
                    patch({
                      hardsubTypography: { ...draft.hardsubTypography, outlineColor: v },
                    })
                  }
                />
              </div>
              <div className="flex flex-wrap items-center gap-2">
                <span className="w-56 shrink-0 text-sm text-ink-2">ضخامت خط دور</span>
                <input
                  type="number"
                  min={0}
                  max={10}
                  value={draft.hardsubTypography.outline}
                  onChange={(e) =>
                    patch({
                      hardsubTypography: {
                        ...draft.hardsubTypography,
                        outline: Number(e.target.value) || 0,
                      },
                    })
                  }
                  className="h-10 w-24 rounded-lg border border-line bg-surface-2 px-3 text-sm outline-none focus:border-accent"
                />
                <span className="w-40 shrink-0 text-sm text-ink-2">شدت سایه</span>
                <input
                  type="number"
                  min={0}
                  max={10}
                  value={draft.hardsubTypography.shadow}
                  onChange={(e) =>
                    patch({
                      hardsubTypography: {
                        ...draft.hardsubTypography,
                        shadow: Number(e.target.value) || 0,
                      },
                    })
                  }
                  className="h-10 w-24 rounded-lg border border-line bg-surface-2 px-3 text-sm outline-none focus:border-accent"
                />
              </div>
            </>
          )}
        </div>
      </Card>
    </div>
  );
}

/** فیلد رنگ تایپوگرافی — فقط رنگ‌انتخابگر تصویری؛ کاربر با فرمت ASS درگیر نمی‌شود.
 * مقدار مرجع همان مقدار ذخیره‌شده است؛ رنگ‌انتخابگر فقط مقدار معتبر می‌نویسد و
 * مقدارهای قدیمیِ خارج از انتخابگر دست‌نخورده می‌مانند تا پاک نشوند. */
function AssColorField({
  label,
  value,
  onChange,
}: {
  label: string;
  value: string;
  onChange: (next: string) => void;
}) {
  const swatch = assColorToHex(value) ?? "#ffffff";
  return (
    <>
      <span className="w-56 shrink-0 text-sm text-ink-2">{label}</span>
      <input
        type="color"
        value={swatch}
        onChange={(e) => onChange(hexToAssColor(e.target.value))}
        aria-label={label}
        title={`انتخاب ${label}`}
        className="h-10 w-14 shrink-0 cursor-pointer rounded-lg border border-line bg-surface-2 p-1"
      />
      <span
        className="h-10 w-16 shrink-0 rounded-lg border border-line"
        style={{ backgroundColor: swatch }}
        aria-hidden
      />
    </>
  );
}

/**
 * کارت پیش‌نیازها — یک کنش واضح: «بررسی پیش‌نیازها». وضعیت واقعی هر ابزار از
 * بک‌اند می‌آید (اجرای آزمایشی --version، نه صرفاً وجود فایل). مشکل → پنل کهربایی
 * با نصب/تعمیر خودکار از همان سازوکار صفحهٔ راه‌اندازی (دانلود با SHA256، رویداد
 * پیشرفت واقعی، لغو، تأیید پس از نصب). هیچ موفقیتی جعل نمی‌شود.
 */
function PrerequisitesSection() {
  const { refreshTools } = useAppData();
  const [tools, setTools] = useState<SetupToolStatus[] | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [checking, setChecking] = useState(false);
  const [installingId, setInstallingId] = useState<string | null>(null);
  const [progress, setProgress] = useState<SetupProgressPayload | null>(null);
  const [resultMessage, setResultMessage] = useState<{ tone: "success" | "danger"; text: string } | null>(
    null,
  );
  const mountedRef = useRef(true);

  const loadStatus = async () => {
    try {
      const next = await api.setupStatus();
      if (!mountedRef.current) return;
      setTools(next);
      setLoadError(null);
    } catch (e) {
      if (!mountedRef.current) setLoadError(String(e));
    }
  };

  useEffect(() => {
    mountedRef.current = true;
    void loadStatus();
    // پیشرفت و پایان نصب — همان رویدادهای صفحهٔ راه‌اندازی
    const unlistenProgress = listen<SetupProgressPayload>("setup:progress", (event) => {
      if (mountedRef.current) setProgress(event.payload);
    });
    const unlistenDone = listen<{ toolId: string; ok: boolean; error: string | null }>(
      "setup:done",
      (event) => {
        if (!mountedRef.current) return;
        setInstallingId(null);
        setProgress(null);
        const { ok, error } = event.payload;
        void loadStatus().then(() => refreshTools());
        if (ok) {
          setResultMessage({
            tone: "success",
            text: "نصب کامل شد و سلامت ابزار تأیید شد.",
          });
        } else {
          setResultMessage({
            tone: "danger",
            text: `نصب ناموفق بود${error ? `: ${error}` : "."}`,
          });
        }
      },
    );
    return () => {
      mountedRef.current = false;
      void unlistenProgress.then((un) => un());
      void unlistenDone.then((un) => un());
    };
    // وضعیت اولیه و شنونده‌ها فقط یک‌بار نصب می‌شوند
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const recheck = async () => {
    setChecking(true);
    setResultMessage(null);
    try {
      await loadStatus();
      void refreshTools();
      const next = await api.setupStatus();
      setTools(next);
      const problems = next.filter((t) => t.status !== "found");
      if (problems.length === 0) {
        setResultMessage({ tone: "success", text: "همه پیش‌نیازها آماده‌اند." });
      }
    } catch (e) {
      setResultMessage({ tone: "danger", text: `بررسی ناموفق بود: ${String(e)}` });
    } finally {
      setChecking(false);
    }
  };

  const install = async (id: string) => {
    setResultMessage(null);
    setInstallingId(id);
    setProgress(null);
    try {
      await api.installTool(id);
      // پایان و نتیجه از رویداد setup:done می‌آید
    } catch (e) {
      setInstallingId(null);
      setProgress(null);
      setResultMessage({ tone: "danger", text: `شروع نصب ناموفق بود: ${String(e)}` });
    }
  };

  const problems = (tools ?? []).filter((t) => t.status !== "found");
  const allReady = tools !== null && tools.length > 0 && problems.length === 0;
  const installing = installingId !== null;

  return (
    <Card className="p-5">
      <SectionTitle
        icon={Wrench}
        title="پیش‌نیازها"
        extra={
          <Button
            onClick={() => void recheck()}
            loading={checking || installing}
            className="h-8 px-3 text-xs"
          >
            <RefreshCw className="size-3.5" />
            بررسی پیش‌نیازها
          </Button>
        }
      />
      <div className="space-y-3">
        <p className="text-xs leading-6 text-ink-3">
          ابزارهای لازم برای استخراج، هم‌زمان‌سازی و بازکردن آرشیوها به‌صورت
          خودکار شناسایی و مدیریت می‌شوند — نیازی به تنظیم مسیر نیست. اگر چیزی
          جا افتاده باشد، همین‌جا با یک کلیک نصب یا تعمیر می‌شود.
        </p>

        {tools === null && !loadError && (
          <p className="text-sm text-ink-3">در حال بررسی وضعیت…</p>
        )}

        {loadError && (
          <p className="flex items-start gap-1.5 text-xs leading-5 text-red-300">
            <AlertTriangle className="mt-0.5 size-3.5 shrink-0" />
            خواندن وضعیت پیش‌نیازها ناموفق بود: {loadError}
          </p>
        )}

        {/* وضعیت کلی */}
        {tools !== null && (
          <div
            className={`flex flex-wrap items-center gap-3 rounded-lg px-4 py-3 ${
              allReady
                ? "border border-emerald-500/30 bg-emerald-500/10"
                : "border border-amber-500/40 bg-amber-500/10"
            }`}
            role="status"
          >
            {allReady ? (
              <>
                <ShieldCheck className="size-5 shrink-0 text-emerald-400" />
                <span className="text-sm font-semibold text-emerald-300">
                  همه پیش‌نیازها آماده‌اند
                </span>
              </>
            ) : (
              <>
                <AlertTriangle className="size-5 shrink-0 text-amber-400" />
                <span className="text-sm font-semibold text-amber-300">
                  {problems.length === 1
                    ? "یک پیش‌نیاز نیاز به توجه دارد"
                    : `${formatNumber(problems.length)} پیش‌نیاز نیاز به توجه دارند`}
                </span>
              </>
            )}
          </div>
        )}

        {/* پنل مشکل — ابزارهای ناقص + کنش نصب/تعمیر */}
        {problems.length > 0 && (
          <div className="space-y-2 rounded-lg border border-amber-500/30 bg-amber-500/5 p-3">
            {problems.map((tool) => {
              const state = PREREQ_STATE[tool.status] ?? PREREQ_STATE.missing;
              return (
                <div key={tool.id} className="flex flex-wrap items-center gap-2">
                  <Badge tone={state.tone}>{state.label}</Badge>
                  <span className="text-sm text-ink-1">{tool.label}</span>
                  <Button
                    variant="primary"
                    className="ms-auto h-8 px-3 text-xs"
                    loading={installingId === tool.id}
                    disabled={installing}
                    onClick={() => void install(tool.id)}
                    title="نصب یا تعمیر خودکار این پیش‌نیاز"
                  >
                    نصب و تعمیر خودکار
                  </Button>
                </div>
              );
            })}
            {installing && (
              <div className="space-y-1.5 pt-1">
                {progress && (
                  <p className="text-xs leading-5 text-ink-2">{progress.message}</p>
                )}
                {progress && progress.totalBytes > 0 ? (
                  <div className="h-2 overflow-hidden rounded-full bg-zinc-800">
                    <div
                      className="h-full rounded-full bg-accent transition-all"
                      style={{
                        width: `${Math.min(100, Math.round((progress.receivedBytes / progress.totalBytes) * 100))}%`,
                      }}
                    />
                  </div>
                ) : (
                  installing && (
                    <div className="h-2 overflow-hidden rounded-full bg-zinc-800">
                      <div className="h-full w-1/3 animate-pulse rounded-full bg-accent" />
                    </div>
                  )
                )}
                <Button
                  variant="ghost"
                  className="h-7 px-2.5 text-xs"
                  onClick={() => void api.cancelSetup()}
                >
                  توقف نصب
                </Button>
              </div>
            )}
            <p className="text-[11px] leading-5 text-ink-3">
              نصب فقط از منابع رسمی و پس از بررسی سلامت فایل انجام می‌شود؛ پس از
              نصب، درست‌کارکردن ابزار دوباره به‌صورت واقعی آزمایش می‌شود.
            </p>
          </div>
        )}

        {resultMessage && (
          <p
            className={`rounded-lg border px-3 py-2 text-xs leading-5 ${
              resultMessage.tone === "success"
                ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-300"
                : "border-red-500/30 bg-red-500/10 text-red-300"
            }`}
          >
            {resultMessage.text}
          </p>
        )}

        {/* فهرست کامل — حالت سالم هم شفاف می‌ماند */}
        {tools !== null && tools.length > 0 && (
          <details className="text-xs">
            <summary className="cursor-pointer text-ink-3 hover:text-ink-2">
              جزئیات ابزارها ({formatNumber(tools.length)})
            </summary>
            <div className="mt-2 space-y-1.5">
              {tools.map((tool) => {
                const state = PREREQ_STATE[tool.status] ?? PREREQ_STATE.missing;
                return (
                  <div key={tool.id} className="flex items-center gap-2">
                    <Badge tone={state.tone}>{state.label}</Badge>
                    <span className="text-ink-1">{tool.label}</span>
                    <span className="text-ink-3">{tool.sizeHint}</span>
                  </div>
                );
              })}
            </div>
          </details>
        )}
      </div>
    </Card>
  );
}

/** کارت بررسی به‌روزرسانی — وضعیت‌ها از useUpdater؛ بررسی دستی همیشه شبکه. */
function UpdateSection() {
  const { state, checking, actionError, manualCheck, openPrompt } = useUpdater();
  return (
    <Card className="p-5">
      <SectionTitle icon={RefreshCw} title="بروزرسانی برنامه" />
      <div className="space-y-3">
        <p className="text-xs leading-6 text-ink-3">
          برنامه نسخه‌های رسمی و پایدار را بررسی می‌کند و در صورت وجود نسخهٔ
          تازه، پیشنهاد نصب می‌دهد. دانلود و نصب فقط با تأیید شما و پس از بررسی
          سلامت فایل انجام می‌شود؛ بررسی خودکار حداکثر یک‌بار در روز انجام
          می‌شود و خطای شبکه هیچ اختلالی ایجاد نمی‌کند.
        </p>
        <div className="flex flex-wrap items-center gap-3 text-xs text-ink-2">
          <span>
            نسخهٔ نصب‌شده:{" "}
            <span dir="ltr" className="font-mono text-ink-1">
              {state?.currentVersion ?? "…"}
            </span>
          </span>
          {state?.lastCheckedMs !== undefined && (
            <span className="text-ink-3">آخرین بررسی: {formatTimestamp(state.lastCheckedMs)}</span>
          )}
        </div>
        {state?.status === "updateAvailable" && (
          <div className="rounded-lg border border-amber-500/30 bg-amber-500/10 px-3 py-2 text-xs leading-6 text-amber-200">
            نسخهٔ جدید <span dir="ltr" className="font-mono">{state.latestVersion}</span> منتشر شده است
            {state.publishedAtMs !== undefined && <> — تاریخ انتشار: {formatTimestamp(state.publishedAtMs)}</>}
            .{state.releaseNotes && (
              <span className="mt-1 block max-h-24 overflow-y-auto whitespace-pre-wrap text-[11px] text-amber-200/80">
                {state.releaseNotes}
              </span>
            )}
          </div>
        )}
        {state?.status === "upToDate" && (
          <p className="flex items-center gap-1.5 text-xs text-emerald-300">
            <Check className="size-3.5" />
            به‌روز است — جدیدترین نسخهٔ پایدار نصب است.
          </p>
        )}
        {state?.status === "noReleases" && (
          <p className="text-xs text-ink-2">هنوز هیچ نسخهٔ پایداری منتشر نشده است.</p>
        )}
        {state?.status === "failed" && (
          <p className="flex items-start gap-1.5 text-xs leading-5 text-amber-300">
            <AlertTriangle className="mt-0.5 size-3.5 shrink-0" />
            بررسی ناموفق بود: {state.error ?? "خطای نامشخص"}
          </p>
        )}
        {actionError && (
          <p className="text-xs leading-5 text-red-300">{actionError}</p>
        )}
        <div className="flex flex-wrap gap-2">
          <Button loading={checking} onClick={() => void manualCheck()}>
            <RefreshCw className="size-3.5" />
            بررسی به‌روزرسانی
          </Button>
          {state?.status === "updateAvailable" && (
            <Button variant="primary" onClick={() => openPrompt?.()}>
              <RefreshCw className="size-3.5" />
              نمایش و نصب به‌روزرسانی
            </Button>
          )}
        </div>
      </div>
    </Card>
  );
}

/** برچسب فارسی وضعیت هر فایل ردیابی‌شده — قرینه WatchedFileState بک‌اند */
const WATCH_FILE_STATE_LABELS: Record<string, string> = {
  waiting: "در انتظار پایداری",
  ready: "آمادهٔ ارسال",
  submitted: "ارسال‌شده",
  alreadyProcessed: "قبلاً پردازش‌شده",
  inaccessible: "در دسترس نیست",
};

const WATCH_INTERVAL_OPTIONS = [
  { value: 15, label: "15 ثانیه" },
  { value: 30, label: "30 ثانیه" },
  { value: 60, label: "1 دقیقه" },
  { value: 300, label: "5 دقیقه" },
  { value: 900, label: "15 دقیقه" },
  { value: 1800, label: "30 دقیقه" },
];

/**
 * کارت Watch Folder — مستقل از draft تنظیمات (نویسندهٔ واحد بک‌اند است).
 */
function WatchSection() {
  const [status, setStatus] = useState<WatchStatus | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [pickedFolder, setPickedFolder] = useState<string | null>(null);
  const [interval, setIntervalSecs] = useState(60);
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [saveMessage, setSaveMessage] = useState<string | null>(null);
  const configLoadedRef = useRef(false);

  // پایش وضعیت — هر 5 ثانیه؛ شکست هرگز صفحه را نمی‌شکند
  useEffect(() => {
    let disposed = false;
    const load = async () => {
      try {
        const next = await api.getWatchFolderStatus();
        if (disposed) return;
        setStatus(next);
        setLoadError(null);
        if (!configLoadedRef.current) {
          configLoadedRef.current = true;
          setPickedFolder(next.folder ?? null);
          setIntervalSecs(next.pollIntervalSecs || 60);
        }
      } catch (e) {
        if (!disposed) setLoadError(String(e));
      }
    };
    void load();
    const timer = window.setInterval(() => void load(), 5000);
    return () => {
      disposed = true;
      window.clearInterval(timer);
    };
  }, []);

  const pickFolder = async () => {
    setSaveError(null);
    setSaveMessage(null);
    const picked = await api.pickFolder();
    if (picked) setPickedFolder(picked);
  };

  const save = async (enabled: boolean) => {
    setSaveError(null);
    setSaveMessage(null);
    if (enabled && !pickedFolder) {
      setSaveError("فعال‌سازی نظارت بدون انتخاب پوشه ممکن نیست.");
      return;
    }
    setSaving(true);
    try {
      const next = await api.setWatchFolderConfig({
        enabled,
        folder: pickedFolder,
        pollIntervalSecs: interval,
      });
      setStatus(next);
      setSaveMessage(enabled ? "نظارت فعال شد." : "نظارت خاموش شد.");
    } catch (e) {
      setSaveError(String(e));
    } finally {
      setSaving(false);
    }
  };

  const watching = status?.active ?? false;
  const enabled = status?.enabled ?? false;
  const configDirty =
    enabled &&
    (pickedFolder !== (status?.folder ?? null) ||
      interval !== (status?.pollIntervalSecs || 60));

  return (
    <Card className="p-5">
      <SectionTitle icon={FolderSync} title="پوشهٔ نظارت (Watch Folder)" />
      <div className="space-y-3">
        <p className="text-xs leading-6 text-ink-3">
          پوشهٔ انتخابی به‌صورت دوره‌ای (فقط سطح بالا) بررسی می‌شود؛ فایل ویدیویی
          جدید پس از پایان کپی به‌طور خودکار به همان pipeline اصلی سپرده می‌شود.
          فایل‌های پردازش‌شدهٔ تاریخچه دوباره ارسال نمی‌شوند و هیچ چیز خودبه‌خود
          دانلود یا بازنویسی نمی‌شود.
        </p>

        <div className="flex flex-wrap items-center gap-3">
          <div className="min-w-0 flex-1">
            <Toggle
              checked={enabled}
              disabled={saving}
              onChange={(v) => void save(v)}
              label="نظارت خودکار"
              hint="فایل ویدیویی جدیدی که کپی‌اش در پوشه تمام شود، خودکار پردازش می‌شود"
            />
          </div>
          <Badge tone={watching ? "success" : "neutral"}>
            {watching ? "در حال نظارت" : "غیرفعال"}
          </Badge>
          {saveMessage && <span className="text-xs text-emerald-300">{saveMessage}</span>}
        </div>

        {configDirty && (
          <div className="flex flex-wrap items-center gap-2">
            <Button variant="primary" loading={saving} onClick={() => void save(true)}>
              اعمال تغییرات
            </Button>
            <span className="text-xs text-amber-300">
              پوشه یا فاصلهٔ بررسی عوض شده — برای اعمال روی نظارت فعال، ذخیره کنید.
            </span>
          </div>
        )}

        <div className="flex flex-wrap items-center gap-2">
          <span className="w-40 shrink-0 text-sm text-ink-2">پوشهٔ نظارت</span>
          <span
            dir="ltr"
            className="min-w-0 flex-1 truncate rounded-lg border border-line bg-surface-2 px-3 py-2 text-start font-mono text-xs text-ink-2"
            title={pickedFolder ?? undefined}
          >
            {pickedFolder ?? "انتخاب نشده"}
          </span>
          <Button onClick={() => void pickFolder()} disabled={saving}>
            <FolderOpen className="size-4" />
            انتخاب پوشه
          </Button>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <span className="w-40 shrink-0 text-sm text-ink-2">فاصلهٔ بررسی</span>
          <select
            value={interval}
            onChange={(e) => setIntervalSecs(Number(e.target.value))}
            disabled={saving}
            className="h-10 min-w-0 flex-1 rounded-lg border border-line bg-surface-2 px-3 text-xs text-ink-1 outline-none focus:border-accent"
          >
            {WATCH_INTERVAL_OPTIONS.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
        </div>

        {(saveError || loadError) && (
          <p className="flex items-start gap-1.5 text-xs leading-5 text-red-300">
            <AlertTriangle className="mt-0.5 size-3.5 shrink-0" />
            {saveError ?? loadError}
          </p>
        )}
        {status?.lastError && (
          <p className="flex items-start gap-1.5 text-xs leading-5 text-amber-300">
            <AlertTriangle className="mt-0.5 size-3.5 shrink-0" />
            {status.lastError}
          </p>
        )}

        {status?.active && (
          <div className="space-y-2 rounded-lg border border-line bg-surface-2/60 px-3 py-2">
            <div className="flex flex-wrap gap-x-6 gap-y-1 text-[11px] leading-5 text-ink-2">
              {status.lastScanMs !== undefined && (
                <span>آخرین بررسی: {formatTimestamp(status.lastScanMs)}</span>
              )}
              <span>ارسال‌شده در این اجرا: {status.submittedCount}</span>
            </div>
            {status.files.length > 0 && (
              <div className="max-h-40 space-y-1 overflow-y-auto">
                {status.files.map((file) => (
                  <div key={file.path} className="flex items-center justify-between gap-2">
                    <span dir="ltr" className="truncate font-mono text-[11px] text-ink-1" title={file.path}>
                      {file.name}
                    </span>
                    <Badge
                      tone={
                        file.state === "submitted"
                          ? "success"
                          : file.state === "ready"
                            ? "info"
                            : file.state === "alreadyProcessed" || file.state === "inaccessible"
                              ? "warn"
                              : "neutral"
                      }
                    >
                      {WATCH_FILE_STATE_LABELS[file.state] ?? file.state}
                    </Badge>
                  </div>
                ))}
              </div>
            )}
          </div>
        )}
      </div>
    </Card>
  );
}

/** کارت کلید یک provider — مستقل از draft تنظیمات؛ keyring-only. */
function ProviderKeySection({
  label,
  placeholder,
  missingText,
  hasKey,
  saveKey,
  removeKey,
}: {
  label: string;
  placeholder: string;
  missingText: string;
  hasKey: () => Promise<boolean>;
  saveKey: (value: string) => Promise<void>;
  removeKey: () => Promise<void>;
}) {
  const [status, setStatus] = useState<"checking" | "stored" | "missing" | "unknown">("checking");
  const [input, setInput] = useState("");
  const [busy, setBusy] = useState<"save" | "delete" | null>(null);
  const [message, setMessage] = useState<{ tone: "success" | "danger"; text: string } | null>(null);

  useEffect(() => {
    let cancelled = false;
    hasKey()
      .then((stored) => { if (!cancelled) setStatus(stored ? "stored" : "missing"); })
      .catch(() => { if (!cancelled) setStatus("unknown"); });
    return () => { cancelled = true; };
  }, [hasKey]);

  const refresh = async () => {
    try {
      const stored = await hasKey();
      setStatus(stored ? "stored" : "missing");
      return stored;
    } catch {
      setStatus("unknown");
      return null;
    }
  };

  const save = async () => {
    const value = input.trim();
    if (!value) {
      setMessage({ tone: "danger", text: "مقدار API key خالی است." });
      return;
    }
    setBusy("save");
    setMessage(null);
    try {
      await saveKey(value);
      setInput("");
      const stored = await refresh();
      setMessage(stored === true
        ? { tone: "success", text: `کلید ${label} در Credential Manager ذخیره شد.` }
        : { tone: "danger", text: "ذخیره انجام شد اما وضعیت نامشخص است." });
    } catch (e) {
      setMessage({ tone: "danger", text: `ذخیره ناموفق بود: ${String(e)}` });
    } finally {
      setBusy(null);
    }
  };

  const remove = async () => {
    setBusy("delete");
    setMessage(null);
    try {
      await removeKey();
      const stored = await refresh();
      setMessage(stored === false
        ? { tone: "success", text: `کلید ${label} حذف شد.` }
        : { tone: "danger", text: "حذف انجام شد اما وضعیت نامشخص است." });
    } catch (e) {
      setMessage({ tone: "danger", text: `حذف ناموفق بود: ${String(e)}` });
    } finally {
      setBusy(null);
    }
  };

  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center gap-3">
        <span className="w-56 shrink-0 text-sm text-ink-2">وضعیت کلید</span>
        <Badge tone={status === "stored" ? "success" : status === "missing" ? "neutral" : "warn"}>
          {status === "checking" && "در حال بررسی…"}
          {status === "stored" && "ذخیره‌شده در Credential Manager"}
          {status === "missing" && missingText}
          {status === "unknown" && "نامشخص — خطا در خواندن وضعیت"}
        </Badge>
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <input
          dir="ltr"
          type="password"
          value={input}
          onChange={(e) => setInput(e.target.value)}
          placeholder={placeholder}
          className="h-10 min-w-56 flex-1 rounded-lg border border-line bg-surface-2 px-3 font-mono text-sm outline-none focus:border-accent"
        />
        <Button variant="primary" loading={busy === "save"} onClick={() => void save()} disabled={busy !== null}>
          ذخیره کلید
        </Button>
        <Button variant="danger" loading={busy === "delete"} onClick={() => void remove()} disabled={busy !== null || status !== "stored"}>
          حذف کلید
        </Button>
      </div>
      {message && (
        <p className={`rounded-lg border px-3 py-2 text-xs leading-5 ${
          message.tone === "success"
            ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-400"
            : "border-red-500/30 bg-red-500/10 text-red-400"
        }`}>
          {message.text}
        </p>
      )}
    </div>
  );
}
