import { fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { CinemaFact } from "../../content/cinema/types";
import {
  CinemaCornerCard,
  formatCinemaCountdown,
} from "./CinemaCorner";

function makeFact(overrides: Partial<CinemaFact> = {}): CinemaFact {
  return {
    id: "film-test-2024",
    kind: "movie",
    title: "عنوان آزمایشی فیلم",
    originalTitle: "Test Movie",
    year: 2024,
    category: "visualEffects",
    fact: "این یک فکت کوتاه برای بررسی چیدمان کارت گوشهٔ سینما است و باید در چند خط خوانا بماند.",
    source: {
      publication: "Test Publication",
      title: "Test source title",
      url: "https://example.com/test-source",
    },
    ...overrides,
  };
}

describe("CinemaCornerCard", () => {
  it("renders RTL with the poster on the right and text on the left", () => {
    render(
      <CinemaCornerCard
        fact={makeFact()}
        seenCount={12}
        total={100}
        nextInMs={94_000}
      />,
    );

    const card = screen.getByTestId("cinema-corner");
    const poster = screen.getByTestId("cinema-poster");
    const content = screen.getByTestId("cinema-content");

    expect(card).toHaveAttribute("dir", "rtl");
    expect(poster).toHaveClass("shrink-0");
    expect(content).toHaveClass("min-w-0");
    expect(content).toHaveClass("flex-1");
    expect(
      poster.compareDocumentPosition(content) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
  });

  it("shows title, year, category, fact, count, source, and subtle countdown", () => {
    render(
      <CinemaCornerCard
        fact={makeFact()}
        seenCount={12}
        total={100}
        nextInMs={94_000}
      />,
    );

    const content = screen.getByTestId("cinema-content");
    expect(within(content).getByText("عنوان آزمایشی فیلم")).toBeInTheDocument();
    expect(within(content).getByText(/Test Movie · ۲۰۲۴/)).toBeInTheDocument();
    expect(screen.getByText("جلوه‌های ویژه")).toBeInTheDocument();
    expect(screen.getByTestId("cinema-fact-text")).toHaveTextContent(
      "این یک فکت کوتاه",
    );
    expect(screen.getByText(/فکت ۱۲ از ۱۰۰/)).toBeInTheDocument();
    expect(screen.getByText(/فکت بعدی در ۱:۳۴/)).toBeInTheDocument();
    expect(screen.getByText(/منبع: Test Publication/)).toBeInTheDocument();
  });

  it("uses the fallback artwork with title and year when no poster exists", () => {
    render(
      <CinemaCornerCard
        fact={makeFact()}
        seenCount={1}
        total={100}
        nextInMs={null}
      />,
    );

    const poster = screen.getByTestId("cinema-poster");
    expect(screen.queryByRole("img")).not.toBeInTheDocument();
    expect(poster).toHaveTextContent("عنوان آزمایشی فیلم");
    expect(poster).toHaveTextContent("2024");
  });

  it("never shows a broken image icon when a poster fails to load", () => {
    const fact = makeFact({
      poster: {
        src: "https://example.com/missing.jpg",
        alt: "پوستر آزمایشی",
        credit: "Test credit",
        license: "Test license",
      },
    });
    render(
      <CinemaCornerCard
        fact={fact}
        seenCount={1}
        total={100}
        nextInMs={null}
      />,
    );

    const image = screen.getByRole("img", { name: "پوستر آزمایشی" });
    fireEvent.error(image);

    expect(screen.queryByRole("img")).not.toBeInTheDocument();
    expect(screen.getByTestId("cinema-poster")).toHaveTextContent(
      "عنوان آزمایشی فیلم",
    );
  });

  it("renders a bundled poster when attribution is available", () => {
    const fact = makeFact({
      poster: {
        src: "/posters/test.webp",
        alt: "پوستر آزمایشی",
        credit: "Original artwork",
        license: "CC0",
      },
    });
    render(
      <CinemaCornerCard
        fact={fact}
        seenCount={1}
        total={100}
        nextInMs={null}
      />,
    );

    expect(
      screen.getByRole("img", { name: "پوستر آزمایشی" }),
    ).toHaveAttribute("src", "/posters/test.webp");
  });

  it("keeps long titles and facts inside the flexible text column", () => {
    const longTitle =
      "عنوان بسیار طولانی یک فیلم که برای بررسی شکستن خط و جلوگیری از سرریز در پنجرهٔ باریک نوشته شده است";
    const longFact =
      "این فکت عمداً طولانی است تا مشخص شود متن در ستون منعطف کارت می‌شکند و از قاب بیرون نمی‌زند. ".repeat(
        3,
      );
    render(
      <CinemaCornerCard
        fact={makeFact({ title: longTitle, fact: longFact })}
        seenCount={99}
        total={100}
        nextInMs={5_000}
      />,
    );

    const content = screen.getByTestId("cinema-content");
    const title = within(content).getByText(longTitle);
    const fact = within(content).getByTestId("cinema-fact-text");
    expect(title).toHaveAttribute("title", longTitle);
    expect(title).toHaveClass("break-words");
    expect(fact).toHaveClass("break-words");
    expect(fact).toHaveTextContent("این فکت عمداً طولانی است");
    expect(content).toHaveClass("min-w-0");
  });

  it("formats countdown values in Persian digits without going negative", () => {
    expect(formatCinemaCountdown(94_000)).toBe("۱:۳۴");
    expect(formatCinemaCountdown(120_000)).toBe("۲:۰۰");
    expect(formatCinemaCountdown(1)).toBe("۰:۰۱");
    expect(formatCinemaCountdown(0)).toBe("۰:۰۰");
    expect(formatCinemaCountdown(-5_000)).toBe("۰:۰۰");
  });
});
