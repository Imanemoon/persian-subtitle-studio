import { useEffect, useMemo, useRef, useState } from "react";
import { ask } from "@tauri-apps/plugin-dialog";
import { AlertTriangle, Bell, Check, ExternalLink, FileText, Film, FolderOpen, FolderSync, FolderX, KeyRound, Layers, Plus, RefreshCw, Save, Settings as SettingsIcon, Trash2, Type, Wrench, X, Zap, Workflow } from "lucide-react";
import { useAppData } from "../hooks/useAppData";
import { useUpdater } from "../hooks/useUpdater";
import { faNum, formatTimestamp } from "../lib/format";
import type { WatchStatus } from "../types/watch";
import { Badge, Button, Card, SectionTitle, Toggle } from "../components/ui";
import { api } from "../lib/api";
import type {
  AutomationMode,
  HardsubSettings,
  NamingPreview,
  ProcessingProfile,
  Settings,
  ToolPathOverrides,
} from "../types";

const TOOL_FIELDS: { key: keyof ToolPathOverrides; label: string; hint: string }[] = [
  { key: "ffmpeg", label: "FFmpeg", hint: "استخراج و بررسی رسانه" },
  { key: "ffprobe", label: "FFprobe", hint: "خواندن مشخصات رسانه" },
  { key: "subsource", label: "SubSource CLI (sub-rs.exe)", hint: "دانلود زیرنویس" },
  { key: "sevenZip", label: "7-Zip", hint: "استخراج ZIP/RAR" },
  { key: "ffsubsync", label: "FFsubsync (ffs.exe)", hint: "همگام‌سازی" },
];

