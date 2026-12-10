/**
 * سیاست واحد نمایش اعداد در کل رابط کاربری.
 *
 * زبان و چیدمان فارسی/RTL می‌ماند، اما همهٔ ارقام نمایش‌داده‌شده باید
 * لاتین (0-9) باشند. این فایل تنها مرجع تبدیل اعداد است؛ هیچ کامپوننتی
 * نباید مستقیماً ارقام فارسی بسازد.
 */

const PERSIAN_DIGITS = "۰۱۲۳۴۵۶۷۸۹";
const ARABIC_INDIC_DIGITS = "٠١٢٣٤٥٦٧٨٩";

/** تبدیل ارقام فارسی/عربی-هندی به لاتین؛ بقیهٔ متن دست‌نخورده می‌ماند. */
export function toWesternDigits(text: string): string {
  return text.replace(/[۰-۹٠-٩]/g, (digit) => {
    const persian = PERSIAN_DIGITS.indexOf(digit);
    if (persian >= 0) return String(persian);
    return String(ARABIC_INDIC_DIGITS.indexOf(digit));
  });
}

/** قالب‌بندی عدد با ارقام لاتین و جداکنندهٔ فارسی. */
export function formatNumber(value: number | string): string {
  const numeric = Number(value);
  if (!Number.isFinite(numeric)) return String(value);
  return new Intl.NumberFormat("fa-IR-u-nu-latn").format(numeric);
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0";
  const units = ["بایت", "کیلوبایت", "مگابایت", "گیگابایت", "ترابایت"];
  let value = bytes;
  let i = 0;
  while (value >= 1024 && i < units.length - 1) {
    value /= 1024;
    i += 1;
  }
  const rounded = i === 0 || value >= 100 ? Math.round(value) : Math.round(value * 10) / 10;
  return `${formatNumber(rounded)} ${units[i]}`;
}

export function formatDuration(ms: number): string {
  if (ms < 1000) return `${formatNumber(ms)} میلی‌ثانیه`;
  const seconds = ms / 1000;
  if (seconds < 60) return `${formatNumber(Math.round(seconds * 10) / 10)} ثانیه`;
  const minutes = Math.floor(seconds / 60);
  const rest = Math.round(seconds % 60);
  return `${formatNumber(minutes)} دقیقه و ${formatNumber(rest)} ثانیه`;
}

export function formatTimestamp(ms: number | null): string {
  if (!ms) return "—";
  return new Date(ms).toLocaleString("fa-IR-u-nu-latn", {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  });
}
