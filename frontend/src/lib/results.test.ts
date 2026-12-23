import { describe, expect, it } from "vitest";
import type {
  PipelineCounts,
  PipelineItemSnapshot,
} from "../types/pipeline";
import {
  completionOverview,
  episodeLabel,
  faSidecarPath,
  groupResultItems,
  parseEpisodeIdentity,
  resultLocationPath,
  subtitleAccess,
} from "./results";

function item(
  videoPath: string,
  patch: Partial<PipelineItemSnapshot> = {},
): PipelineItemSnapshot {
  return {
    videoPath,
    videoFileName: videoPath.split("\\").pop()!,
    stage: "done",
    stageStatus: { kind: "done" },
    finalized: true,
    outcome: null,
    ...patch,
  };
}

function counts(overrides: Partial<PipelineCounts> = {}): PipelineCounts {
  return {
    analyzed: 0,
    extracted: 0,
    downloaded: 0,
    archivesPlaced: 0,
    synced: 0,
    softsubbed: 0,
    hardsubbed: 0,
    unchangedLowQuality: 0,
    needsReview: 0,
    providerDownloaded: 0,
    alreadySynced: 0,
    conflicts: 0,
    needsApiKey: 0,
    keyStoreUnavailable: 0,
    skipped: 0,
    failed: 0,
    decisionsPending: 0,
    ...overrides,
  };
}

describe("parseEpisodeIdentity", () => {
  it("parses SxxEyy and keeps show/season metadata", () => {
    const identity = parseEpisodeIdentity(
      item("C:\\Media\\Season 01\\Show.Name.S01E02.1080p.mkv"),
    );
    expect(identity).toMatchObject({
      showName: "Show Name",
      season: 1,
      episode: 2,
    });
    expect(episodeLabel(identity!)).toBe("قسمت 2");
  });

  it("parses 1x02 and leading episode names", () => {
    expect(
      parseEpisodeIdentity(item("C:\\Media\\Show.2x05.mkv")),
    ).toMatchObject({ showName: "Show", season: 2, episode: 5 });
    expect(
      parseEpisodeIdentity(
        item("C:\\Media\\Odd Taxi\\Season 2\\01. Odd Taxi [@Anime].mkv"),
      ),
    ).toMatchObject({ showName: "Odd Taxi", season: 2, episode: 1 });
  });

  it("returns null for unknown movie names and malformed markers", () => {
    expect(parseEpisodeIdentity(item("C:\\Media\\Inception.2010.mkv"))).toBeNull();
    expect(parseEpisodeIdentity(item("C:\\Media\\random.video.mkv"))).toBeNull();
    expect(parseEpisodeIdentity(item("C:\\Media\\S01E00.mkv"))).toBeNull();
  });
});

describe("groupResultItems", () => {
  it("groups series episodes, sorts them, and leaves movies single", () => {
    const items = [
      item("C:\\Media\\Show.S01E03.mkv"),
      item("C:\\Media\\Inception.2010.mkv"),
      item("C:\\Media\\Show.S01E01.mkv"),
      item("C:\\Media\\Show.S01E02.mkv"),
    ];
    const groups = groupResultItems(items);
    expect(groups).toHaveLength(2);
    const series = groups[0];
    expect(series.kind).toBe("series");
    if (series.kind === "series") {
      expect(series.showName).toBe("Show");
      expect(series.season).toBe(1);
      expect(series.episodes.map((entry) => entry.identity.episode)).toEqual([
        1, 2, 3,
      ]);
    }
    expect(groups[1]).toMatchObject({
      kind: "single",
      item: { videoFileName: "Inception.2010.mkv" },
    });
  });

  it("keeps a lone episode or unknown names as individual results", () => {
    const items = [
      item("C:\\Media\\Show.S01E01.mkv"),
      item("C:\\Media\\Some.Movie.mkv"),
    ];
    const groups = groupResultItems(items);
    expect(groups.every((group) => group.kind === "single")).toBe(true);
  });
});

describe("completionOverview", () => {
  it("celebrates a clean success without exposing duration or total repeats", () => {
    const overview = completionOverview(
      "completed",
      counts({ synced: 3, softsubbed: 1 }),
    );
    expect(overview.title).toBe("همه‌چیز آماده است");
    expect(overview.tone).toBe("success");
    expect(overview.description).not.toMatch(/ثانیه|دقیقه/);
  });

  it("treats a detected burned-in subtitle as complete without further action", () => {
    const overview = completionOverview("completed", counts({ hardsubbed: 2 }));
    expect(overview.title).toBe("زیرنویس در تصویر پیدا شد");
    expect(overview.description).toContain("2 ویدیو");
    expect(overview.tone).toBe("success");
  });

  it("distinguishes partial, failed, and cancelled runs", () => {
    expect(
      completionOverview("completed", counts({ synced: 2, failed: 1 })).title,
    ).toBe("بخشی از ویدیوها آماده است");
    expect(completionOverview("failed", counts({ failed: 2 })).tone).toBe("danger");
    expect(completionOverview("cancelled", counts({ synced: 1 })).title).toBe(
      "پردازش متوقف شد",
    );
  });
});

describe("subtitle and location actions", () => {
  it("opens an existing sidecar and only extracts when SoftSub has no sidecar", () => {
    const synced = item("C:\\Media\\Show.S01E01.mkv", {
      outcome: {
        kind: "synced",
        outputPath: "C:\\Media\\Show.S01E01.fa.synced.srt",
      },
    });
    expect(subtitleAccess(synced)).toEqual({
      kind: "open",
      path: "C:\\Media\\Show.S01E01.fa.synced.srt",
    });

    const softSub = item("C:\\Media\\Movie.mkv", {
      outcome: { kind: "softSubbed", videoPath: "C:\\Media\\Movie.mkv" },
    });
    expect(subtitleAccess(softSub)).toEqual({
      kind: "extract",
      videoPath: "C:\\Media\\Movie.mkv",
      targetPath: "C:\\Media\\Movie.fa.srt",
    });
    expect(faSidecarPath("C:\\Media\\Movie.mkv")).toBe("C:\\Media\\Movie.fa.srt");
  });

  it("opens a directly imported subtitle using the exact video filename", () => {
    const imported = item("C:\\Media\\Episode.mkv", {
      outcome: {
        kind: "subtitleImported",
        outputPath: "C:\\Media\\Episode.srt",
      },
    });
    expect(subtitleAccess(imported)).toEqual({
      kind: "open",
      path: "C:\\Media\\Episode.srt",
    });
    expect(resultLocationPath(imported)).toBe("C:\\Media\\Episode.srt");
  });

  it("returns no subtitle action for failed results", () => {
    expect(
      subtitleAccess(item("C:\\Media\\Failed.mkv", {
        outcome: { kind: "failed", reason: "x" },
      })),
    ).toBeNull();
  });

  it("chooses the existing subtitle for the output location", () => {
    const synced = item("C:\\Media\\Show.mkv", {
      outcome: {
        kind: "synced",
        outputPath: "C:\\Media\\Show.fa.synced.srt",
      },
    });
    expect(resultLocationPath(synced)).toBe("C:\\Media\\Show.fa.synced.srt");
    expect(
      resultLocationPath(item("C:\\Media\\Movie.mkv", {
        outcome: { kind: "softSubbed", videoPath: "C:\\Media\\Movie.mkv" },
      })),
    ).toBe("C:\\Media\\Movie.mkv");
  });
});
