import { describe, expect, it } from "vitest";
import { dedupePaths, describeRejectedItems } from "./home";

describe("dedupePaths", () => {
  it("keeps the first path and drops Windows case/separator duplicates", () => {
    const result = dedupePaths([
      "C:\\Media\\Film.mkv",
      "c:/media/film.mkv",
      "C:\\Media\\Other.mp4",
    ]);
    expect(result.unique).toEqual([
      "C:\\Media\\Film.mkv",
      "C:\\Media\\Other.mp4",
    ]);
    expect(result.duplicates).toBe(1);
  });

  it("ignores empty paths instead of creating a phantom video", () => {
    const result = dedupePaths(["", "   ", "C:\\Media\\A.mkv"]);
    expect(result.unique).toEqual(["C:\\Media\\A.mkv"]);
    expect(result.duplicates).toBe(0);
  });
});

describe("describeRejectedItems", () => {
  it("reports readable names and reasons, limited for compact feedback", () => {
    const details = describeRejectedItems(
      [
        { path: "C:\\Media\\notes.txt", reason: "فرمت پشتیبانی نمی‌شود" },
        { path: "C:\\Media\\cover.jpg", reason: "فرمت پشتیبانی نمی‌شود" },
        { path: "C:\\Media\\clip.mkv", reason: "این مورد روی دیسک پیدا نشد" },
      ],
      2,
    );
    expect(details).toEqual([
      "notes.txt — فرمت پشتیبانی نمی‌شود",
      "cover.jpg — فرمت پشتیبانی نمی‌شود",
    ]);
  });
});