/** فهرست بخش‌های تنظیمات — نوار پرش سریع بالای صفحه */
const SETTINGS_SECTIONS: Array<{ id: string; label: string }> = [
  { id: "sec-general", label: "عمومی" },
  { id: "sec-excluded", label: "پوشه‌های مستثنا" },
  { id: "sec-tools", label: "ابزارها" },
  { id: "sec-keys", label: "کلیدهای API" },
  { id: "sec-processing", label: "پردازش و سینک" },
  { id: "sec-profiles", label: "پروفایل‌ها" },
  { id: "sec-automation", label: "اتوماسیون" },
  { id: "sec-naming", label: "نام‌گذاری" },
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

/** راهنمای پلاسهولدرها — به‌صورت رشتهٔ ثابت تا براکت‌ها در JSX متن تعبیر نشوند */
const PLACEHOLDER_HELP =
  "پلاسهولدرهای مجاز: {name} نام ویدیو — {show} نام نمایشی سریال — {season} فصل " +
  "(دورقمی) — {episode} قسمت (دورقمی) — {parent} نام پوشه. پسوند «.fa.synced.srt» " +
  "همیشه حفظ می‌شود؛ اگر متادیتای یک پلاسهولدر برای ویدیویی نباشد (مثلاً قسمت برای فیلم)، " +
  "خروجی به‌صورت قطعی به نام خود ویدیو برمی‌گردد.";

/** نتیجهٔ بازخوانی وضعیت کلید — همان چیزی که واقعاً دیده شد، نه صرفاً «درخواست موفق بود».
 * خواندنِ موفقِ متناقض هم stored/missing برمی‌گرداند، نه unknown. */
type KeyStatusRefresh = { state: "stored" | "missing" | "unknown"; error: string | null };

export function SettingsPage({
  onDirtyChange,
}: {
  /** گزارش «تغییرات ذخیره‌نشده» به پوسته — تا تغییر صفحه پیش‌نویس را دور نریزد */
  onDirtyChange?: (dirty: boolean) => void;
} = {}) {
  const { settings, reloadSettings, tools, refreshTools, toolsLoading } = useAppData();
  const [draft, setDraft] = useState<Settings | null>(null);
  const [saving, setSaving] = useState(false);
  const [message, setMessage] = useState<{ tone: "success" | "danger"; text: string } | null>(null);
  const [newExcluded, setNewExcluded] = useState("");
  // ---- SubSource API key — کاملاً مستقل از draft و دکمهٔ ذخیرهٔ تنظیمات؛
  // مقدار کلید فقط در این input محلی می‌ماند و هرگز به Settings/draft نمی‌رود.
  // خطای خواندن Credential Manager = «نامشخص»، نه «ذخیره نشده» ----
  const [keyStatus, setKeyStatus] = useState<"checking" | "stored" | "missing" | "unknown">(
    "checking",
  );
  const [keyInput, setKeyInput] = useState("");
  const [keyBusy, setKeyBusy] = useState<"save" | "delete" | null>(null);
  const [keyMessage, setKeyMessage] = useState<{ tone: "success" | "danger"; text: string } | null>(
    null,
  );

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

  const dirty = useMemo(
    () => (draft && settings ? JSON.stringify(draft) !== JSON.stringify(settings) : false),
    [draft, settings],
  );

  useEffect(() => {
    onDirtyChange?.(dirty);
  }, [dirty, onDirtyChange]);

  // ---- همهٔ hookها قبل از هر early return — ترتیب hookها بین renderها ثابت است ----

  // پروفایل‌ها — همهٔ کنش‌ها از مرز backend می‌گذرند (اعتبارسنجی و id آنجا است)
  const [profileBusy, setProfileBusy] = useState<string | null>(null);
  const [profileMessage, setProfileMessage] = useState<{ tone: "success" | "danger"; text: string } | null>(null);
  /** نام برای «ایجاد از مقادیر فعلی» و «تغییر نام» — یک input مشترک ساده */
  const [profileNameInput, setProfileNameInput] = useState("");

  // پیش‌نمایش قالب نام — رندر قطعی از backend، هرگز از فرانت
  const [namingPreview, setNamingPreview] = useState<NamingPreview | null>(null);
  const [namingPreviewError, setNamingPreviewError] = useState<string | null>(null);

  /** پروفایل انتخاب‌شده برای مدیریت — پیش‌فرض همان پروفایل فعال */
  const [selectedProfileId, setSelectedProfileId] = useState<string | null>(null);

  useEffect(() => {
    if (!draft) return;
    let cancelled = false;
    const template = draft.naming.syncedSidecarBase;
    api
      .previewSidecarName({
        template,
        videoName: "Show.S01E05.1080p.mkv",
        show: "Show",
        season: 1,
        episode: 5,
      })
      .then((preview) => {
        if (!cancelled) {
          setNamingPreview(preview);
          setNamingPreviewError(null);
        }
      })
      .catch((e) => {
        if (!cancelled) {
          setNamingPreview(null);
          setNamingPreviewError(String(e));
        }
      });
    return () => {
      cancelled = true;
    };
    // پیش‌نمایش فقط به قالب وابسته است — نمونه ثابت و نماینده است
  }, [draft?.naming.syncedSidecarBase]);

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

  const pickRoot = async () => {
    const picked = await api.pickFolder();
    if (picked) patch({ rootFolder: picked });
  };

  const addExcluded = () => {
    const value = newExcluded.trim();
    if (!value) return;
    if (draft.excludedFolders.some((f) => f.toLowerCase() === value.toLowerCase())) {
      setNewExcluded("");
      return;
    }
    patch({ excludedFolders: [...draft.excludedFolders, value] });
    setNewExcluded("");
  };

  const save = async () => {
    setSaving(true);
    setMessage(null);
    try {
      const saved = await api.saveSettings(draft);
      await reloadSettings();
      setDraft(structuredClone(saved));
      setMessage({ tone: "success", text: "تنظیمات با موفقیت ذخیره شد." });
    } catch (e) {
      setMessage({ tone: "danger", text: `ذخیره ناموفق بود: ${String(e)}` });
    } finally {
      setSaving(false);
    }
  };

  const applyProfileMutation = async (profiles: ProcessingProfile[]) => {
    setProfileBusy("save");
    setProfileMessage(null);
    try {
      const saved = await api.saveProfiles(profiles);
      await reloadSettings();
      setDraft(structuredClone(saved));
      setProfileNameInput("");
      return saved;
    } catch (e) {
      setProfileMessage({ tone: "danger", text: `ذخیرهٔ پروفایل‌ها ناموفق بود: ${String(e)}` });
      return null;
    } finally {
      setProfileBusy(null);
    }
  };

  const activeProfile = draft.profiles.find((p) => p.id === draft.activeProfileId) ?? null;

  const selectedProfile =
    draft.profiles.find((p) => p.id === selectedProfileId) ??
    draft.profiles.find((p) => p.id === draft.activeProfileId) ??
    null;

  /** ایجاد پروفایل از مقادیر مؤثر فعلی — id خالی؛ backend توکن می‌سازد */
  const createProfileFromCurrent = async () => {
    const name = profileNameInput.trim();
    if (!name) {
      setProfileMessage({ tone: "danger", text: "برای پروفایل جدید یک نام بنویسید." });
      return;
    }
    await applyProfileMutation([
      ...draft.profiles,
      {
        id: "",
        name,
        builtIn: false,
        processing: structuredClone(draft.processing),
        automation: structuredClone(draft.automation),
        naming: structuredClone(draft.naming),
        hardsubTypography: structuredClone(draft.hardsubTypography),
      },
    ]);
    setProfileMessage({ tone: "success", text: `پروفایل «${name}» از مقادیر فعلی ساخته شد.` });
  };

  const duplicateActiveProfile = async () => {
    if (!activeProfile) return;
    const name = profileNameInput.trim() || `${activeProfile.name} (کپی)`;
    await applyProfileMutation([
      ...draft.profiles,
      {
        ...structuredClone(activeProfile),
        id: "",
        name,
        builtIn: false,
      },
    ]);
    setProfileMessage({ tone: "success", text: `پروفایل «${name}» ساخته شد.` });
  };

  const renameProfile = async () => {
    if (!draft || !selectedProfile) return;
    const name = profileNameInput.trim();
    if (!name) {
      setProfileMessage({ tone: "danger", text: "برای تغییر نام، نام جدید را بنویسید." });
      return;
    }
    if (selectedProfile.builtIn) {
      setProfileMessage({ tone: "danger", text: "پروفایل پیش‌فرض قابل تغییر نام نیست." });
      return;
    }
    await applyProfileMutation(
      draft.profiles.map((p) => (p.id === selectedProfile.id ? { ...p, name } : p)),
    );
    setProfileMessage({ tone: "success", text: `نام پروفایل به «${name}» تغییر کرد.` });
  };

  const deleteSelectedProfile = async () => {
    if (!draft || !selectedProfile) return;
    if (selectedProfile.builtIn) {
      setProfileMessage({ tone: "danger", text: "پروفایل پیش‌فرض قابل حذف نیست — همیشه یک پیکربندی قابل استفاده باید بماند." });
      return;
    }
    const ok = await ask(
      `پروفایل «${selectedProfile.name}» حذف شود؟\n\nمقادیر مؤثر فعلی تغییر نمی‌کنند؛ فقط ورودی پروفایل حذف می‌شود.`,
      { kind: "warning" },
    );
    if (!ok) return;
    await applyProfileMutation(draft.profiles.filter((p) => p.id !== selectedProfile.id));
    setProfileMessage({ tone: "success", text: "پروفایل حذف شد." });
  };

  /** اعمال پروفایل انتخاب‌شده در dropdown — مقادیر مؤثر را همان‌جا کپی می‌کند */
  const applySelectedProfile = async () => {
    if (!selectedProfile) return;
    setProfileBusy("apply");
    setProfileMessage(null);
    try {
      const saved = await api.applyProfile(selectedProfile.id);
      await reloadSettings();
      setDraft(structuredClone(saved));
      setProfileMessage({
        tone: "success",
        text: `پروفایل «${selectedProfile.name}» روی مقادیر فعلی اعمال شد.`,
      });
    } catch (e) {
      setProfileMessage({ tone: "danger", text: `اعمال پروفایل ناموفق بود: ${String(e)}` });
    } finally {
      setProfileBusy(null);
    }
  };


  // ---- کنش‌های API key — مستقل از save عمومی تنظیمات ----

  /** بازخوانی وضعیت کلید — خروجی همان وضعیت مشاهده‌شده است:
   * «stored»/«missing» پس از خواندن موفق (هرچه بود، حتی اگر با کنش قبلی متناقض باشد)،
   * «unknown» فقط پس از خطای خواندن. بج از همین نتیجه پیروی می‌کند. */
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
      // نتیجهٔ خود ذخیره از بازخوانی وضعیت جدا گزارش می‌شود — حتی خواندنِ
      // موفقِ متناقض، پیام موفقیت بی‌قید نمی‌سازد.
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
      "کلید ذخیره‌شدهٔ SubSource حذف شود؟\n\nبرای دانلود بعدی باید دوباره کلید وارد کنید. خود کلید هرگز نمایش داده نمی‌شود.",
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
        setKeyMessage({ tone: "success", text: "API key از Credential Manager حذف شد." });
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
      {/* نوار پرش سریع — صفحه بلند است؛ بخش‌ها با یک کلیک در دسترس باشند */}
      <div className="sticky top-0 z-20 -mt-2 rounded-xl border border-line/70 bg-surface-1/90 p-1.5 shadow-lg backdrop-blur">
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
            className="rounded-md p-1 transition-colors hover:bg-black/20"
          >
            <X className="size-3.5" />
          </button>
        </div>
      )}

      <Card id="sec-general" className="p-5">
        <SectionTitle icon={SettingsIcon} title="عمومی" />
        <div className="space-y-3">
          <div className="flex flex-wrap items-center gap-2">
            <span className="w-40 shrink-0 text-sm text-ink-2">پوشه ریشه پیش‌فرض</span>
            <span dir="ltr" className="min-w-0 flex-1 truncate rounded-lg border border-line bg-surface-2 px-3 py-2 text-start font-mono text-xs text-ink-2">
              {draft.rootFolder ?? "تعیین نشده"}
            </span>
            <Button onClick={pickRoot}>
              <FolderOpen className="size-4" />
              انتخاب
            </Button>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <span className="w-40 shrink-0 text-sm text-ink-2">پوشه لاگ‌ها</span>
            <input
              dir="ltr"
              value={draft.logsDir ?? ""}
              onChange={(e) => patch({ logsDir: e.target.value || null })}
              placeholder="(پیش‌فرض سیستم — خالی بگذارید)"
              className="h-10 min-w-0 flex-1 rounded-lg border border-line bg-surface-2 px-3 text-start font-mono text-xs outline-none focus:border-accent"
            />
            <Button
              onClick={async () => {
                const picked = await api.pickFolder();
                if (picked) patch({ logsDir: picked });
              }}
              title="انتخاب پوشهٔ لاگ با دیالوگ ویندوز"
            >
              <FolderOpen className="size-4" />
            </Button>
            {draft.logsDir && (
              <Button
                onClick={() => patch({ logsDir: null })}
                title="بازگشت به پیش‌فرض سیستم"
              >
                <Trash2 className="size-4" />
              </Button>
            )}
          </div>
          <p className="text-xs text-ink-3">
            تغییر پوشه لاگ پس از ذخیره و ری‌استارت برنامه اعمال می‌شود.
          </p>
        </div>
      </Card>

      <Card id="sec-excluded" className="p-5">
        <SectionTitle icon={FolderX} title="پوشه‌های مستثنا" />
        <div className="space-y-3">
          <div className="flex flex-wrap gap-2">
            {draft.excludedFolders.map((folder) => (
              <span
                key={folder}
                className="inline-flex items-center gap-2 rounded-lg border border-line bg-surface-2 px-3 py-1.5 text-sm text-ink-1"
              >
                {folder}
                <button
                  onClick={() =>
                    patch({ excludedFolders: draft.excludedFolders.filter((f) => f !== folder) })
                  }
                  className="text-ink-3 hover:text-red-400"
                  title="حذف"
                >
                  <X className="size-3.5" />
                </button>
              </span>
            ))}
            {draft.excludedFolders.length === 0 && (
              <span className="text-xs text-ink-3">هیچ پوشه‌ای مستثنا نشده است.</span>
            )}
          </div>
          <div className="flex gap-2">
            <input
              value={newExcluded}
              onChange={(e) => setNewExcluded(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && addExcluded()}
              placeholder="نام پوشه (مثلاً Extras)…"
              className="h-10 flex-1 rounded-lg border border-line bg-surface-2 px-3 text-sm outline-none focus:border-accent"
            />
            <Button onClick={addExcluded}>
              <Plus className="size-4" />
              افزودن
            </Button>
          </div>
          <p className="text-xs text-ink-3">
            این پوشه‌ها (به‌علاوه پوشه‌های مخفی و پوشه‌های کاری _SubSource_*) هنگام اسکن نادیده گرفته می‌شوند.
          </p>
        </div>
      </Card>

      <Card id="sec-tools" className="p-5">
        <SectionTitle
          icon={Wrench}
          title="ابزارهای خارجی"
          extra={
            <Button
              onClick={refreshTools}
              loading={toolsLoading}
              className="h-8 px-3 text-xs"
            >
              بررسی دوباره
            </Button>
          }
        />
        {/* یک ردیف به‌ازای هر ابزار: وضعیت زنده + مسیر مؤثر + امکان مسیر سفارشی */}
        <div className="space-y-3">
          {TOOL_FIELDS.map(({ key, label, hint }) => {
            const tool = tools.find((t) => t.id === key);
            const status = tool?.status ?? null;
            return (
              <div key={key} className="flex flex-wrap items-center gap-2">
                <div className="w-56 shrink-0">
                  <div className="flex items-center gap-2 text-sm text-ink-1">
                    {label}
                    {status && (
                      <Badge tone={status === "found" ? "success" : status === "missing" ? "warn" : "danger"}>
                        {status === "found" ? "آماده" : status === "missing" ? "پیدا نشد" : "خراب"}
                      </Badge>
                    )}
                  </div>
                  <div className="text-[11px] text-ink-3">{hint}</div>
                  {tool && (
                    <div
                      dir="ltr"
                      className="truncate font-mono text-[10px] text-ink-3"
                      title={[tool.path, tool.version].filter(Boolean).join(" — ") || undefined}
                    >
                      {tool.path ?? tool.detail ?? "—"}
                    </div>
                  )}
                </div>
                <input
                  dir="ltr"
                  value={draft.toolPaths[key] ?? ""}
                  onChange={(e) =>
                    patch({
                      toolPaths: { ...draft.toolPaths, [key]: e.target.value || null },
                    })
                  }
                  placeholder="(تشخیص خودکار)"
                  className="h-10 min-w-0 flex-1 rounded-lg border border-line bg-surface-2 px-3 text-start font-mono text-xs outline-none focus:border-accent"
                />
                <Button
                  onClick={async () => {
                    const picked = await api.pickExecutable();
                    if (picked) patch({ toolPaths: { ...draft.toolPaths, [key]: picked } });
                  }}
                  title="انتخاب فایل اجرایی"
                >
                  <FolderOpen className="size-4" />
                </Button>
                {draft.toolPaths[key] && (
                  <Button
                    onClick={() => patch({ toolPaths: { ...draft.toolPaths, [key]: null } })}
                    title="بازگشت به تشخیص خودکار"
                  >
                    <Trash2 className="size-4" />
                  </Button>
                )}
              </div>
            );
          })}
          <p className="text-xs text-ink-3">
            در شروع اجرا و با دکمهٔ «بررسی دوباره»، سلامت ابزارها آزموده می‌شود (اجرای
            <span dir="ltr" className="mx-1 font-mono">--version/--help</span>).
            فقط در صورت مشکل، مسیر سفارشی بدهید.
          </p>
        </div>
      </Card>

      <Card id="sec-keys" className="p-5">
        <SectionTitle icon={KeyRound} title="کلیدهای API (اختیاری)" />
        <div className="space-y-5">
          <div className="space-y-3">
            <h3 className="text-sm font-semibold text-ink-1">SubSource — منبع اصلی دانلود</h3>
            <div className="flex flex-wrap items-center gap-2">
              <span className="w-40 shrink-0 text-sm text-ink-2">وضعیت کلید</span>
              {keyStatus === "checking" ? (
                <Badge tone="warn">در حال بررسی…</Badge>
              ) : keyStatus === "stored" ? (
                <Badge tone="success">ذخیره‌شده در Credential Manager</Badge>
              ) : keyStatus === "missing" ? (
                <Badge tone="success">تنظیم نشده — دانلود ناشناس فعال است</Badge>
              ) : (
                <Badge tone="danger">نامشخص — خطا در خواندن وضعیت</Badge>
              )}
            </div>
            <p className="text-xs text-ink-3">
              کلید کاملاً اختیاری است — بدون آن هم دانلود زیرنویس به‌صورت ناشناس کار
              می‌کند. اگر وارد کنید با حساب شخصی شما دانلود می‌شود. خود کلید هرگز
              نمایش داده نمی‌شود و در فایل تنظیمات نوشته نمی‌شود.
            </p>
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
                  className="rounded-md p-1 transition-colors hover:bg-black/20"
                >
                  <X className="size-3.5" />
                </button>
              </div>
            )}
          </div>

          <div className="space-y-3 border-t border-line pt-4">
            <h3 className="text-sm font-semibold text-ink-1">OpenSubtitles — منبع جایگزین</h3>
            <p className="text-xs leading-6 text-ink-3">
              کلید API رایگان از{" "}
              <span dir="ltr" className="font-mono text-ink-2">
                opensubtitles.com
              </span>{" "}
              بگیرید — فقط در Credential Manager، هرگز در فایل تنظیمات یا لاگ.
              بدون کلید، جست‌وجوی منبع جایگزین انجام نمی‌شود (SubSource مستقل
              از کلید کار می‌کند).
            </p>
            <OsKeySection />
          </div>
        </div>
      </Card>

      <Card id="sec-processing" className="p-5">
        <SectionTitle icon={Workflow} title="پردازش و سینک" />
        <div className="space-y-3">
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
              <option value="softSub">SoftSub — داخل فایل ویدیو (پیش‌فرض)</option>
              <option value="sidecar">فایل جدا کنار ویدیو (سازگار با تلویزیون‌ها)</option>
            </select>
          </div>
          <p className="text-xs leading-6 text-ink-3">
            در حالت SoftSub، زیرنویس فارسیِ سینک‌شده داخل ویدیو قرار می‌گیرد. حالت فایل جدا، رفتار قبلی برنامه را حفظ می‌کند.
          </p>
          <div className="flex flex-wrap items-center gap-2">
            <span className="w-56 shrink-0 text-sm text-ink-2">تعداد Workerهای هم‌زمان سینک</span>
            <input
              type="number"
              min={1}
              max={16}
              value={draft.processing.syncWorkers}
              onChange={(e) =>
                patch({
                  processing: {
                    ...draft.processing,
                    syncWorkers: Number(e.target.value) || 1,
                  },
                })
              }
              className="h-10 w-24 rounded-lg border border-line bg-surface-2 px-3 text-sm outline-none focus:border-accent"
            />
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <span className="w-56 shrink-0 text-sm text-ink-2">تعداد Segmentهای Multi-Segment Sync</span>
            <input
              type="number"
              min={1}
              max={12}
              value={draft.processing.segmentCount}
              onChange={(e) =>
                patch({
                  processing: {
                    ...draft.processing,
                    segmentCount: Number(e.target.value) || 1,
                  },
                })
              }
              className="h-10 w-24 rounded-lg border border-line bg-surface-2 px-3 text-sm outline-none focus:border-accent"
            />
          </div>
          <Toggle
            checked={draft.processing.multiSegment}
            onChange={(v) => patch({ processing: { ...draft.processing, multiSegment: v } })}
            label="Multi-Segment Sync"
            hint="سینک دقیق‌تر با نمونه‌برداری چندبخشی (پیش‌فرض: فعال)"
          />
          <Toggle
            checked={draft.processing.skipIntroOutro}
            onChange={(v) => patch({ processing: { ...draft.processing, skipIntroOutro: v } })}
            label="رد کردن تیتراژ اول/آخر"
            hint="مطابق تجربه اسکریپت قبلی (پیش‌فرض: فعال)"
          />
          <Toggle
            checked={draft.processing.skipSyncOnLowQuality}
            onChange={(v) =>
              patch({ processing: { ...draft.processing, skipSyncOnLowQuality: v } })
            }
            label="رد کردن سینک در کیفیت پایین تطبیق"
            hint="جلوگیری از خروجی نامطمئن (پیش‌فرض: فعال)"
          />
        </div>
      </Card>

      <Card id="sec-profiles" className="p-5">
        <SectionTitle icon={Layers} title="پروفایل‌های پردازش" />
        <div className="space-y-3">
          <p className="text-xs leading-6 text-ink-3">
            هر پروفایل مجموعهٔ «پردازش و سینک + اتوماسیون + نام‌گذاری خروجی» را نگه
            می‌دارد و با «اعمال» روی مقادیر فعلی کپی می‌شود. تنظیمات سراسری
            (ابزارها، پوشه‌ها، اعلان‌ها، کلید API و…) خارج از پروفایل‌اند.
          </p>
          <div className="flex flex-wrap items-center gap-2">
            <label htmlFor="profile-select" className="w-56 shrink-0 text-sm text-ink-2">
              پروفایل — انتخاب برای مدیریت
            </label>
            <select
              id="profile-select"
              value={selectedProfile?.id ?? ""}
              onChange={(e) => setSelectedProfileId(e.target.value)}
              className="h-10 min-w-52 rounded-lg border border-line bg-surface-2 px-3 text-sm outline-none focus:border-accent"
            >
              {draft.profiles.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name}
                  {p.id === draft.activeProfileId ? " — فعال" : ""}
                  {p.builtIn ? " (ساختی)" : ""}
                </option>
              ))}
            </select>
            <Button
              variant="primary"
              loading={profileBusy === "apply"}
              onClick={applySelectedProfile}
              disabled={profileBusy !== null || !selectedProfile}
            >
              اعمال روی مقادیر فعلی
            </Button>
          </div>
          {activeProfile && (
            <p className="text-xs leading-6 text-ink-3">
              پروفایل فعال:{" "}
              <span className="font-semibold text-ink-1">{activeProfile.name}</span>
              {" "}— ویرایش کارت‌های «پردازش و سینک»، «اتوماسیون» و «نام‌گذاری» مقادیر
              مؤثر را عوض می‌کند و پروفایل را بازنویسی نمی‌کند؛ برای به‌روزرسانی
              پروفایل از مقادیر فعلی، آن را با «ایجاد» یا «تکثیر» دوباره ذخیره کنید.
            </p>
          )}
          <div className="flex flex-wrap items-center gap-2">
            <input
              value={profileNameInput}
              onChange={(e) => setProfileNameInput(e.target.value)}
              placeholder="نام برای پروفایل جدید / نام جدید برای پروفایل انتخاب‌شده"
              className="h-10 min-w-56 flex-1 rounded-lg border border-line bg-surface-2 px-3 text-sm outline-none focus:border-accent"
            />
            <Button
              variant="primary"
              loading={profileBusy === "save"}
              onClick={createProfileFromCurrent}
              disabled={profileBusy !== null}
            >
              ایجاد از مقادیر فعلی
            </Button>
            <Button
              variant="ghost"
              onClick={duplicateActiveProfile}
              disabled={profileBusy !== null || !activeProfile}
            >
              تکثیر فعال
            </Button>
            <Button
              variant="ghost"
              onClick={renameProfile}
              disabled={profileBusy !== null || !selectedProfile || selectedProfile.builtIn}
            >
              تغییر نام
            </Button>
            <Button
              variant="danger"
              onClick={deleteSelectedProfile}
              disabled={
                profileBusy !== null || !selectedProfile || selectedProfile.builtIn
              }
            >
              حذف
            </Button>
          </div>
          {profileMessage && (
            <p
              className={`rounded-lg border px-3 py-2 text-xs leading-5 ${
                profileMessage.tone === "success"
                  ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-400"
                  : "border-red-500/30 bg-red-500/10 text-red-400"
              }`}
            >
              {profileMessage.text}
            </p>
          )}
        </div>
      </Card>

      <Card id="sec-automation" className="p-5">
        <SectionTitle icon={Zap} title="اتوماسیون" />
        <div className="space-y-3">
          <div className="flex flex-wrap items-center gap-3">
            <label htmlFor="automation-mode" className="w-56 shrink-0 text-sm text-ink-2">
              حالت پردازش
            </label>
            <select
              id="automation-mode"
              value={draft.automation.mode}
              onChange={(e) =>
                patch({
                  automation: {
                    ...draft.automation,
                    mode: e.target.value as AutomationMode,
                  },
                })
              }
              className="h-10 min-w-52 rounded-lg border border-line bg-surface-2 px-3 text-sm outline-none focus:border-accent"
            >
              <option value="interactive">تعاملی — هر ابهام پرسیده می‌شود (پیش‌فرض)</option>
              <option value="auto">خودکار — بدون توقف؛ نامطمئن‌ها «نیازمند بررسی»</option>
            </select>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <span className="w-56 shrink-0 text-sm text-ink-2">
              حداکثر تلاش سینک خودکار (هر ویدیو)
            </span>
            <input
              type="number"
              min={1}
              max={4}
              value={draft.automation.maxSyncAttempts}
              onChange={(e) =>
                patch({
                  automation: {
                    ...draft.automation,
                    maxSyncAttempts: Number(e.target.value) || 1,
                  },
                })
              }
              className="h-10 w-24 rounded-lg border border-line bg-surface-2 px-3 text-sm outline-none focus:border-accent"
            />
          </div>
          <p className="text-xs leading-6 text-ink-3">
            در حالت خودکار، انتخاب Track/آرشیو/زیرنویس فقط وقتی با اطمینان کافی انجام
            می‌شود؛ بقیه به «نیازمند بررسی» می‌روند. کنترل کیفیت سینک در هر دو حالت
            فعال است و گزارش هر اجرا در داده‌های برنامه ذخیره می‌شود.
          </p>
        </div>
      </Card>

      <Card id="sec-naming" className="p-5">
        <SectionTitle icon={FileText} title="نام‌گذاری خروجی" />
        <div className="space-y-3">
          <div className="flex flex-wrap items-center gap-3">
            <label htmlFor="naming-template" className="w-56 shrink-0 text-sm text-ink-2">
              قالب پایهٔ نام خروجی سینک‌شده
            </label>
            <input
              id="naming-template"
              dir="ltr"
              value={draft.naming.syncedSidecarBase}
              onChange={(e) =>
                patch({
                  naming: { ...draft.naming, syncedSidecarBase: e.target.value },
                })
              }
              className="h-10 min-w-64 flex-1 rounded-lg border border-line bg-surface-2 px-3 font-mono text-sm outline-none focus:border-accent"
            />
            <Button
              variant="ghost"
              onClick={() =>
                patch({
                  naming: { ...draft.naming, syncedSidecarBase: "{name}" },
                })
              }
            >
              بازگشت به پیش‌فرض
            </Button>
          </div>
          <p className="text-xs leading-6 text-ink-3">{PLACEHOLDER_HELP}</p>
          {namingPreviewError ? (
            <p className="rounded-lg border border-red-500/30 bg-red-500/10 px-3 py-2 text-xs leading-5 text-red-400">
              {namingPreviewError}
            </p>
          ) : namingPreview ? (
            <div className="rounded-lg border border-line bg-surface-2 px-3 py-2 text-xs">
              <span className="text-ink-3">
                پیش‌نمایش برای نمونهٔ نماینده (Show.S01E05.1080p.mkv):
              </span>{" "}
              <span dir="ltr" className="font-mono text-ink-1">
                {namingPreview.fileName}
              </span>
              {namingPreview.fellBack && (
                <span className="text-amber-400">
                  {" "}— متادیتای نمونه برای این قالب کافی نبود؛ fallback پیش‌فرض
                </span>
              )}
            </div>
          ) : null}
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
            وقتی یک تسک طولانی تمام می‌شود (سینک، هاردساب، افزودن زیرنویس چسبیده)
            یک اعلان سیستمی ویندوز می‌آید — حتی وقتی پنجره مینیمایز است.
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
            hint="اعلان پس از پایان یا توقف pipeline"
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
            پایان سینک، از پنجرهٔ نتیجه اجرا می‌شود. خروجی همیشه فایل جدید کنار
            ویدیو است (<span dir="ltr" className="font-mono">&lt;نام&gt;.fa.hardsubbed</span>) و
            فایل اصلی دست‌نخورده می‌ماند.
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
              <option value="auto">خودکار — بهترین GPU موجود، در نبود آن CPU</option>
              <option value="nvidia">فقط NVIDIA NVENC</option>
              <option value="intel">فقط Intel QSV</option>
              <option value="amd">فقط AMD AMF</option>
              <option value="cpu">همیشه CPU</option>
            </select>
          </div>
          <div className="flex flex-wrap items-center gap-3">
            <label htmlFor="hardsub-quality" className="w-56 shrink-0 text-sm text-ink-2">
              کیفیت انکود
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
          <div className="flex flex-wrap items-center gap-2">
            <span className="w-56 shrink-0 text-sm text-ink-2">تعداد Workerهای هم‌زمان هاردساب</span>
            <input
              type="number"
              min={1}
              max={4}
              value={draft.hardsub.workers}
              onChange={(e) =>
                patch({
                  hardsub: {
                    ...draft.hardsub,
                    workers: Number(e.target.value) || 1,
                  },
                })
              }
              className="h-10 w-24 rounded-lg border border-line bg-surface-2 px-3 text-sm outline-none focus:border-accent"
            />
          </div>
          <p className="text-xs leading-6 text-ink-3">
            انکودر GPU چند برابر CPU سرعت دارد؛ در حالت خودکار با یک انکود آزمایشی
            کوتاه بهترین گزینه انتخاب و در دیالوگ هاردساب نمایش داده می‌شود.
          </p>
        </div>
      </Card>

      <Card id="sec-typography" className="p-5">
        <SectionTitle icon={Type} title="تایپوگرافی هاردساب" />
        <div className="space-y-3">
          <Toggle
            checked={draft.hardsubTypography.enabled}
            onChange={(v) =>
              patch({ hardsubTypography: { ...draft.hardsubTypography, enabled: v } })
            }
            label="فونت و رنگ سفارشی برای زیرنویس حک‌شده"
            hint="خاموش = پیش‌فرض libass (رفتار فعلی) — روشن = force_style با مقادیر زیر"
          />
          {draft.hardsubTypography.enabled && (
            <>
              <div className="flex flex-wrap items-center gap-2">
                <span className="w-56 shrink-0 text-sm text-ink-2">نام خانوادهٔ فونت</span>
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
                  {draft.hardsubTypography.fontPath ?? "— بدون فایل: جستجو از فونت‌های نصب سیستم"}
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
                <Button
                  variant="danger"
                  className="h-10 px-3"
                  onClick={() =>
                    patch({ hardsubTypography: { ...draft.hardsubTypography, fontPath: null } })
                  }
                >
                  <Trash2 className="size-4" />
                </Button>
              </div>
              <p className="text-xs leading-6 text-ink-3">
                با انتخاب فایل فونت، مسیر پوشهٔ آن به ffmpeg داده می‌شود و نتیجهٔ
                فونت قطعی است. بدون فایل، libass از فونت‌های نصب سیستم جستجو
                می‌کند و اگر خانواده پیدا نشود بی‌صدا به فونت پیش‌فرض برمی‌گردد
                (از خروجی ffmpeg قابل‌تشخیص نیست) — برای نتیجهٔ قطعی، فایل فونت
                را انتخاب کنید.
              </p>
              <div className="flex flex-wrap items-center gap-2">
                <span className="w-56 shrink-0 text-sm text-ink-2">اندازهٔ فونت (۱۰–۹۶)</span>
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
                <span className="w-40 shrink-0 text-sm text-ink-2">حاشیهٔ عمودی (۰–۴۰۰)</span>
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
                <span className="w-56 shrink-0 text-sm text-ink-2">ضخامت خط دور (۰–۱۰)</span>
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
                <span className="w-40 shrink-0 text-sm text-ink-2">سایه (۰–۱۰)</span>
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
              <p className="text-xs leading-6 text-ink-3">
                رنگ‌ها با فرمت ASS یعنی <span dir="ltr" className="font-mono">&amp;H[AA]BBGGRR</span>{" "}
                (hex، ترتیب آبی-سبز-قرمز؛ مثلاً سفید = <span dir="ltr" className="font-mono">&amp;H00FFFFFF</span>).
                RTL و اتصال حروف فارسی توسط libass داخل ffmpeg انجام می‌شود — هیچ
                معکوس‌سازی دستی متنی وجود ندارد. این بخش در «ایجاد پروفایل از
                مقادیر فعلی» هم همراه سایر مقادیر ذخیره می‌شود.
              </p>
            </>
          )}
        </div>
      </Card>
    </div>
  );
}

