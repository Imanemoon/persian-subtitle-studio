import { fileBaseName, folderBaseName, pathKey } from "./videoFiles";
import { formatNumber } from "./format";
import type {
  PipelineCounts,
  PipelineItemSnapshot,
  PipelineStatus,
} from "../types/pipeline";

/** هویت قسمتِ استخراج‌شده از نام فایل — فقط الگوهای قابل‌اعتماد. */
export interface EpisodeIdentity {
  showName: string;
  season: number | null;
  episode: number;
  /** کلید گروه‌بندی: پوشه + عنوان + فصل */
  key: string;
}

export interface SeriesEpisode {
  item: PipelineItemSnapshot;
  identity: EpisodeIdentity;
}

export type ResultGroup =
  | {
      kind: "series";
      key: string;
      showName: string;
      season: number | null;
      episodes: SeriesEpisode[];
    }
  | {
      kind: "single";
      key: string;
      item: PipelineItemSnapshot;
      identity: EpisodeIdentity | null;
    };

const SUBTITLE_EXTENSIONS = new Set(["srt", "ass", "ssa", "vtt", "sub"]);

function stemOf(fileName: string): string {
  const dot = fileName.lastIndexOf(".");
  return dot > 0 ? fileName.slice(0, dot) : fileName;
}

function parentDir(path: string): string {
  const normalized = path.replace(/\\/g, "/");
  const slash = normalized.lastIndexOf("/");
  return slash > 0 ? normalized.slice(0, slash) : "";
}

function cleanShowName(raw: string): string {
  const cleaned = raw
    .replace(/\[[^\]]*\]/g, " ")
    .replace(/\{[^}]*\}/g, " ")
    .replace(/[._]+/g, " ")
    .replace(/\s+/g, " ")
    .replace(/^[\s\-–—]+|[\s\-–—]+$/g, "")
    .trim();
  if (!cleaned) return "";
  if (/^\d+$/.test(cleaned)) return "";
  if (/^(?:season|فصل|s)\s*\d{1,2}$/i.test(cleaned)) return "";
  return cleaned;
}

function parseSeasonFromFolder(folder: string): number | null {
  if (!folder) return null;
  const named = folder.match(/(?:^|[.\s_-])(?:season|فصل)[\s._-]*(\d{1,2})(?!\d)/i);
  if (named) return Number(named[1]);
  const compact = folder.match(/(?:^|[.\s_-])s(\d{1,2})(?!\d)/i);
  return compact ? Number(compact[1]) : null;
}

/**
 * استخراج هویت قسمت از نام فایل. الگوهای پشتیبانی‌شده:
 * `S01E02`، `1x02` و شمارهٔ قسمتِ ابتدای نام (`01. Show`).
 * هر نامی که مطمئن نباشد، null برمی‌گرداند و به‌صورت نتیجهٔ تکی نمایش داده می‌شود.
 */
