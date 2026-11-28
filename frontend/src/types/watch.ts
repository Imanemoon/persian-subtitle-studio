/**
 * انواع Watch Folder — قرینهٔ بک‌اند `src-tauri/src/watch.rs`.
 * پیکربندی فقط با setWatchFolderConfig ذخیره می‌شود (نویسندهٔ واحد بک‌اند).
 */

export type WatchedFileState =
  | "waiting"
  | "ready"
  | "submitted"
  | "alreadyProcessed"
  | "inaccessible";

export interface WatchedFileInfo {
  name: string;
  path: string;
  size: number;
  stablePolls: number;
  state: WatchedFileState;
}

/** وضعیت نظارت — پیکربندی از دیسک، وضعیت زنده از thread نظارت */
export interface WatchStatus {
  /** انتخاب صریح کاربر (پیکربندی ماندگار) */
  enabled: boolean;
  /** حلقهٔ نظارت واقعاً در جریان است؟ */
  active: boolean;
  folder?: string;
  pollIntervalSecs: number;
  lastScanMs?: number;
  lastError?: string;
  /** ارسال موفق در این سشن */
  submittedCount: number;
  files: WatchedFileInfo[];
}

/** ورودی ذخیرهٔ پیکربندی — بک‌اند اعتبارسنجی/کلامپ می‌کند */
export interface WatchConfigInput {
  enabled: boolean;
  folder?: string | null;
  pollIntervalSecs?: number;
}