/** فیلد رنگ تایپوگرافی — رنگ‌انتخابگر تصویری + ورودی متنی فرمت ASS؛
 * مقدار مرجع همان ورودی متنی است و انتخابگر فقط مقدار معتبر می‌نویسد. */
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
      <span className="w-56 shrink-0 text-sm text-ink-2">
        {label} <span className="text-ink-3">(فرمت ASS)</span>
      </span>
      <input
        type="color"
        value={swatch}
        onChange={(e) => onChange(hexToAssColor(e.target.value))}
        aria-label={label}
        title={`انتخاب ${label} با رنگ‌انتخابگر`}
        className="h-10 w-12 shrink-0 cursor-pointer rounded-lg border border-line bg-surface-2 p-1"
      />
      <input
        dir="ltr"
        value={value}
        onChange={(e) => onChange(e.target.value.trim())}
        className="h-10 w-36 rounded-lg border border-line bg-surface-2 px-3 font-mono text-sm outline-none focus:border-accent"
      />
    </>
  );
}

/** کارت بررسی به‌روزرسانی — وضعیت‌ها از useUpdater؛ بررسی دستی همیشه شبکه. */
function UpdateSection() {
  const { state, checking, actionError, manualCheck, openReleasePage } = useUpdater();
  return (
    <Card className="p-5">
      <SectionTitle icon={RefreshCw} title="بروزرسانی برنامه" />
      <div className="space-y-3">
        <p className="text-xs leading-6 text-ink-3">
          فقط اطلاع‌رسانی است — برنامه هیچ چیزی را خودش دانلود یا نصب نمی‌کند.
          بررسی خودکار حداکثر یک‌بار در روز انجام می‌شود و شکست آن هیچ چیز را
          مختل نمی‌کند.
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
            به‌روز است — جدیدترین نسخهٔ stable نصب است.
          </p>
        )}
        {state?.status === "noReleases" && (
          <p className="text-xs text-ink-2">هنوز هیچ نسخهٔ stable ای منتشر نشده است.</p>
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
          {state?.status === "updateAvailable" && state.releasePageUrl && (
            <Button variant="primary" onClick={() => void openReleasePage()}>
              <ExternalLink className="size-3.5" />
              صفحهٔ دانلود
            </Button>
          )}
        </div>
      </div>
    </Card>
  );
}

