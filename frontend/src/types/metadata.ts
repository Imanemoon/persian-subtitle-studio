/** انواع تشخیص زودهنگام عنوان/پوستر — قرینه media_metadata.rs */

export type MediaKind = "movie" | "series" | "unknown";

export interface MediaIdentity {
  title: string;
  kind: MediaKind;
  year?: number;
  season?: number;
  episodeCount: number;
  episodeMin?: number;
  episodeMax?: number;
  /** پوستر محلی کنار ویدیو (data URL) در صورت وجود */
  posterDataUrl?: string;
  titleSource: string;
}

export interface MediaPoster {
  available: boolean;
  posterDataUrl?: string;
  source: string;
  matchedTitle?: string;
  year?: number;
  message?: string;
}
