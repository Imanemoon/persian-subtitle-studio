/**
 * انواع به‌روزرسانی برنامه — قرینهٔ `src-tauri/src/update.rs`.
 * اعداد و وضعیت‌ها فقط از بک‌اند می‌آیند.
 */

export type UpdateStatus = "upToDate" | "updateAvailable" | "noReleases" | "failed";

export interface UpdateInstallerAsset {
  assetName: string;
  downloadUrl: string;
  checksumUrl: string;
  sizeBytes?: number;
}

export interface UpdateState {
  currentVersion: string;
  status: UpdateStatus;
  latestVersion?: string;
  releasePageUrl?: string;
  publishedAtMs?: number;
  releaseNotes?: string;
  installer?: UpdateInstallerAsset;
  lastCheckedMs?: number;
  error?: string;
}

export type UpdateInstallStatus =
  | "idle"
  | "downloading"
  | "verifying"
  | "launching"
  | "launched"
  | "failed"
  | "cancelled";

export interface UpdateInstallState {
  status: UpdateInstallStatus;
  downloadedBytes: number;
  totalBytes?: number;
  percent: number;
  message?: string;
}
