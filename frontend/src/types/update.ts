/**
 * انواع بررسی به‌روزرسانی — قرینهٔ بک‌اند `src-tauri/src/update.rs`.
 * فقط اطلاع‌رسانی: هیچ دانلود/نصب خودکاری وجود ندارد.
 */

export type UpdateStatus = "upToDate" | "updateAvailable" | "noReleases" | "failed";

export interface UpdateState {
  currentVersion: string;
  status: UpdateStatus;
  latestVersion?: string;
  /** پیوند صفحهٔ انتشار — همیشه از allowlist رسمی بک‌اند */
  releasePageUrl?: string;
  /** زمان انتشار ریلیز (epoch ms) */
  publishedAtMs?: number;
  /** یادداشت انتشار به‌صورت متن سادهٔ سقف‌دار — هرگز HTML نیست */
  releaseNotes?: string;
  /** آخرین بررسی موفق (epoch ms) — شکست‌ها cooldown نمی‌سازند */
  lastCheckedMs?: number;
  error?: string;
}
