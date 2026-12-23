//! تنظیمات برنامه — ذخیره‌سازی JSON در پوشه config دائمی.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct ToolPathOverrides {
    pub ffmpeg: Option<String>,
    pub ffprobe: Option<String>,
    pub subsource: Option<String>,
    pub seven_zip: Option<String>,
    pub ffsubsync: Option<String>,
    /// Tesseract CLI bundled with the installer — used only by HardSub
    /// detection. Kept internal; there is no settings UI for it.
    pub tesseract: Option<String>,
}

/// مقصد نهایی زیرنویس سینک‌شده.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum SubtitleOutputMode {
    /// زیرنویس درون فایل ویدیو remux می‌شود و به‌صورت SoftSub در دسترس است.
    #[default]
    SoftSub,
    /// رفتار قدیمی: خروجی زیرنویس کنار فایل ویدیو ذخیره می‌شود.
    Sidecar,
}

/// شیوهٔ سادهٔ پردازش که در صفحهٔ خانه انتخاب می‌شود.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum ProcessingPreset {
    /// منابع محلی، بدون جست‌وجو یا دریافت آنلاین.
    LocalOnly,
    /// سیاست خودکار امن با منابع محلی و آنلاین.
    #[default]
    Recommended,
    /// نردبان کاملِ روش‌های موجود همگام‌سازی.
    Complete,
}

impl ProcessingPreset {
    pub const fn allows_online_sources(self) -> bool {
        !matches!(self, Self::LocalOnly)
    }

    pub const fn max_sync_strategies(self) -> usize {
        match self {
            Self::Complete => 3,
            Self::LocalOnly | Self::Recommended => 2,
        }
    }

    pub const fn uses_all_sync_strategies(self) -> bool {
        matches!(self, Self::Complete)
    }
}

/// مقادیر پیش‌فرض پردازش مطابق تجربه اسکریپت PowerShell قبلی.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct ProcessingSettings {
    pub sync_workers: u32,
    pub multi_segment: bool,
    pub segment_count: u32,
    pub skip_intro_outro: bool,
    pub skip_sync_on_low_quality: bool,
    /// محل خروجی زیرنویس؛ SoftSub حالت پیش‌فرض نسخه‌های جدید است.
    pub subtitle_output_mode: SubtitleOutputMode,
}

/// انکودر ویدیو برای هاردساب — Auto بهترین گزینهٔ GPU اثبات‌شده را انتخاب می‌کند.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum HardsubEncoder {
    /// تشخیص خودکار: NVENC → QSV → AMF با انکود آزمایشی، fallback به CPU
    #[default]
    Auto,
    /// فقط NVIDIA NVENC
    Nvidia,
    /// فقط Intel QSV
    Intel,
    /// فقط AMD AMF
    Amd,
    /// همیشه libx264 نرم‌افزاری
    Cpu,
}

/// سطح کیفیت هاردساب — بین سرعت و حجم/کیفیت تصویر.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum HardsubQuality {
    /// سریع‌ترین preset با کیفیت قابل‌قبول (پیش‌فرض — هاردساب باید سریع باشد)
    #[default]
    Fast,
    /// تعادل سرعت/کیفیت
    Balanced,
    /// بالاترین کیفیت، کندتر
    High,
}

/// تنظیمات هاردساب — انکودر، کیفیت و تعداد worker موازی.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct HardsubSettings {
    pub encoder: HardsubEncoder,
    pub quality: HardsubQuality,
    /// تعداد انکود هم‌زمان (clamp 1..=4)
    pub workers: u32,
    /// اجبار تشخیص کامل هاردساب: میان‌برهای نام فایل و تصمیم گروهی نادیده
    /// گرفته می‌شوند و مسیر عادی تشخیص/پردازش اجرا می‌شود.
    pub force_hardsub: bool,
}

impl Default for HardsubSettings {
    fn default() -> Self {
        Self {
            encoder: HardsubEncoder::Auto,
            quality: HardsubQuality::Fast,
            workers: 2,
            force_hardsub: false,
        }
    }
}

/// تایپوگرافی هاردساب — فونت/اندازه/رنگ/حاشیه برای فیلتر `subtitles` libass.
///
/// - `enabled = false` (پیش‌فرض): دقیقاً رفتار فعلی — `subtitles=sub.srt`
///   بدون هیچ force_style؛ رندر به پیش‌فرض libass واگذار می‌شود.
/// - `enabled = true`: force_style از مقادیر زیر ساخته می‌شود؛ رنگ‌ها با
///   فرمت ASS `&H[AA]BBGGRR` (hex، ترتیب BGR) — اعتبارسنجی در مرز backend.
/// - RTL/shaping خودِ libass (HarfBuzz+FriBidi داخل ffmpeg) انجام می‌دهد —
///   هیچ معکوس‌سازی دستی متنی وجود ندارد؛ متن خام پاس می‌شود.
/// - `font_path` اختیاری: با ست‌کردن فایل فونت (ttf/otf/ttc)، `fontsdir`
///   فیلتر به پدر همان فایل اشاره می‌کند → نتیجهٔ قطعی؛ بدون آن libass از
///   فونت‌های نصب سیستم جستجو می‌کند و اگر نبود پیش‌فرض رندر می‌شود
///   (از خروجی ffmpeg قابل‌تشخیص نیست — صادقانه مستند شده).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct HardsubTypography {
    pub enabled: bool,
    /// نام خانوادهٔ فونت (مثلاً Vazirmatn) — خالی = خانوادهٔ پیش‌فرض libass
    pub font_name: String,
    /// مسیر فایل فونت — fontsdir از پدرش ساخته می‌شود؛ خالی = جستجوی سیستم
    pub font_path: Option<String>,
    pub font_size: u32,
    /// رنگ اصلی متن — &H[AA]BBGGRR
    pub primary_color: String,
    /// رنگ خط دور — &H[AA]BBGGRR
    pub outline_color: String,
    pub outline: u32,
    pub shadow: u32,
    /// فاصلهٔ عمودی از پایین تصویر (px)
    pub margin_v: u32,
}

impl Default for HardsubTypography {
    fn default() -> Self {
        Self {
            enabled: false,
            font_name: String::new(),
            font_path: None,
            font_size: 28,
            primary_color: "&H00FFFFFF".into(),
            outline_color: "&H00000000".into(),
            outline: 2,
            shadow: 0,
            margin_v: 30,
        }
    }
}

impl HardsubTypography {
    /// clamp محدودهٔ عددها + پاک‌سازی فونت‌پث — بارگذاری/پیش‌فرض.
    /// خطاهای معنایی (رنگ بدشکل/کاراکتر ممنوع فونت) در save با
    /// `validate_hardsub_typography` صریحاً رد می‌شوند.
    pub(crate) fn sanitized_in_place(&mut self) {
        if !self.enabled {
            return; // خاموش = بی‌اثر؛ مقادیر حفظ می‌شوند برای بازگشت
        }
        self.font_size = self.font_size.clamp(10, 96);
        self.outline = self.outline.clamp(0, 10);
        self.shadow = self.shadow.clamp(0, 10);
        self.margin_v = self.margin_v.clamp(0, 400);
        self.font_name = self.font_name.trim().to_string();
        self.font_path = self
            .font_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if !crate::hardsub::typography::is_valid_color(&self.primary_color) {
            self.primary_color = "&H00FFFFFF".into();
        }
        if !crate::hardsub::typography::is_valid_color(&self.outline_color) {
            self.outline_color = "&H00000000".into();
        }
    }
}

/// اعتبارسنجی سخت تایپوگرافی در مرز ذخیره‌سازی — خطاها به کاربر برمی‌گردند.
pub fn validate_hardsub_typography(t: &HardsubTypography) -> Result<(), String> {
    if !t.enabled {
        return Ok(());
    }
    if t.font_name.chars().count() > 64 {
        return Err("نام فونت بیش از حد طولانی است (حداکثر ۶۴ کاراکتر).".into());
    }
    for c in t.font_name.chars() {
        if matches!(
            c,
            '\'' | '"' | ',' | ':' | ';' | '\\' | '/' | '%' | '`' | '=' | '\0' | '\n' | '\r'
        ) || c.is_control()
        {
            return Err(format!(
                "کاراکتر «{c}» در نام فونت مجاز نیست — فیلتر FFmpeg از آن خراب می‌شود."
            ));
        }
    }
    if let Some(path) = &t.font_path {
        let p = std::path::Path::new(path);
        if !p.is_file() {
            return Err(format!(
                "فایل فونت «{path}» پیدا نشد — مسیر را دوباره انتخاب کنید."
            ));
        }
        let ext = p
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if !matches!(ext.as_str(), "ttf" | "otf" | "ttc") {
            return Err(format!(
                "پسوند فایل فونت باید ttf/otf/ttc باشد (فعلی: {ext})."
            ));
        }
    }
    if !crate::hardsub::typography::is_valid_color(&t.primary_color) {
        return Err(format!(
            "رنگ متن بدشکل است: «{}» — فرمت صحیح &HAA_BBGGRR مثل &H00FFFFFF است (hex، ترتیب BGR).",
            t.primary_color
        ));
    }
    if !crate::hardsub::typography::is_valid_color(&t.outline_color) {
        return Err(format!(
            "رنگ خط دور بدشکل است: «{}» — فرمت صحیح &HAA_BBGGRR مثل &H00000000 است.",
            t.outline_color
        ));
    }
    Ok(())
}

