import { fileBaseName, pathKey } from "./videoFiles";

/** حذف تکراری‌ها با مقایسهٔ مسیر ویندوز (بی‌حساس به بزرگی/کوچکی و جداکننده). */
export function dedupePaths(paths: string[]): {
  unique: string[];
  duplicates: number;
} {
  const seen = new Set<string>();
  const unique: string[] = [];
  let duplicates = 0;
  for (const path of paths) {
    if (path.trim().length === 0) continue;
    const key = pathKey(path);
    if (key.length === 0) continue;
    if (seen.has(key)) {
      duplicates += 1;
      continue;
    }
    seen.add(key);
    unique.push(path);
  }
  return { unique, duplicates };
}

/** توضیح کوتاه و انسانی برای موارد ردشده — نام فایل/پوشه + دلیل. */
export function describeRejectedItems(
  items: Array<{ path: string; reason: string }>,
  limit = 3,
): string[] {
  return items.slice(0, limit).map((item) => {
    const name = fileBaseName(item.path) || item.path;
    return `${name} — ${item.reason}`;
  });
}
