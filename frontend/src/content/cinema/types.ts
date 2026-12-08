/** دسته‌بندی نمایشی فکت‌های گوشهٔ سینما — برچسب فارسی در categories.ts است. */
export type CinemaFactCategory =
  | "behindTheScenes"
  | "acting"
  | "directing"
  | "visualEffects"
  | "music"
  | "hiddenDetails"
  | "production"
  | "awards";

export type CinemaFactKind = "movie" | "series";

/**
 * منبع فکت — عنوان مطلب، ناشر و نشانی قابل بازبینی.
 * هر فکت فقط با منبعی منتشر می‌شود که محتوای آن واقعاً همان ادعا را پوشش دهد.
 */
export interface CinemaFactSource {
  publication: string;
  title: string;
  url: string;
}

/**
 * پوستر اختیاری با حق استفادهٔ مستند.
 * در کتابخانهٔ فعلی هیچ پوستر دارای حق انتشار بسته‌بندی نشده است؛ همهٔ
 * کارت‌ها از طرح جایگزین محلی استفاده می‌کنند. این فیلد برای افزودن
 * دارایی‌های دارای مجوز در آینده نگه داشته شده است.
 */
export interface CinemaPosterAsset {
  src: string;
  alt: string;
  credit: string;
  license: string;
}

export interface CinemaFact {
  /** شناسهٔ پایدار — برای ماندگاری چرخه بین اجراها نباید تغییر کند. */
  id: string;
  kind: CinemaFactKind;
  /** عنوان فارسی برای رابط کاربری. */
  title: string;
  originalTitle: string;
  year: number;
  category: CinemaFactCategory;
  /** متن کوتاه و خوانا؛ بدون اسپویل مهم. */
  fact: string;
  source: CinemaFactSource;
  /** فقط فکت‌هایی که اسپویل معنادار دارند علامت می‌خورند و پیش‌فرض حذف می‌شوند. */
  spoiler?: boolean;
  poster?: CinemaPosterAsset;
}