export function parseEpisodeIdentity(
  item: PipelineItemSnapshot,
): EpisodeIdentity | null {
  const fileName = fileBaseName(item.videoPath);
  const stem = stemOf(fileName);
  let prefix = "";
  let season: number | null = null;
  let episode: number | null = null;

  const se = stem.match(/[sS](\d{1,2})[\s._-]*[eE](\d{1,3})(?!\d)/);
  if (se && se.index !== undefined) {
    prefix = stem.slice(0, se.index);
    season = Number(se[1]);
    episode = Number(se[2]);
  } else {
    const x = stem.match(/(?:^|[\s._\-[])(\d{1,2})[xX](\d{1,3})(?!\d)/);
    if (x && x.index !== undefined) {
      prefix = stem.slice(0, x.index);
      season = Number(x[1]);
      episode = Number(x[2]);
    } else {
      const leading = stem.match(/^(\d{1,3})[.\s_-]+(.+)$/);
      if (leading) {
        episode = Number(leading[1]);
        prefix = leading[2];
        season = parseSeasonFromFolder(folderBaseName(parentDir(item.videoPath)));
      }
    }
  }

  if (episode === null || !Number.isInteger(episode) || episode <= 0) return null;

  const folder = folderBaseName(parentDir(item.videoPath));
  let showName = cleanShowName(prefix);
  if (!showName) showName = cleanShowName(folder);
  if (!showName) return null;
  if (season === null) season = parseSeasonFromFolder(folder);

  return {
    showName,
    season,
    episode,
    key: `${pathKey(parentDir(item.videoPath))}|${showName.toLocaleLowerCase()}|${season ?? ""}`,
  };
}

/** گروه‌بندی نتایج برای سریال‌های چندقسمتی؛ موارد ناشناخته تکی می‌مانند. */
export function groupResultItems(items: PipelineItemSnapshot[]): ResultGroup[] {
  const parsed = items.map((item) => ({
    item,
    identity: parseEpisodeIdentity(item),
  }));
  const buckets = new Map<
    string,
    { showName: string; season: number | null; episodes: SeriesEpisode[] }
  >();

  for (const entry of parsed) {
    if (!entry.identity) continue;
    const existing = buckets.get(entry.identity.key);
    if (existing) {
      existing.episodes.push({ item: entry.item, identity: entry.identity });
    } else {
      buckets.set(entry.identity.key, {
        showName: entry.identity.showName,
        season: entry.identity.season,
        episodes: [{ item: entry.item, identity: entry.identity }],
      });
    }
  }

  const groupable = new Set(
    [...buckets.entries()]
      .filter(([, bucket]) => bucket.episodes.length >= 2)
      .map(([key]) => key),
  );
  const emitted = new Set<string>();
  const groups: ResultGroup[] = [];

  for (const entry of parsed) {
    if (entry.identity && groupable.has(entry.identity.key)) {
      if (emitted.has(entry.identity.key)) continue;
      emitted.add(entry.identity.key);
      const bucket = buckets.get(entry.identity.key)!;
      const episodes = [...bucket.episodes].sort((a, b) => {
        const byEpisode = a.identity.episode - b.identity.episode;
        if (byEpisode !== 0) return byEpisode;
        return a.item.videoFileName.localeCompare(b.item.videoFileName);
      });
      groups.push({
        kind: "series",
        key: entry.identity.key,
        showName: bucket.showName,
        season: bucket.season,
        episodes,
      });
      continue;
    }
    groups.push({
      kind: "single",
      key: `single:${pathKey(entry.item.videoPath)}`,
      item: entry.item,
      identity: entry.identity,
    });
  }

  return groups;
}

/** برچسب خوانای قسمت برای ردیف‌های گروه‌بندی‌شده. */
export function episodeLabel(identity: EpisodeIdentity): string {
  return `قسمت ${formatNumber(identity.episode)}`;
}

export function seasonLabel(season: number | null): string {
  return season === null ? "مجموعه" : `فصل ${formatNumber(season)}`;
}

export type CompletionTone = "success" | "warn" | "danger" | "neutral";

/** خلاصهٔ یک‌خطی پایان پردازش — بدون مدت‌زمان و بدون تکرار تعداد کل. */
export function completionOverview(
  status: PipelineStatus,
  counts: PipelineCounts,
): { title: string; description: string; tone: CompletionTone } {
  const ready = counts.synced + counts.softsubbed + counts.alreadySynced;
  const hardsub = counts.hardsubbed;
  const attention =
    counts.failed +
    counts.needsReview +
    counts.unchangedLowQuality +
    counts.conflicts +
    counts.needsApiKey +
    counts.keyStoreUnavailable +
    counts.skipped;

  if (status === "cancelled") {
    return {
      title: "پردازش متوقف شد",
      description:
        ready > 0 || hardsub > 0
          ? "موارد آماده‌شده و تشخیص‌داده‌شده حفظ شدند؛ بقیهٔ ویدیوها بدون تغییر ماندند."
          : "هیچ ویدیویی آماده نشد؛ فایل‌ها بدون تغییر ماندند.",
      tone: "neutral",
    };
  }
  if (status === "failed") {
    return {
      title: "پردازش کامل نشد",
      description: "جزئیات خطا در گزارش پردازش ثبت شده است.",
      tone: "danger",
    };
  }
  if (hardsub > 0 && ready === 0 && attention === 0) {
    return {
      title: "هاردساب در ویدیوها پیدا شد",
      description: `${formatNumber(hardsub)} ویدیو هاردساب دارد؛ این زیرنویس‌ها در پیکسل‌های تصویر حک شده‌اند و قابل غیرفعال‌کردن یا تغییر نیستند. فایل اصلی دست‌نخورده است.`,
      tone: "warn",
    };
  }
  if (ready > 0 && attention === 0 && hardsub === 0) {
    return {
      title: "همه‌چیز آماده است",
      description: "همهٔ ویدیوها بدون خطا آماده یا سینک شدند.",
      tone: "success",
    };
  }
  if ((ready > 0 || hardsub > 0) && attention === 0) {
    return {
      title: "بخشی از ویدیوها آماده است",
      description: `${formatNumber(ready)} ویدیو آماده و ${formatNumber(hardsub)} ویدیو دارای هاردساب است؛ فایل اصلی هیچ‌کدام تغییر نکرده است.`,
      tone: "warn",
    };
  }
  if (ready > 0 || hardsub > 0) {
    return {
      title: "بخشی از ویدیوها آماده است",
      description:
        hardsub > 0
          ? `${formatNumber(hardsub)} ویدیو دارای هاردساب و ${formatNumber(attention)} مورد نیازمند بررسی است؛ جزئیات در فهرست پایین آمده است.`
          : `${formatNumber(ready)} ویدیو آماده و ${formatNumber(attention)} مورد نیازمند بررسی است؛ جزئیات در فهرست پایین آمده است.`,
      tone: "warn",
    };
  }
  if (attention > 0) {
    return {
      title: "نتیجه‌ای برای پخش آماده نیست",
      description: "ویدیوها بدون تغییر باقی ماندند؛ جزئیات در گزارش پردازش ثبت شده است.",
      tone: "warn",
    };
  }
  return {
    title: "پردازش تمام شد",
    description: "هیچ ویدیویی برای پردازش پیدا نشد.",
    tone: "neutral",
  };
}
function isSubtitlePath(path: string | null | undefined): path is string {
  if (!path) return false;
  const name = fileBaseName(path);
  const dot = name.lastIndexOf(".");
  if (dot <= 0) return false;
  return SUBTITLE_EXTENSIONS.has(name.slice(dot + 1).toLowerCase());
}

/** مسیر زیرنویس موجود برای یک نتیجه — فقط اگر واقعاً sidecar داشته باشیم. */
export function existingSubtitlePath(item: PipelineItemSnapshot): string | null {
  if (item.outcome?.kind === "synced" && isSubtitlePath(item.outcome.outputPath)) {
    return item.outcome.outputPath;
  }
  if (
    item.outcome?.kind === "subtitleImported" &&
    isSubtitlePath(item.outcome.outputPath)
  ) {
    return item.outcome.outputPath;
  }
  if (item.outcome?.kind === "alreadySynced") {
    if (isSubtitlePath(item.placedPath)) return item.placedPath;
    const sidecar = item.validSidecarPaths?.find(isSubtitlePath);
    if (sidecar) return sidecar;
  }
  return null;
}

/** مسیر `<base>.fa.srt` که استخراج زیرنویس آن را می‌سازد. */
export function faSidecarPath(videoPath: string): string {
  const name = fileBaseName(videoPath);
  const stem = stemOf(name);
  const cut = videoPath.length - name.length;
  return `${videoPath.slice(0, cut)}${stem}.fa.srt`;
}

export type SubtitleAccess =
  | { kind: "open"; path: string }
  | { kind: "extract"; videoPath: string; targetPath: string };

/**
 * اقدام زیرنویسِ معتبر برای یک نتیجه:
 * sidecar موجود → نمایش در Explorer؛ SoftSub بدون sidecar → استخراج.
 */
export function subtitleAccess(item: PipelineItemSnapshot): SubtitleAccess | null {
  const existing = existingSubtitlePath(item);
  if (existing) return { kind: "open", path: existing };
  if (item.outcome?.kind === "softSubbed") {
    return {
      kind: "extract",
      videoPath: item.videoPath,
      targetPath: faSidecarPath(item.videoPath),
    };
  }
  return null;
}

/** مسیر بهترین خروجی برای «محل ذخیره» — بدون نمایش مسیر workspace. */
export function resultLocationPath(item: PipelineItemSnapshot): string | null {
  switch (item.outcome?.kind) {
    case "synced":
      return item.outcome.outputPath;
    case "softSubbed":
      return item.outcome.videoPath;
    case "subtitleImported":
      return item.outcome.outputPath;
    case "alreadySynced":
      return (
        existingSubtitlePath(item) ??
        item.placedPath ??
        item.videoPath
      );
    case "hardsubbed":
      return item.videoPath;
    default:
      return null;
  }
}