/** برچسب فارسی وضعیت هر فایل ردیابی‌شده — قرینهٔ WatchedFileState بک‌اند */
const WATCH_FILE_STATE_LABELS: Record<string, string> = {
  waiting: "در انتظار پایداری",
  ready: "آمادهٔ ارسال",
  submitted: "ارسال‌شده",
  alreadyProcessed: "قبلاً پردازش‌شده",
  inaccessible: "در دسترس نیست",
};

const WATCH_INTERVAL_OPTIONS = [
  { value: 15, label: "۱۵ ثانیه" },
  { value: 30, label: "۳۰ ثانیه" },
  { value: 60, label: "۱ دقیقه" },
  { value: 300, label: "۵ دقیقه" },
  { value: 900, label: "۱۵ دقیقه" },
  { value: 1800, label: "۳۰ دقیقه" },
];

/**
 * کارت Watch Folder — مستقل از draft تنظیمات (نویسندهٔ واحد بک‌اند است).
 * نظارت فقط با انتخاب صریح کاربر فعال می‌شود؛ وضعیت هر ۵ ثانیه از بک‌اند
 * می‌آید: فعال/غیرفعال، آخرین scan، خطا و فایل‌های ردیابی‌شده با وضعیت.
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

  // پایش وضعیت — هر ۵ ثانیه؛ شکست هرگز صفحه را نمی‌شکند
  useEffect(() => {
    let disposed = false;
    const load = async () => {
      try {
        const next = await api.getWatchFolderStatus();
        if (disposed) return;
        setStatus(next);
        setLoadError(null);
        // پیکربندی فقط یک‌بار از بک‌اند seed می‌شود؛ انتخاب کاربر بازنویسی نمی‌شود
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
      setSaveMessage(
        enabled ? "نظارت فعال شد." : "نظارت خاموش شد.",
      );
    } catch (e) {
      setSaveError(String(e));
    } finally {
      setSaving(false);
    }
  };

  const watching = status?.active ?? false;
  const enabled = status?.enabled ?? false;
  // پیکربندی ویرایش‌شده در حالی که نظارت روشن است — تا بی‌سروصدا اعمال نشود،
  // دکمهٔ «اعمال تغییرات» ظاهر می‌شود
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
              <span>ارسال‌شده در این اجرا: {faNum(status.submittedCount)}</span>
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

/** کارت کلید OpenSubtitles — مستقل از draft تنظیمات؛ keyring-only. */
function OsKeySection() {
  const [status, setStatus] = useState<"checking" | "stored" | "missing" | "unknown">("checking");
  const [input, setInput] = useState("");
  const [busy, setBusy] = useState<"save" | "delete" | null>(null);
  const [message, setMessage] = useState<{ tone: "success" | "danger"; text: string } | null>(null);

  useEffect(() => {
    let cancelled = false;
    api
      .hasOpenSubtitlesApiKey()
      .then((stored) => { if (!cancelled) setStatus(stored ? "stored" : "missing"); })
      .catch(() => { if (!cancelled) setStatus("unknown"); });
    return () => { cancelled = true; };
  }, []);

  const refresh = async () => {
    try {
      const stored = await api.hasOpenSubtitlesApiKey();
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
      await api.setOpenSubtitlesApiKey(value);
      setInput("");
      const stored = await refresh();
      setMessage(stored === true
        ? { tone: "success", text: "کلید OpenSubtitles در Credential Manager ذخیره شد." }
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
      await api.deleteOpenSubtitlesApiKey();
      const stored = await refresh();
      setMessage(stored === false
        ? { tone: "success", text: "کلید OpenSubtitles حذف شد." }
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
          {status === "missing" && "تنظیم نشده — جست‌وجوی منبع جایگزین غیرفعال"}
          {status === "unknown" && "نامشخص — خطا در خواندن وضعیت"}
        </Badge>
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <input
          dir="ltr"
          type="password"
          value={input}
          onChange={(e) => setInput(e.target.value)}
          placeholder="OpenSubtitles API key"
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