/// ظاهر زیرنویس فارسی — برای ساخت ASS جانبی/استایل‌دار و SoftSub سازگار.
///
/// رنگ‌ها به‌صورت `#RRGGBB` ذخیره می‌شوند و هنگام ساخت ASS به فرمت
/// `&HAABBGGRR` تبدیل می‌گردند. مقادیر نامعتبر در بارگذاری با پیش‌فرض
/// جایگزین می‌شوند تا تنظیمات قدیمی/دستکاری‌شده هرگز رندر را خراب نکنند.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct SubtitleAppearance {
    /// نام خانوادهٔ فونت — از فونت‌های نصب‌شدهٔ ویندوز یا فونت دلخواه ذخیره‌شده
    pub font_name: String,
    /// اندازهٔ فونت در مختصات ASS (PlayRes 1920×1080)
    pub font_size: u32,
    /// رنگ متن `#RRGGBB`
    pub primary_color: String,
    /// رنگ خط دور `#RRGGBB`
    pub outline_color: String,
    pub outline: u32,
    pub shadow: u32,
    /// رنگ پس‌زمینهٔ کادر متن `#RRGGBB`
    pub background_color: String,
    /// پوشش پس‌زمینه 0..=100 (100 = کاملاً مات، 0 = بدون کادر)
    pub background_opacity: u32,
    /// جایگاه ASS (numpad 1..9؛ پیش‌فرض 2 = پایین‌وسط)
    pub alignment: u32,
    /// فاصلهٔ عمودی از پایین/بالا در مختصات ASS
    pub margin_v: u32,
}

pub const DEFAULT_SUBTITLE_APPEARANCE_FONT: &str = "Tahoma";

impl Default for SubtitleAppearance {
    fn default() -> Self {
        Self {
            font_name: DEFAULT_SUBTITLE_APPEARANCE_FONT.into(),
            font_size: 56,
            primary_color: "#FFFFFF".into(),
            outline_color: "#000000".into(),
            outline: 3,
            shadow: 0,
            background_color: "#000000".into(),
            background_opacity: 65,
            alignment: 2,
            margin_v: 56,
        }
    }
}

/// رنگ hex شش‌رقمی `#RRGGBB` را به شکل نرمال بزرگ برمی‌گرداند.
pub fn normalize_hex_color(value: &str) -> Option<String> {
    let hex = value.trim().strip_prefix('#')?;
    if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(format!("#{}", hex.to_ascii_uppercase()))
    } else {
        None
    }
}

fn valid_appearance_font_name(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 64 {
        return false;
    }
    !trimmed.chars().any(|c| {
        matches!(
            c,
            '\'' | '"' | ',' | ':' | ';' | '\\' | '/' | '%' | '`' | '=' | '\0' | '\n' | '\r'
        ) || c.is_control()
    })
}

impl SubtitleAppearance {
    /// پاک‌سازی امن برای بارگذاری/ذخیره — خطاهای نامعتبر بی‌صدا به پیش‌فرض
    /// بازمی‌گردند (نه خرابکاری در رندر یا حذف تنظیمات دیگر).
    pub(crate) fn sanitized_in_place(&mut self) {
        let defaults = Self::default();
        self.font_name = self.font_name.trim().to_string();
        if !valid_appearance_font_name(&self.font_name) {
            self.font_name = defaults.font_name;
        }
        self.primary_color =
            normalize_hex_color(&self.primary_color).unwrap_or(defaults.primary_color);
        self.outline_color =
            normalize_hex_color(&self.outline_color).unwrap_or(defaults.outline_color);
        self.background_color =
            normalize_hex_color(&self.background_color).unwrap_or(defaults.background_color);
        self.font_size = self.font_size.clamp(16, 160);
        self.outline = self.outline.clamp(0, 10);
        self.shadow = self.shadow.clamp(0, 10);
        self.background_opacity = self.background_opacity.min(100);
        self.alignment = self.alignment.clamp(1, 9);
        self.margin_v = self.margin_v.min(400);
    }
}

/// اعتبارسنجی سخت ظاهر زیرنویس در مرز ذخیره — خطاها به کاربر برمی‌گردند.
pub fn validate_subtitle_appearance(a: &SubtitleAppearance) -> Result<(), String> {
    if !valid_appearance_font_name(&a.font_name) {
        return Err(
            "نام فونت زیرنویس خالی یا نامعتبر است (حداکثر ۶۴ کاراکتر؛ بدون کاراکترهای کنترلی یا , : ; / \\).".into(),
        );
    }
    if normalize_hex_color(&a.primary_color).is_none() {
        return Err(format!(
            "رنگ متن زیرنویس نامعتبر است: «{}» — فرمت صحیح #RRGGBB است.",
            a.primary_color
        ));
    }
    if normalize_hex_color(&a.outline_color).is_none() {
        return Err(format!(
            "رنگ خط دور زیرنویس نامعتبر است: «{}» — فرمت صحیح #RRGGBB است.",
            a.outline_color
        ));
    }
    if normalize_hex_color(&a.background_color).is_none() {
        return Err(format!(
            "رنگ پس‌زمینهٔ زیرنویس نامعتبر است: «{}» — فرمت صحیح #RRGGBB است.",
            a.background_color
        ));
    }
    if !(16..=160).contains(&a.font_size) {
        return Err("اندازهٔ فونت زیرنویس باید بین 16 تا 160 باشد.".into());
    }
    if a.outline > 10 || a.shadow > 10 {
        return Err("ضخامت خط دور/سایه باید بین 0 تا 10 باشد.".into());
    }
    if a.background_opacity > 100 {
        return Err("پوشش پس‌زمینه باید بین 0 تا 100 باشد.".into());
    }
    if !(1..=9).contains(&a.alignment) {
        return Err("جایگاه زیرنویس باید بین 1 تا 9 باشد.".into());
    }
    if a.margin_v > 400 {
        return Err("فاصلهٔ عمودی زیرنویس باید بین 0 تا 400 باشد.".into());
    }
    Ok(())
}

/// تنظیمات اعلان‌های سیستمی پایان تسک‌های طولانی.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct NotificationSettings {
    /// کلید اصلی — خاموش بودنش همهٔ اعلان‌ها را ساکت می‌کند
    pub enabled: bool,
    pub pipeline_done: bool,
    pub hardsub_done: bool,
    pub softsub_done: bool,
}

impl Default for NotificationSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            pipeline_done: true,
            hardsub_done: true,
            softsub_done: true,
        }
    }
}

/// تنظیمات SubSource API و دانلود
///
/// API key عمداً در این ساختار قرار ندارد؛ فقط در Credential Manager سیستم
/// ذخیره می‌شود تا هرگز داخل settings.json نوشته نشود.
///
/// تنظیمات پروکسی برداشته شده‌اند؛ SubSource از اتصال شبکه‌ای سیستم‌عامل
/// استفاده می‌کند. کاربران می‌توانند از VPN خارجی برای تغییر مسیر شبکه استفاده کنند.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct SubSourceSettings {
    /// حذف تبلیغات از زیرنویس‌های فارسی
    pub clean_ads: bool,

    /// رد کردن فایل‌هایی که زیرنویس دارند
    pub skip_existing: bool,
}

impl Default for SubSourceSettings {
    fn default() -> Self {
        Self {
            clean_ads: true,
            skip_existing: true,
        }
    }
}

