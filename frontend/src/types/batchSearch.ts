/** قرینهٔ structهای batch_search.rs — جست‌وجوی گروهی زیرنویس. */

export type BatchKind = "series" | "movieCollection" | "unrelated";

export interface BatchSearchTarget {
  videoPath: string;
  videoFileName: string;
  title: string;
  isEpisode: boolean;
  season?: number | null;
  episode?: number | null;
  query: string;
}

export interface BatchSearchPlan {
  kind: BatchKind;
  title: string;
  total: number;
  seasons: number[];
  targets: BatchSearchTarget[];
  availableProviders: string[];
  canBatchSearch: boolean;
}

/** پیشنهاد یکجای جست‌وجوی گروهی — قرینهٔ GroupSearchPlan در بک‌اند */
export interface GroupSearchPlan {
  kind: BatchKind;
  title: string;
  total: number;
  seasons: number[];
  query?: string | null;
  confident: boolean;
}

export interface BatchSearchCandidate {
  provider: string;
  resultId: string;
  title?: string | null;
  season?: number | null;
  episode?: number | null;
  release?: string | null;
  format?: string | null;
  language?: string | null;
  votes?: number | null;
  rating?: number | null;
  notes?: string | null;
  score: number;
  confident: boolean;
}

export type BatchSearchItemStatus =
  | "pending"
  | "matched"
  | "ambiguous"
  | "needsReview"
  | "noResults"
  | "failed"
  | "cancelled";

export interface BatchSearchProviderReport {
  provider: string;
  resultsCount: number;
  error?: string | null;
  errorKind?: string | null;
}

export interface BatchSearchItemResult {
  videoPath: string;
  videoFileName: string;
  title: string;
  query: string;
  isEpisode: boolean;
  season?: number | null;
  episode?: number | null;
  status: BatchSearchItemStatus;
  candidates: BatchSearchCandidate[];
  providerReports: BatchSearchProviderReport[];
  message?: string | null;
}

export interface BatchSearchResult {
  searchId: string;
  kind: BatchKind;
  title: string;
  total: number;
  completed: number;
  running: boolean;
  cancelled: boolean;
  availableProviders: string[];
  items: BatchSearchItemResult[];
  durationMs: number;
}

export interface BatchSearchItemEvent {
  searchId: string;
  item: BatchSearchItemResult;
  completed: number;
  total: number;
}

export type BatchSearchApplyStatus =
  | "attached"
  | "conflict"
  | "rejected"
  | "failed";

export interface BatchSearchApplyResult {
  videoPath: string;
  videoFileName: string;
  provider: string;
  resultId: string;
  status: BatchSearchApplyStatus;
  outputPath?: string | null;
  sourceLabel?: string | null;
  reason?: string | null;
}