impl Default for ProcessingSettings {
    fn default() -> Self {
        Self {
            sync_workers: 2,
            multi_segment: true,
            segment_count: 6,
            skip_intro_outro: true,
            skip_sync_on_low_quality: true,
            subtitle_output_mode: SubtitleOutputMode::SoftSub,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum ExistingFileBehavior {
    /// فایل‌های موجود هرگز بدون اجازه کاربر بازنویسی نمی‌شوند.
    #[default]
    NeverOverwrite,
}

/// تنظیمات برنامه — فقط کنترل‌های واقعاً کاربر-محور.
///
/// فلسفهٔ محصول: برنامه خودش تصمیم‌های امن را می‌گیرد (سیاست پردازش خودکارِ
/// یکتا در `pipeline/policy.rs`) و پیش‌نیازها/مسیرها/نام‌گذاری خروجی را
/// داخلی مدیریت می‌کند؛ کاربر نباید جزئیات پیاده‌سازی را پیکربندی کند.
///
/// سازگاری قدیمی: فیلدهای حذف‌شدهٔ settings.json قدیمی (rootFolder،
/// excludedFolders، automation، naming، profiles، activeProfileId، logsDir)
/// توسط serde نادیده گرفته می‌شوند — مقدار مؤثر آن‌ها یا در فیلدهای باقی‌مانده
/// بود (مثل تایپوگرافی/پردازشِ پروفایل فعال) یا عمداً به رفتار ثابت جدید
/// مهاجرت می‌کند (نام‌گذاری = هم‌نام ویدیو؛ سیاست = پردازش خودکار).
/// هیچ داده‌ای خراب نمی‌شود؛ کلیدهای API در Credential Manager دست‌نخورده‌اند.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// شیوهٔ پردازش — افزودنی با پیش‌فرض پیشنهادی برای نصب تازه و قدیمی.
    #[serde(default)]
    pub processing_preset: ProcessingPreset,
    /// مسیر override ابزارها — سطح داخلی؛ نصب/تعمیر پیش‌نیازها اینجا ثبت
    /// می‌کنند و رابط کاربری مدیریت مسیر ندارد.
    pub tool_paths: ToolPathOverrides,
    pub processing: ProcessingSettings,
    /// تنظیمات هاردساب (burn-in) — پس از سینک، اختیاری توسط کاربر اجرا می‌شود.
    pub hardsub: HardsubSettings,
    /// اعلان‌های سیستمی پایان تسک‌های طولانی
    pub notifications: NotificationSettings,
    pub subsource: SubSourceSettings,
    pub existing_file_behavior: ExistingFileBehavior,
    /// تایپوگرافی هاردساب — مقادیر مؤثر خروجی سخت‌زیرنویس.
    pub hardsub_typography: HardsubTypography,
    /// ظاهر پیش‌فرض زیرنویس فارسی برای خروجی‌های ASS/SoftSub استایل‌دار.
    /// افزودنی با serde(default) — settings.jsonهای قدیمی بدون تغییر بارگذاری می‌شوند.
    pub subtitle_appearance: SubtitleAppearance,
    /// معاونت راه‌اندازی (نصب خودکار پیش‌نیازها) یک‌بار دیده شده/پشت زده شده است —
    /// پس از true شدن، صفحهٔ setup دوباره اجباری نمی‌شود.
    #[serde(default)]
    pub setup_completed: bool,
    /// وضعیت آخرین بررسی به‌روزرسانی (فاز ۷) — فقط نتیجهٔ **موفق** persisted
    /// می‌شود؛ شکست هرگز ذخیره نمی‌شود تا بررسی بعدی دوباره تلاش کند.
    /// بخش افزودنی با serde(default) — سازگار با settings.jsonهای قدیمی.
    #[serde(default)]
    pub update_check: crate::update::UpdateCheckSettings,
}

impl Settings {
    /// اعتبارسنجی و پاک‌سازی مقادیر ورودی کاربر.
    pub fn sanitized(mut self) -> Self {
        self.processing.sync_workers = self.processing.sync_workers.clamp(1, 16);
        self.processing.segment_count = self.processing.segment_count.clamp(1, 12);
        self.hardsub.workers = self.hardsub.workers.clamp(1, 4);

        let clean = |p: &Option<String>| -> Option<String> {
            p.as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        };
        self.tool_paths.ffmpeg = clean(&self.tool_paths.ffmpeg);
        self.tool_paths.ffprobe = clean(&self.tool_paths.ffprobe);
        self.tool_paths.subsource = clean(&self.tool_paths.subsource);
        self.tool_paths.seven_zip = clean(&self.tool_paths.seven_zip);
        self.tool_paths.ffsubsync = clean(&self.tool_paths.ffsubsync);
        self.tool_paths.tesseract = clean(&self.tool_paths.tesseract);
        self.hardsub_typography.sanitized_in_place();
        self.subtitle_appearance.sanitized_in_place();
        self
    }

    /// اعتبارسنجی سخت تایپوگرافی مؤثر — در مرز save.
    pub fn validate_hardsub_typographies(&self) -> Result<(), String> {
        validate_hardsub_typography(&self.hardsub_typography)
    }
}

pub fn config_file_path(config_dir: &Path) -> PathBuf {
    config_dir.join("settings.json")
}

/// فایل تنظیمات قابل‌نوشتن کاربر — وقتی `settings.json` مشترک در ProgramData
/// برای کاربر عادی قابل جایگزینی نیست (ACL فقط Read دارد) استفاده می‌شود.
/// فایل قبلی هرگز حذف/بازنویسی نمی‌شود؛ فقط یک override کاربرمحور کنارش
/// ساخته می‌شود و در بارگذاری بعدی اولویت دارد.
pub fn user_config_file_path(config_dir: &Path) -> PathBuf {
    config_dir.join("settings.user.json")
}

/// بارگذاری تنظیمات؛ در صورت خرابی فایل، از آن پشتیبان گرفته و پیش‌فرض برمی‌گردد.
///
/// اگر فایل قدیمی حاوی `subsource.apiKey` باشد، ابتدا کلید به Credential Manager
/// منتقل می‌شود و تنها پس از ذخیرهٔ موفق، فیلد plaintext از JSON حذف می‌گردد.
/// در صورت شکست مهاجرت، فایل تنظیمات دست‌نخورده می‌ماند تا داده‌ای از دست نرود.
pub fn load(config_dir: &Path) -> Settings {
    load_with_store(config_dir, crate::subsource::store_api_key)
}

fn load_with_store(
    config_dir: &Path,
    store_api_key: impl FnOnce(&str) -> Result<(), String>,
) -> Settings {
    // override کاربرمحور اولویت دارد؛ اگر خراب/ناخوانا بود، فایل مشترک
    // ProgramData به‌عنوان fallback خوانده می‌شود.
    let user_path = user_config_file_path(config_dir);
    if user_path.is_file() {
        match std::fs::read(&user_path) {
            Ok(bytes) => match serde_json::from_slice::<Settings>(&bytes) {
                Ok(settings) => return settings.sanitized(),
                Err(err) => backup_corrupt(config_dir, &user_path, &err.to_string()),
            },
            Err(err) => {
                crate::logging::warn(
                    "settings",
                    &format!(
                        "خواندن تنظیمات کاربرمحور ناموفق بود؛ fallback به settings.json: {err}"
                    ),
                );
            }
        }
    }

    let path = config_file_path(config_dir);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(_) => return Settings::default(),
    };

    let mut raw: serde_json::Value = match serde_json::from_slice(&bytes) {
        Ok(value) => value,
        Err(err) => {
            backup_corrupt(config_dir, &path, &err.to_string());
            return Settings::default();
        }
    };

    let settings = match serde_json::from_value::<Settings>(raw.clone()) {
        Ok(s) => s.sanitized(),
        Err(err) => {
            backup_corrupt(config_dir, &path, &err.to_string());
            return Settings::default();
        }
    };

    match take_legacy_api_key(&mut raw) {
        Ok(LegacyKeyAction::Migrate(key)) => match store_api_key(&key) {
            Ok(()) => {
                if let Err(err) = save_raw(config_dir, &raw) {
                    crate::logging::error(
                            "settings",
                            &format!(
                                "حذف apiKey قدیمی از settings.json ناموفق بود؛ مقدار plaintext حفظ شد: {err}"
                            ),
                        );
                } else {
                    crate::logging::info(
                        "settings",
                        "API key قدیمی به Credential Manager منتقل و از settings.json حذف شد",
                    );
                }
            }
            Err(err) => {
                crate::logging::error(
                        "settings",
                        &format!(
                            "مهاجرت API key به Credential Manager ناموفق بود؛ تنظیمات موجود حفظ شد: {err}"
                        ),
                    );
            }
        },
        Ok(LegacyKeyAction::RemoveOnly) => {
            if let Err(err) = save_raw(config_dir, &raw) {
                crate::logging::warn(
                    "settings",
                    &format!("حذف فیلد خالی apiKey قدیمی ناموفق بود: {err}"),
                );
            }
        }
        Ok(LegacyKeyAction::None) => {}
        Err(conflict_err) => {
            crate::logging::error(
                "settings",
                &format!(
                    "مهاجرت API key به دلیل تضاد در مقادیر متوقف شد؛ فایل اصلی دست‌نخورده باقی ماند: {conflict_err}"
                ),
            );
        }
    }

    settings
}

fn backup_corrupt(config_dir: &Path, path: &Path, err: &str) {
    let backup = config_dir.join(format!(
        "settings.corrupt-{}.json",
        chrono::Local::now().format("%Y%m%d-%H%M%S")
    ));
    let _ = std::fs::copy(path, &backup);
    crate::logging::warn(
        "settings",
        &format!(
            "فایل تنظیمات قابل خواندن نبود ({err})؛ پشتیبان: {} — تنظیمات پیش‌فرض بارگذاری شد",
            backup.display()
        ),
    );
}

/// نتیجه استخراج و اعتبارسنجی کلید API قدیمی از JSON
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum LegacyKeyAction {
    /// هیچ کلید قدیمی وجود ندارد
    None,
    /// کلید معتبر یافت شد که باید در Credential Manager ذخیره و از JSON حذف شود
    Migrate(String),
    /// فیلد(های) قدیمی وجود داشت اما خالی یا null بود؛ فقط از JSON حذف می‌شود
    RemoveOnly,
}

fn extract_clean_key(val: Option<&serde_json::Value>) -> Option<String> {
    val.and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// استخراج امن API key قدیمی از JSON (پشتیبانی از هر دو حالت camelCase و snake_case).
///
/// رفتار:
/// - اگر فیلدی وجود نداشت: `Ok(LegacyKeyAction::None)`
/// - اگر فقط یکی وجود داشت و معتبر بود: `Ok(LegacyKeyAction::Migrate(key))` و حذف از JSON
/// - اگر هر دو وجود داشتند و مقدار یکسان داشتند: `Ok(LegacyKeyAction::Migrate(key))` و حذف هر دو
/// - اگر یکی خالی/null و دیگری معتبر بود: کلید معتبر حفظ و هر دو از JSON حذف می‌شوند
/// - اگر هر دو خالی/null بودند: `Ok(LegacyKeyAction::RemoveOnly)` و هر دو از JSON حذف می‌شوند
/// - اگر هر دو دارای مقادیر معتبر ولی متفاوت بودند: خطای تضاد بازگردانده شده و JSON کاملاً دست‌نخورده می‌ماند
pub(crate) fn take_legacy_api_key(
    value: &mut serde_json::Value,
) -> Result<LegacyKeyAction, String> {
    let Some(subsource) = value.get_mut("subsource").and_then(|v| v.as_object_mut()) else {
        return Ok(LegacyKeyAction::None);
    };

    let has_camel = subsource.contains_key("apiKey");
    let has_snake = subsource.contains_key("api_key");

    if !has_camel && !has_snake {
        return Ok(LegacyKeyAction::None);
    }

    let camel_clean = extract_clean_key(subsource.get("apiKey"));
    let snake_clean = extract_clean_key(subsource.get("api_key"));

    match (camel_clean, snake_clean) {
        (Some(c), Some(s)) => {
            if c == s {
                subsource.remove("apiKey");
                subsource.remove("api_key");
                Ok(LegacyKeyAction::Migrate(c))
            } else {
                Err(
                    "تضاد در کلیدهای API قدیمی: دو مقدار apiKey و api_key با یکدیگر متفاوت هستند"
                        .to_string(),
                )
            }
        }
        (Some(c), None) => {
            subsource.remove("apiKey");
            subsource.remove("api_key");
            Ok(LegacyKeyAction::Migrate(c))
        }
        (None, Some(s)) => {
            subsource.remove("apiKey");
            subsource.remove("api_key");
            Ok(LegacyKeyAction::Migrate(s))
        }
        (None, None) => {
            subsource.remove("apiKey");
            subsource.remove("api_key");
            Ok(LegacyKeyAction::RemoveOnly)
        }
    }
}

/// ذخیره امن تنظیمات با بررسی و مهاجرت API key قدیمی.
///
/// اگر فایل فعلی settings.json حاوی `subsource.apiKey` یا `subsource.api_key` باشد،
/// ابتدا کلید به Credential Manager منتقل می‌شود. اگر مهاجرت ناموفق باشد، ذخیره‌سازی
/// لغو می‌شود تا داده‌ای از دست نرود.
pub fn save(config_dir: &Path, settings: &Settings) -> Result<(), String> {
    save_with_store(config_dir, settings, crate::subsource::store_api_key)
}

fn save_with_store(
    config_dir: &Path,
    settings: &Settings,
    store_api_key: impl FnOnce(&str) -> Result<(), String>,
) -> Result<(), String> {
    let path = config_file_path(config_dir);

    // بررسی وجود API key قدیمی در فایل موجود
    if let Ok(bytes) = std::fs::read(&path) {
        if let Ok(mut raw) = serde_json::from_slice::<serde_json::Value>(&bytes) {
            match take_legacy_api_key(&mut raw) {
                Ok(LegacyKeyAction::Migrate(key)) => {
                    store_api_key(&key).map_err(|e| {
                        format!(
                            "مهاجرت API key به Credential Manager ناموفق بود؛ ذخیره لغو شد: {e}"
                        )
                    })?;
                }
                Ok(LegacyKeyAction::RemoveOnly) | Ok(LegacyKeyAction::None) => {
                    // بدون نیاز به ذخیره در Credential Manager
                }
                Err(conflict_err) => {
                    return Err(format!(
                        "تضاد در کلیدهای API قدیمی؛ ذخیره لغو شد تا فایل دست‌نخورده بماند: {conflict_err}"
                    ));
                }
            }
        }
    }

    let clean = settings.clone().sanitized();
    let data = serde_json::to_vec_pretty(&clean).map_err(|e| format!("سریال‌سازی تنظیمات: {e}"))?;
    write_settings_data(config_dir, &data)
}

fn save_raw(config_dir: &Path, value: &serde_json::Value) -> Result<(), String> {
    let data = serde_json::to_vec_pretty(value)
        .map_err(|e| format!("سریال‌سازی تنظیمات برای مهاجرت: {e}"))?;
    write_settings_data(config_dir, &data)
}

/// نوشتن اتمیک + fallback امن برای فایل مشترک ProgramData.
///
/// در نصب‌های Windows، `settings.json` ممکن است با ACL فقط-خواندنی برای
/// `BUILTIN\Users` ساخته شده باشد؛ در این حالت rename روی فایل موجود با
/// Access Denied شکست می‌خورد. فایل قبلی را هرگز حذف نمی‌کنیم؛ نسخهٔ کامل
/// تنظیمات را در `settings.user.json` می‌نویسیم که مالک آن کاربر جاری است و
/// از این پس در load اولویت دارد. اگر fallback هم شکست بخورد، هر دو خطا
/// برگردانده می‌شوند و هیچ خطایی بی‌صدا بلعیده نمی‌شود.
fn write_settings_data(config_dir: &Path, data: &[u8]) -> Result<(), String> {
    let user_path = user_config_file_path(config_dir);

    // بعد از اولین fallback، مرجع همان فایل کاربرمحور است تا دو نسخهٔ
    // هم‌زمان با اولویت مبهم نداشته باشیم.
    if user_path.is_file() {
        return write_atomic_to(&user_path, data)
            .map_err(|err| format!("ذخیرهٔ تنظیمات کاربرمحور ناموفق بود: {err}"));
    }

    match write_atomic_to(&config_file_path(config_dir), data) {
        Ok(()) => Ok(()),
        Err(primary) => {
            crate::logging::warn(
                "settings",
                &format!(
                    "جایگزینی فایل تنظیمات مشترک ناموفق بود ({primary})؛ نوشتن override کاربرمحور: {}",
                    user_path.display()
                ),
            );
            write_atomic_to(&user_path, data).map_err(|fallback| {
                format!(
                    "جایگزینی فایل تنظیمات ناموفق بود: {primary}؛ ذخیرهٔ جایگزین کاربرمحور هم ناموفق بود: {fallback}"
                )
            })
        }
    }
}

fn write_atomic_to(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, data)?;
    if let Err(err) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_temp_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "subsync-settings-{tag}-{}-{nanos}",
            std::process::id()
        ))
    }

    #[test]
    fn processing_presets_default_and_define_bounded_supported_behavior() {
        assert_eq!(
            Settings::default().processing_preset,
            ProcessingPreset::Recommended
        );
        assert!(!ProcessingPreset::LocalOnly.allows_online_sources());
        assert!(ProcessingPreset::Recommended.allows_online_sources());
        assert!(ProcessingPreset::Complete.allows_online_sources());
        assert_eq!(ProcessingPreset::Recommended.max_sync_strategies(), 2);
        assert_eq!(ProcessingPreset::Complete.max_sync_strategies(), 3);
        assert!(ProcessingPreset::Complete.uses_all_sync_strategies());
        assert!(!ProcessingPreset::Recommended.uses_all_sync_strategies());
    }

    #[test]
    fn missing_processing_preset_migrates_without_changing_existing_settings() {
        let dir = unique_temp_dir("preset-migration");
        std::fs::create_dir_all(&dir).unwrap();
        let legacy = serde_json::json!({
            "processing": {
                "syncWorkers": 5,
                "subtitleOutputMode": "sidecar"
            },
            "notifications": {
                "enabled": false,
                "pipelineDone": false,
                "hardsubDone": true,
                "softsubDone": false
            },
            "setupCompleted": true,
            "hardsubTypography": {
                "enabled": true,
                "fontName": "Vazirmatn",
                "fontSize": 32,
                "primaryColor": "&H00FFFFFF",
                "outlineColor": "&H00000000",
                "outline": 2,
                "shadow": 0,
                "marginV": 30
            }
        });
        std::fs::write(
            config_file_path(&dir),
            serde_json::to_vec_pretty(&legacy).unwrap(),
        )
        .unwrap();

        let loaded = load(&dir);
        assert_eq!(loaded.processing_preset, ProcessingPreset::Recommended);
        assert_eq!(loaded.processing.sync_workers, 5);
        assert_eq!(
            loaded.processing.subtitle_output_mode,
            SubtitleOutputMode::Sidecar
        );
        assert!(!loaded.notifications.pipeline_done);
        assert!(loaded.notifications.hardsub_done);
        assert!(loaded.setup_completed);
        assert_eq!(loaded.hardsub_typography.font_size, 32);

        let mut updated = loaded.clone();
        updated.processing_preset = ProcessingPreset::Complete;
        save(&dir, &updated).expect("save selected preset");
        let reloaded = load(&dir);
        assert_eq!(reloaded, updated);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fresh_install_loads_recommended_preset() {
        let dir = unique_temp_dir("preset-fresh");
        assert_eq!(load(&dir).processing_preset, ProcessingPreset::Recommended);
    }

    #[test]
    fn roundtrip_save_and_load() {
        let dir = unique_temp_dir("rt");
        let s = Settings {
            processing: ProcessingSettings {
                sync_workers: 4,
                ..Default::default()
            },
            ..Default::default()
        };

        save(&dir, &s).expect("save");
        let loaded = load(&dir);
        assert_eq!(loaded.processing.sync_workers, 4);
        // فایل موقت باقی نمانده باشد
        assert!(!dir.join("settings.json.tmp").exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// override کاربرمحور بر فایل مشترک ProgramData اولویت دارد و ذخیرهٔ
    /// بعدی همان فایل را اتمیک جایگزین می‌کند؛ فایل مشترک دست‌نخورده می‌ماند.
    #[test]
    fn user_override_has_priority_and_is_replaced_atomically() {
        let dir = unique_temp_dir("user-override");
        std::fs::create_dir_all(&dir).unwrap();
        let shared = Settings {
            processing: ProcessingSettings {
                sync_workers: 2,
                ..Default::default()
            },
            ..Default::default()
        };
        let shared_bytes = serde_json::to_vec_pretty(&shared).unwrap();
        std::fs::write(config_file_path(&dir), &shared_bytes).unwrap();

        let user = Settings {
            processing: ProcessingSettings {
                sync_workers: 7,
                ..Default::default()
            },
            ..Default::default()
        };
        std::fs::write(
            user_config_file_path(&dir),
            serde_json::to_vec_pretty(&user).unwrap(),
        )
        .unwrap();

        assert_eq!(load(&dir).processing.sync_workers, 7);

        let next = Settings {
            processing: ProcessingSettings {
                sync_workers: 9,
                ..Default::default()
            },
            ..Default::default()
        };
        save(&dir, &next).expect("save user override");
        assert_eq!(load(&dir).processing.sync_workers, 9);
        assert_eq!(
            std::fs::read(config_file_path(&dir)).unwrap(),
            shared_bytes,
            "فایل مشترک ProgramData باید دست‌نخورده بماند"
        );
        assert!(!dir.join("settings.user.json.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// اگر فایل مشترک قابل جایگزینی نباشد (ACL فقط-خواندنی/قفل)، تنظیمات
    /// در fallback کاربرمحور ذخیره می‌شود و همان در بارگذاری بعدی برمی‌گردد.
    #[test]
    fn save_falls_back_when_shared_settings_cannot_be_replaced() {
        let dir = unique_temp_dir("shared-readonly");
        std::fs::create_dir_all(&dir).unwrap();
        // مسیر فایل مشترک را به یک دایرکتوری تبدیل می‌کنیم تا rename شکست بخورد
        std::fs::create_dir_all(config_file_path(&dir)).unwrap();

        let desired = Settings {
            processing: ProcessingSettings {
                sync_workers: 6,
                ..Default::default()
            },
            ..Default::default()
        };
        save(&dir, &desired).expect("fallback save should succeed");
        assert!(user_config_file_path(&dir).is_file());
        assert_eq!(load(&dir).processing.sync_workers, 6);
        assert!(!dir.join("settings.json.tmp").exists());
        assert!(!dir.join("settings.user.json.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// اگر override کاربرمحور خراب باشد، پشتیبان گرفته می‌شود و فایل مشترک
    /// ProgramData مبنای بارگذاری است؛ ذخیرهٔ بعدی همان فایل خراب را اتمیک
    /// با نسخهٔ سالم جایگزین می‌کند.
    #[test]
    fn corrupt_user_override_falls_back_to_shared_settings() {
        let dir = unique_temp_dir("corrupt-user-override");
        std::fs::create_dir_all(&dir).unwrap();
        let shared = Settings {
            processing: ProcessingSettings {
                sync_workers: 3,
                ..Default::default()
            },
            ..Default::default()
        };
        let shared_bytes = serde_json::to_vec_pretty(&shared).unwrap();
        std::fs::write(config_file_path(&dir), &shared_bytes).unwrap();
        std::fs::write(user_config_file_path(&dir), b"not-json{{{").unwrap();

        assert_eq!(load(&dir).processing.sync_workers, 3);
        assert!(
            std::fs::read_dir(&dir)
                .unwrap()
                .filter_map(Result::ok)
                .any(|entry| entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("settings.corrupt-")),
            "فایل خراب کاربرمحور باید پشتیبان گرفته شود"
        );

        let fixed = Settings {
            processing: ProcessingSettings {
                sync_workers: 5,
                ..Default::default()
            },
            ..Default::default()
        };
        save(&dir, &fixed).expect("save over corrupt user override");
        assert_eq!(load(&dir).processing.sync_workers, 5);
        assert_eq!(
            std::fs::read(config_file_path(&dir)).unwrap(),
            shared_bytes,
            "فایل مشترک ProgramData باید دست‌نخورده بماند"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// فیلدهای حذف‌شده از schema در فایل قدیمی نادیده گرفته می‌شوند و مقدار
    /// مؤثر باقی‌مانده (پردازش/تایپوگرافی) دست‌نخورده حفظ می‌شود — مهاجرت
    /// بی‌صدا و بدون خرابکاری؛ در save مجدد فیلدهای کهنه حذف می‌شوند.
    #[test]
    fn legacy_settings_with_removed_fields_load_and_resave_cleanly() {
        let dir = unique_temp_dir("removed-fields-migration");
        std::fs::create_dir_all(&dir).unwrap();
        let legacy = serde_json::json!({
            "rootFolder": "D:\\Series",
            "excludedFolders": ["Ted Lasso", "Better Call Saul"],
            "logsDir": "C:\\Logs",
            "automation": { "mode": "interactive", "maxSyncAttempts": 2 },
            "naming": { "syncedSidecarBase": "{show} - S{season}E{episode}" },
            "activeProfileId": "builtin-default",
            "profiles": [
                {
                    "id": "builtin-default",
                    "name": "پیش‌فرض",
                    "builtIn": true,
                    "processing": { "syncWorkers": 4, "subtitleOutputMode": "sidecar" },
                    "automation": { "mode": "interactive", "maxSyncAttempts": 2 },
                    "naming": { "syncedSidecarBase": "{name}" },
                    "hardsubTypography": { "enabled": false }
                }
            ],
            // مقادیر مؤثرِ پروفایل فعال — این‌ها باید حفظ شوند
            "processing": { "syncWorkers": 4, "subtitleOutputMode": "sidecar" },
            "hardsubTypography": {
                "enabled": true,
                "fontName": "Vazirmatn",
                "fontSize": 32,
                "primaryColor": "&H00FFFFFF",
                "outlineColor": "&H00000000",
                "outline": 2,
                "shadow": 0,
                "marginV": 30
            }
        });
        std::fs::write(
            config_file_path(&dir),
            serde_json::to_vec_pretty(&legacy).unwrap(),
        )
        .unwrap();

        let loaded = load(&dir);
        // مقادیر مؤثر حفظ شده‌اند
        assert_eq!(loaded.processing.sync_workers, 4);
        assert_eq!(
            loaded.processing.subtitle_output_mode,
            SubtitleOutputMode::Sidecar
        );
        assert!(loaded.hardsub_typography.enabled);
        assert_eq!(loaded.hardsub_typography.font_size, 32);
        assert_eq!(loaded.hardsub_typography.font_name, "Vazirmatn");

        // ذخیرهٔ مجدد فیلدهای منسوخ‌شده را حذف می‌کند و مقادیر باقی را می‌نویسد
        save(&dir, &loaded).expect("save");
        let text = std::fs::read_to_string(config_file_path(&dir)).unwrap();
        for removed in [
            "rootFolder",
            "excludedFolders",
            "logsDir",
            "automation",
            "naming",
            "profiles",
            "activeProfileId",
        ] {
            assert!(
                !text.contains(removed),
                "فیلد کهنه «{removed}» باید حذف شود"
            );
        }
        let reloaded = load(&dir);
        assert_eq!(reloaded, loaded);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// پروفایل قدیمی (که دیگر در schema نیست) نباید انتخاب مؤثر SoftSub را
    /// بازنویسی کند؛ مقدار root مرجع است و پس از save/reload هم می‌ماند.
    #[test]
    fn legacy_profile_does_not_override_explicit_softsub_output_mode() {
        let dir = unique_temp_dir("profile-output-mode");
        std::fs::create_dir_all(&dir).unwrap();
        let legacy = serde_json::json!({
            "activeProfileId": "builtin-default",
            "profiles": [{
                "id": "builtin-default",
                "name": "پیش‌فرض",
                "builtIn": true,
                "processing": { "syncWorkers": 4, "subtitleOutputMode": "sidecar" }
            }],
            "processing": { "syncWorkers": 2, "subtitleOutputMode": "softSub" }
        });
        std::fs::write(
            config_file_path(&dir),
            serde_json::to_vec_pretty(&legacy).unwrap(),
        )
        .unwrap();

        let loaded = load(&dir);
        assert_eq!(
            loaded.processing.subtitle_output_mode,
            SubtitleOutputMode::SoftSub
        );
        save(&dir, &loaded).expect("save");
        let reloaded = load(&dir);
        assert_eq!(
            reloaded.processing.subtitle_output_mode,
            SubtitleOutputMode::SoftSub
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// تنظیمات قدیمی (بدون subtitleOutputMode) — فیلد جدید با پیش‌فرض SoftSub
    /// مهاجرت می‌شود و انتخاب صریح sidecar دست‌نخورده می‌ماند.
    #[test]
    fn legacy_settings_without_output_mode_default_to_softsub_and_keep_explicit_sidecar() {
        let dir = unique_temp_dir("output-mode-migration");
        std::fs::create_dir_all(&dir).unwrap();
        let json = r#"{
            "rootFolder": "D:\\Series",
            "processing": { "syncWorkers": 4, "segmentCount": 6 }
        }"#;
        std::fs::write(config_file_path(&dir), json).unwrap();

        let loaded = load(&dir);
        assert_eq!(
            loaded.processing.subtitle_output_mode,
            SubtitleOutputMode::SoftSub,
            "تنظیمات قدیمی باید به پیش‌فرض جدید مهاجرت شود"
        );

        // انتخاب صریح کاربر (sidecar) پس از ذخیره و بارگذاری مجدد حفظ می‌شود
        let mut s = loaded;
        s.processing.subtitle_output_mode = SubtitleOutputMode::Sidecar;
        save(&dir, &s).expect("save");
        let raw = std::fs::read_to_string(config_file_path(&dir)).unwrap();
        assert!(
            raw.contains("\"sidecar\""),
            "مقدار serialize باید camelCase باشد: {raw}"
        );
        let reloaded = load(&dir);
        assert_eq!(
            reloaded.processing.subtitle_output_mode,
            SubtitleOutputMode::Sidecar
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_settings_without_hardsub_default_to_auto_fast_and_keep_explicit_values() {
        let dir = unique_temp_dir("hardsub-migration");
        std::fs::create_dir_all(&dir).unwrap();
        let json = r#"{
            "rootFolder": "D:\\Series",
            "processing": { "syncWorkers": 4, "subtitleOutputMode": "sidecar" }
        }"#;
        std::fs::write(config_file_path(&dir), json).unwrap();

        let loaded = load(&dir);
        assert_eq!(
            loaded.hardsub,
            HardsubSettings::default(),
            "تنظیمات قدیمیِ بدون hardsub باید به پیش‌فرض‌های جدید مهاجرت کند"
        );
        assert_eq!(loaded.hardsub.encoder, HardsubEncoder::Auto);
        assert_eq!(loaded.hardsub.quality, HardsubQuality::Fast);
        assert_eq!(loaded.hardsub.workers, 2);

        // انتخاب صریح کاربر پس از ذخیره و بارگذاری مجدد حفظ می‌شود
        let mut s = loaded;
        s.hardsub.encoder = HardsubEncoder::Nvidia;
        s.hardsub.quality = HardsubQuality::High;
        s.hardsub.workers = 3;
        save(&dir, &s).expect("save");
        let raw = std::fs::read_to_string(config_file_path(&dir)).unwrap();
        assert!(
            raw.contains("\"nvidia\"") && raw.contains("\"high\""),
            "مقدار serialize باید camelCase باشد: {raw}"
        );
        let reloaded = load(&dir);
        assert_eq!(reloaded.hardsub.encoder, HardsubEncoder::Nvidia);
        assert_eq!(reloaded.hardsub.quality, HardsubQuality::High);
        assert_eq!(reloaded.hardsub.workers, 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_settings_without_notifications_default_to_enabled() {
        let dir = unique_temp_dir("notifications-migration");
        std::fs::create_dir_all(&dir).unwrap();
        let json = r#"{ "processing": { "syncWorkers": 2 } }"#;
        std::fs::write(config_file_path(&dir), json).unwrap();

        let loaded = load(&dir);
        assert_eq!(
            loaded.notifications,
            NotificationSettings::default(),
            "تنظیمات قدیمی باید اعلان‌ها را فعال پیش‌فرض بگیرد"
        );
        assert!(loaded.notifications.enabled);
        assert!(loaded.notifications.pipeline_done);

        // خاموش کردن صریح کاربر پس از ذخیره و بارگذاری مجدد حفظ می‌شود
        let mut s = loaded;
        s.notifications.enabled = false;
        s.notifications.hardsub_done = false;
        save(&dir, &s).expect("save");
        let reloaded = load(&dir);
        assert!(!reloaded.notifications.enabled);
        assert!(!reloaded.notifications.hardsub_done);
        assert!(reloaded.notifications.pipeline_done);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hardsub_workers_are_clamped_on_save() {
        let dir = unique_temp_dir("hardsub-clamp");
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = Settings::default();
        s.hardsub.workers = 99;
        save(&dir, &s).expect("save");
        let reloaded = load(&dir);
        assert_eq!(reloaded.hardsub.workers, 4, "workers باید به ۴ محدود شود");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_corrupt_backs_up_and_defaults() {
        let dir = unique_temp_dir("corrupt");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(config_file_path(&dir), "{not valid json").unwrap();
        let s = load(&dir);
        assert_eq!(s, Settings::default());
        // پشتیبان خرابی ساخته شده است
        let has_backup = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .any(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("settings.corrupt-")
            });
        assert!(has_backup);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sanitized_clamps_ranges() {
        let s = Settings {
            processing: ProcessingSettings {
                sync_workers: 99,
                segment_count: 0,
                ..Default::default()
            },
            ..Default::default()
        };
        let s = s.sanitized();
        assert_eq!(s.processing.sync_workers, 16);
        assert_eq!(s.processing.segment_count, 1);
    }

    #[test]
    fn legacy_api_key_migrates_and_is_removed_from_json() {
        let dir = unique_temp_dir("migrate-ok");
        std::fs::create_dir_all(&dir).unwrap();
        // فایل قدیمی ممکن است حاوی فیلدهای ناشناخته مانند connectionMode باشد —
        // این فیلدها هنگام بارگذاری نادیده گرفته می‌شوند (serde default).
        let legacy = serde_json::json!({
            "subsource": {
                "apiKey": "legacy-secret-key",
                "connectionMode": "manual",
                "cleanAds": false,
                "skipExisting": false
            },
            "futureField": { "keep": true }
        });
        std::fs::write(
            config_file_path(&dir),
            serde_json::to_vec_pretty(&legacy).unwrap(),
        )
        .unwrap();

        let stored = std::sync::Arc::new(std::sync::Mutex::new(None));
        let captured = stored.clone();
        let loaded = load_with_store(&dir, move |key| {
            *captured.lock().unwrap() = Some(key.to_string());
            Ok(())
        });

        assert_eq!(
            *stored.lock().unwrap(),
            Some("legacy-secret-key".to_string())
        );
        assert!(!loaded.subsource.clean_ads);

        let text = std::fs::read_to_string(config_file_path(&dir)).unwrap();
        assert!(!text.contains("legacy-secret-key"));
        assert!(!text.contains("apiKey"));
        assert!(!text.contains("api_key"));

        let json: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(json["futureField"]["keep"].as_bool(), Some(true));
        assert!(!dir.join("settings.json.tmp").exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_legacy_api_key_migration_keeps_settings_file_intact() {
        let dir = unique_temp_dir("migrate-fail");
        std::fs::create_dir_all(&dir).unwrap();
        let original = serde_json::json!({
            "rootFolder": "D:\\Keep",
            "excludedFolders": ["Keep Me"],
            "subsource": {
                "apiKey": "still-plaintext",
                "connectionMode": "direct"
            }
        });
        let original_text = serde_json::to_string_pretty(&original).unwrap();
        std::fs::write(config_file_path(&dir), &original_text).unwrap();

        let loaded = load_with_store(&dir, |_| Err("credential manager unavailable".into()));

        assert!(
            loaded.subsource.clean_ads,
            "بدون cleanAds صریح، پیش‌فرض true"
        );

        let after = std::fs::read_to_string(config_file_path(&dir)).unwrap();
        assert_eq!(after, original_text);
        assert!(after.contains("still-plaintext"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_null_api_key_is_removed_without_credential_write() {
        let dir = unique_temp_dir("migrate-null");
        std::fs::create_dir_all(&dir).unwrap();
        let legacy = serde_json::json!({
            "subsource": { "apiKey": null, "connectionMode": "direct" }
        });
        std::fs::write(
            config_file_path(&dir),
            serde_json::to_vec_pretty(&legacy).unwrap(),
        )
        .unwrap();

        let loaded = load_with_store(&dir, |_| panic!("نباید برای apiKey خالی فراخوانی شود"));

        assert!(loaded.subsource.clean_ads);
        assert!(loaded.subsource.skip_existing);
        let text = std::fs::read_to_string(config_file_path(&dir)).unwrap();
        assert!(!text.contains("apiKey"));
        assert!(!text.contains("api_key"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_settings_with_proxy_and_worker_load_and_resave_cleanly() {
        let dir = unique_temp_dir("legacy-compat");
        std::fs::create_dir_all(&dir).unwrap();
        let legacy = serde_json::json!({
            "subsource": {
                "connectionMode": "manual",
                "proxy": "http://127.0.0.1:8080",
                "worker": "https://subsource-proxy.worker.dev",
                "cleanAds": true,
                "skipExisting": false
            }
        });
        std::fs::write(
            config_file_path(&dir),
            serde_json::to_vec_pretty(&legacy).unwrap(),
        )
        .unwrap();

        // 1. بارگذاری بدون خطا انجام می‌شود و فیلدهای معتبر خوانده می‌شوند
        let loaded = load(&dir);
        assert!(loaded.subsource.clean_ads);
        assert!(!loaded.subsource.skip_existing);

        // 2. ذخیره مجدد باعث حذف دائمی فیلدهای منسوخ‌شده (connectionMode, proxy, worker) می‌شود
        save(&dir, &loaded).expect("ذخیره تنظیمات سازگار با فایل قدیمی باید موفق باشد");
        let saved_text = std::fs::read_to_string(config_file_path(&dir)).unwrap();
        assert!(!saved_text.contains("connectionMode"));
        assert!(!saved_text.contains("proxy"));
        // کلید «worker» با نقل‌قول — substring ساده با «workers» هاردساب تداخل دارد
        assert!(!saved_text.contains("\"worker\""));
        assert!(saved_text.contains("cleanAds"));
        assert!(saved_text.contains("skipExisting"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saved_settings_never_contain_api_key() {
        let dir = unique_temp_dir("no-api-key");
        let s = Settings::default();

        save(&dir, &s).expect("save");
        let text = std::fs::read_to_string(config_file_path(&dir)).unwrap();
        assert!(!text.contains("apiKey"));
        assert!(!text.contains("api_key"));
        assert!(!text.contains("api-key"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_aborts_if_legacy_key_present_and_migration_fails() {
        let dir = unique_temp_dir("save-abort");
        std::fs::create_dir_all(&dir).unwrap();

        // ایجاد settings.json با apiKey قدیمی و تنظیمات دیگر
        let original = serde_json::json!({
            "rootFolder": "D:\\Existing",
            "subsource": {
                "apiKey": "old-secret-key",
                "connectionMode": "direct"
            }
        });
        let original_text = serde_json::to_string_pretty(&original).unwrap();
        std::fs::write(config_file_path(&dir), &original_text).unwrap();

        // ذخیره با mock store که ناموفق است
        let new_settings = Settings {
            hardsub: HardsubSettings {
                workers: 3,
                ..Default::default()
            },
            ..Default::default()
        };
        let result = save_with_store(&dir, &new_settings, |_| {
            Err("credential manager unavailable".into())
        });

        // ذخیره باید ناموفق باشد
        assert!(result.is_err());

        // فایل باید دست‌نخورده باشد
        let after = std::fs::read_to_string(config_file_path(&dir)).unwrap();
        assert_eq!(after, original_text);
        assert!(
            after.contains("old-secret-key"),
            "apiKey باید در فایل بماند"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_migrates_legacy_key_then_saves_successfully() {
        let dir = unique_temp_dir("save-migrate-ok");
        std::fs::create_dir_all(&dir).unwrap();

        // ایجاد settings.json با apiKey قدیمی
        let original = serde_json::json!({
            "rootFolder": "D:\\OldFolder",
            "subsource": {
                "apiKey": "migrate-me-key",
                "connectionMode": "manual"
            }
        });
        std::fs::write(
            config_file_path(&dir),
            serde_json::to_vec_pretty(&original).unwrap(),
        )
        .unwrap();

        let stored = std::sync::Arc::new(std::sync::Mutex::new(None::<String>));
        let captured = stored.clone();

        // ذخیره با mock store که موفق است
        let new_settings = Settings {
            hardsub: HardsubSettings {
                workers: 3,
                ..Default::default()
            },
            ..Default::default()
        };
        let result = save_with_store(&dir, &new_settings, move |key| {
            *captured.lock().unwrap() = Some(key.to_string());
            Ok(())
        });

        // ذخیره باید موفق باشد
        assert!(result.is_ok());
        assert_eq!(
            *stored.lock().unwrap(),
            Some("migrate-me-key".to_string()),
            "کلید قدیمی باید به store منتقل شده باشد"
        );

        // فایل جدید نباید apiKey داشته باشد
        let text = std::fs::read_to_string(config_file_path(&dir)).unwrap();
        assert!(!text.contains("apiKey"), "apiKey نباید در فایل ذخیره شود");
        assert!(
            !text.contains("migrate-me-key"),
            "مقدار کلید نباید در فایل باشد"
        );

        // تنظیمات جدید باید ذخیره شده باشند
        let saved: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            saved["hardsub"]["workers"].as_u64(),
            Some(3),
            "مقدار جدید باید ذخیره شده باشد"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn take_legacy_api_key_only_camel_case() {
        let mut json = serde_json::json!({
            "subsource": {
                "apiKey": "camel-only-key",
                "cleanAds": true
            }
        });
        let action = take_legacy_api_key(&mut json).expect("should succeed");
        assert_eq!(
            action,
            LegacyKeyAction::Migrate("camel-only-key".to_string())
        );
        assert!(!json["subsource"]
            .as_object()
            .unwrap()
            .contains_key("apiKey"));
    }

    #[test]
    fn take_legacy_api_key_only_snake_case() {
        let mut json = serde_json::json!({
            "subsource": {
                "api_key": "snake-only-key",
                "cleanAds": true
            }
        });
        let action = take_legacy_api_key(&mut json).expect("should succeed");
        assert_eq!(
            action,
            LegacyKeyAction::Migrate("snake-only-key".to_string())
        );
        assert!(!json["subsource"]
            .as_object()
            .unwrap()
            .contains_key("api_key"));
    }

    #[test]
    fn take_legacy_api_key_both_identical() {
        let mut json = serde_json::json!({
            "subsource": {
                "apiKey": "identical-key",
                "api_key": "identical-key"
            }
        });
        let action = take_legacy_api_key(&mut json).expect("should succeed");
        assert_eq!(
            action,
            LegacyKeyAction::Migrate("identical-key".to_string())
        );
        let sub = json["subsource"].as_object().unwrap();
        assert!(!sub.contains_key("apiKey"));
        assert!(!sub.contains_key("api_key"));
    }

    #[test]
    fn take_legacy_api_key_one_empty_one_valid_camel() {
        let mut json = serde_json::json!({
            "subsource": {
                "apiKey": "valid-camel-key",
                "api_key": ""
            }
        });
        let action = take_legacy_api_key(&mut json).expect("should succeed");
        assert_eq!(
            action,
            LegacyKeyAction::Migrate("valid-camel-key".to_string())
        );
        let sub = json["subsource"].as_object().unwrap();
        assert!(!sub.contains_key("apiKey"));
        assert!(!sub.contains_key("api_key"));
    }

    #[test]
    fn take_legacy_api_key_one_empty_one_valid_snake() {
        let mut json = serde_json::json!({
            "subsource": {
                "apiKey": null,
                "api_key": "valid-snake-key"
            }
        });
        let action = take_legacy_api_key(&mut json).expect("should succeed");
        assert_eq!(
            action,
            LegacyKeyAction::Migrate("valid-snake-key".to_string())
        );
        let sub = json["subsource"].as_object().unwrap();
        assert!(!sub.contains_key("apiKey"));
        assert!(!sub.contains_key("api_key"));
    }

    #[test]
    fn take_legacy_api_key_both_empty_or_null() {
        let mut json = serde_json::json!({
            "subsource": {
                "apiKey": null,
                "api_key": "   "
            }
        });
        let action = take_legacy_api_key(&mut json).expect("should succeed");
        assert_eq!(action, LegacyKeyAction::RemoveOnly);
        let sub = json["subsource"].as_object().unwrap();
        assert!(!sub.contains_key("apiKey"));
        assert!(!sub.contains_key("api_key"));
    }

    #[test]
    fn take_legacy_api_key_conflict_aborts_and_keeps_json_intact() {
        let mut json = serde_json::json!({
            "subsource": {
                "apiKey": "key-alpha",
                "api_key": "key-beta",
                "cleanAds": true
            }
        });
        let result = take_legacy_api_key(&mut json);
        assert!(result.is_err(), "different keys must cause conflict error");
        let err = result.unwrap_err();
        assert!(
            !err.contains("key-alpha"),
            "error string must not leak apiKey"
        );
        assert!(
            !err.contains("key-beta"),
            "error string must not leak api_key"
        );
        assert!(
            err.contains("متفاوت هستند"),
            "must return generic conflict message"
        );
        let sub = json["subsource"].as_object().unwrap();
        assert_eq!(sub.get("apiKey").unwrap().as_str(), Some("key-alpha"));
        assert_eq!(sub.get("api_key").unwrap().as_str(), Some("key-beta"));
    }

    #[test]
    fn load_aborts_migration_on_conflicting_legacy_keys_and_leaves_file_untouched() {
        let dir = unique_temp_dir("load-conflict");
        std::fs::create_dir_all(&dir).unwrap();

        let original = serde_json::json!({
            "rootFolder": "D:\\OriginalFolder",
            "subsource": {
                "apiKey": "key-first",
                "api_key": "key-second"
            }
        });
        let original_text = serde_json::to_string_pretty(&original).unwrap();
        std::fs::write(config_file_path(&dir), &original_text).unwrap();

        // بارگذاری با store_api_key که نباید هرگز صدا زده شود
        let loaded = load_with_store(&dir, |_| {
            panic!("در صورت تضاد کلیدها، مهاجرت نباید اجرا شود");
        });

        assert_eq!(
            loaded,
            Settings::default(),
            "هیچ مقداری از فایلِ تضاد خوانده نشده که در تنظیمات بارگذاری‌شده بنشیند"
        );

        // فایل روی دیسک کاملاً دست‌نخورده باقی مانده است
        let text_after = std::fs::read_to_string(config_file_path(&dir)).unwrap();
        assert_eq!(text_after, original_text);
        assert!(text_after.contains("key-first"));
        assert!(text_after.contains("key-second"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_aborts_on_conflicting_legacy_keys_and_leaves_file_untouched() {
        let dir = unique_temp_dir("save-conflict");
        std::fs::create_dir_all(&dir).unwrap();

        let original = serde_json::json!({
            "rootFolder": "D:\\KeepMe",
            "subsource": {
                "apiKey": "key-apple",
                "api_key": "key-orange"
            }
        });
        let original_text = serde_json::to_string_pretty(&original).unwrap();
        std::fs::write(config_file_path(&dir), &original_text).unwrap();

        let new_settings = Settings::default();

        // تلاش برای ذخیره با mock store که نباید صدا زده شود
        let save_result = save_with_store(&dir, &new_settings, |_| {
            panic!("در صورت تضاد کلیدها، مهاجرت نباید اجرا شود");
        });

        // ذخیره باید با خطا متوقف شود
        assert!(save_result.is_err());
        let err_msg = save_result.unwrap_err();
        assert!(err_msg.contains("تضاد در کلیدهای API قدیمی"));
        assert!(!err_msg.contains("key-apple"), "error must not leak apiKey");
        assert!(
            !err_msg.contains("key-orange"),
            "error must not leak api_key"
        );

        // فایل روی دیسک نباید به هیچ وجه دست خورده باشد
        let text_after = std::fs::read_to_string(config_file_path(&dir)).unwrap();
        assert_eq!(text_after, original_text);
        assert!(text_after.contains("key-apple"));
        assert!(text_after.contains("key-orange"));
        assert!(!text_after.contains("OverwrittenAttempt"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn conflict_error_and_file_preservation_never_leak_secret_keys() {
        let secret_a = "SUPER_SECRET_KEY_ALPHA_9999";
        let secret_b = "SUPER_SECRET_KEY_BETA_8888";

        // 1. بررسی take_legacy_api_key: مقادیر کلید نباید در متن خطا نشت کنند
        let mut json = serde_json::json!({
            "subsource": {
                "apiKey": secret_a,
                "api_key": secret_b
            }
        });
        let err = take_legacy_api_key(&mut json).expect_err("must fail with conflict");
        assert!(
            !err.contains(secret_a),
            "take_legacy_api_key error message leaked secret_a"
        );
        assert!(
            !err.contains(secret_b),
            "take_legacy_api_key error message leaked secret_b"
        );
        assert!(
            err.contains("متفاوت هستند"),
            "must return generic conflict message"
        );

        // 2. بررسی save_with_store: متن خطای ذخیره نباید کلیدها را افشا کند
        let dir = unique_temp_dir("conflict-leak-test");
        std::fs::create_dir_all(&dir).unwrap();
        let file_content = serde_json::to_string_pretty(&json).unwrap();
        std::fs::write(config_file_path(&dir), &file_content).unwrap();

        let s = Settings::default();
        let save_err = save_with_store(&dir, &s, |_| panic!("store should not be called"))
            .expect_err("save must fail on conflict");
        assert!(
            !save_err.contains(secret_a),
            "save error string leaked secret_a"
        );
        assert!(
            !save_err.contains(secret_b),
            "save error string leaked secret_b"
        );

        // 3. بررسی load_with_store: در زمان conflict نباید کرش کند یا migration ناقص انجام دهد
        let loaded = load_with_store(&dir, |_| panic!("store should not be called"));
        assert_eq!(loaded.subsource, SubSourceSettings::default());

        // 4. تأیید دست‌نخورده ماندن دقیق فایل کانفیگ روی دیسک
        let after_file = std::fs::read_to_string(config_file_path(&dir)).unwrap();
        assert_eq!(after_file, file_content);
        assert!(after_file.contains(secret_a));
        assert!(after_file.contains(secret_b));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn subtitle_appearance_roundtrips_and_legacy_settings_get_safe_defaults() {
        let dir = unique_temp_dir("appearance-roundtrip");
        let s = Settings {
            subtitle_appearance: SubtitleAppearance {
                font_name: "Vazirmatn".into(),
                font_size: 72,
                primary_color: "#FFCC00".into(),
                outline_color: "#112233".into(),
                outline: 5,
                shadow: 2,
                background_color: "#000000".into(),
                background_opacity: 40,
                alignment: 8,
                margin_v: 90,
            },
            ..Default::default()
        };
        save(&dir, &s).expect("save");
        let loaded = load(&dir);
        assert_eq!(loaded.subtitle_appearance, s.subtitle_appearance);
        assert_eq!(loaded.subtitle_appearance.primary_color, "#FFCC00");

        // settings.json قدیمی بدون فیلد ظاهر — همه چیز حفظ و ظاهر پیش‌فرض امن
        let dir2 = unique_temp_dir("appearance-legacy");
        std::fs::create_dir_all(&dir2).unwrap();
        std::fs::write(
            config_file_path(&dir2),
            br#"{"processing":{"syncWorkers":3,"subtitleOutputMode":"sidecar"}}"#,
        )
        .unwrap();
        let legacy = load(&dir2);
        assert_eq!(legacy.processing.sync_workers, 3);
        assert_eq!(legacy.subtitle_appearance, SubtitleAppearance::default());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir2);
    }

    #[test]
    fn invalid_saved_subtitle_appearance_values_are_sanitized_safely() {
        let dir = unique_temp_dir("appearance-invalid");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            config_file_path(&dir),
            br##"{
                "subtitleAppearance": {
                    "fontName": "bad,name",
                    "fontSize": 9999,
                    "primaryColor": "red",
                    "outlineColor": "#GGGGGG",
                    "outline": 99,
                    "shadow": 99,
                    "backgroundColor": "",
                    "backgroundOpacity": 500,
                    "alignment": 42,
                    "marginV": 9999
                }
            }"##,
        )
        .unwrap();
        let loaded = load(&dir);
        let a = loaded.subtitle_appearance;
        assert_eq!(a.font_name, DEFAULT_SUBTITLE_APPEARANCE_FONT);
        assert_eq!(a.font_size, 160);
        assert_eq!(a.primary_color, "#FFFFFF");
        assert_eq!(a.outline_color, "#000000");
        assert_eq!(a.background_color, "#000000");
        assert_eq!(a.outline, 10);
        assert_eq!(a.shadow, 10);
        assert_eq!(a.background_opacity, 100);
        assert_eq!(a.alignment, 9);
        assert_eq!(a.margin_v, 400);
        assert!(validate_subtitle_appearance(&a).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn subtitle_appearance_validation_rejects_bad_values() {
        let mut a = SubtitleAppearance::default();
        assert!(validate_subtitle_appearance(&a).is_ok());
        a.primary_color = "white".into();
        assert!(validate_subtitle_appearance(&a).is_err());
        a = SubtitleAppearance::default();
        a.font_name = "bad,font".into();
        assert!(validate_subtitle_appearance(&a).is_err());
        a = SubtitleAppearance::default();
        a.alignment = 0;
        assert!(validate_subtitle_appearance(&a).is_err());
        a = SubtitleAppearance::default();
        a.font_size = 10;
        assert!(validate_subtitle_appearance(&a).is_err());
    }
}
