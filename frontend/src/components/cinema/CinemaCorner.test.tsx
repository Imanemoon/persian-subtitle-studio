import { fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { CinemaFact } from "../../content/cinema/types";
import { CINEMA_FACTS_BY_ID } from "../../content/cinema/facts";
import { CinemaCorner, CinemaCornerCard } from "./CinemaCorner";

const cinemaState = vi.hoisted(() => ({
  currentFact: null as CinemaFact | null,
  active: false,
}));

vi.mock("../../hooks/useCinemaCorner", () => ({
  useCinemaCorner: () => cinemaState,
}));

beforeEach(() => {
  cinemaState.currentFact = null;
  cinemaState.active = false;
});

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
    render(<CinemaCornerCard fact={makeFact()} />);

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

  it("shows title, year, category, fact and source without counts or countdown", () => {
    render(<CinemaCornerCard fact={makeFact()} />);

    const card = screen.getByTestId("cinema-corner");
    const content = screen.getByTestId("cinema-content");

    expect(within(content).getByText("عنوان آزمایشی فیلم")).toBeInTheDocument();
    expect(within(content).getByText(/Test Movie · ۲۰۲۴/)).toBeInTheDocument();
    expect(screen.getByText("جلوه‌های ویژه")).toBeInTheDocument();
    expect(screen.getByTestId("cinema-fact-text")).toHaveTextContent(
      "این یک فکت کوتاه",
    );
    expect(screen.getByText(/منبع: Test Publication/)).toBeInTheDocument();

    expect(screen.queryByText(/فکت بعدی/)).not.toBeInTheDocument();
    expect(screen.queryByText(/بعدی در/)).not.toBeInTheDocument();
    expect(screen.queryByText(/فکت\s*[۰-۹]+/)).not.toBeInTheDocument();
    expect(screen.queryByText(/[۰-۹]+\s*از\s*[۰-۹]+/)).not.toBeInTheDocument();
    expect(screen.queryByText(/از\s*[۰-۹]+\s*فکت/)).not.toBeInTheDocument();
    expect(screen.queryByRole("progressbar")).not.toBeInTheDocument();
    expect(screen.queryByTestId("cinema-progress")).not.toBeInTheDocument();
    expect(card.querySelector(".lucide-clock")).toBeNull();

    const titled = Array.from(card.querySelectorAll<HTMLElement>("[title]"));
    for (const element of titled) {
      expect(element.title).not.toMatch(/(فکت|از)\s*[۰-۹]+/);
    }
  });

  it("uses the fallback artwork with title and year when no poster exists", () => {
    render(<CinemaCornerCard fact={makeFact()} />);

    const poster = screen.getByTestId("cinema-poster");
    expect(screen.queryByRole("img")).not.toBeInTheDocument();
    expect(poster).toHaveTextContent("عنوان آزمایشی فیلم");
    expect(poster).toHaveTextContent("2024");
  });

  it("renders original local key art instead of a generic gradient placeholder", () => {
    const fact = CINEMA_FACTS_BY_ID.get("film-dune-part-two-2024");
    expect(fact).toBeDefined();
    render(<CinemaCornerCard fact={fact!} />);

    const poster = screen.getByTestId("cinema-poster");
    const art = within(poster).getByTestId("cinema-key-art");

    expect(poster).toHaveAttribute("data-artwork-motif", "desert");
    expect(art).toHaveAttribute("data-motif", "desert");
    expect(poster.querySelector("svg")).not.toBeNull();
    expect(poster.querySelector("image")).toBeNull();
    expect(poster.querySelector("img")).toBeNull();
    expect(poster).toHaveTextContent("تل‌ماسه: بخش دوم");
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
    render(<CinemaCornerCard fact={fact} />);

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
    render(<CinemaCornerCard fact={fact} />);

    expect(
      screen.getByRole("img", { name: "پوستر آزمایشی" }),
    ).toHaveAttribute("src", "/posters/test.webp");
  });

  it("renders the card content without an outer background or border frame", () => {
    render(<CinemaCornerCard fact={makeFact()} />);

    const card = screen.getByTestId("cinema-corner");
    expect(card.className).not.toMatch(/\bbg-/);
    expect(card.className).not.toMatch(/\bborder(-|$)/);
    expect(screen.getByTestId("cinema-poster")).toBeInTheDocument();
    expect(screen.getByTestId("cinema-fact-text")).toHaveTextContent(
      "این یک فکت کوتاه",
    );
  });

  it("renders the bottom dock without an extra frame, border or background", () => {
    cinemaState.currentFact = makeFact();
    cinemaState.active = true;
    render(<CinemaCorner />);

    const dock = screen.getByTestId("cinema-dock");
    expect(dock.className).not.toMatch(/\bbg-/);
    expect(dock.className).not.toMatch(/\bborder(-|$)/);
    expect(dock).toHaveClass("shrink-0");
    expect(dock).toContainElement(screen.getByTestId("cinema-corner"));
    expect(screen.getByTestId("cinema-fact-text")).toHaveTextContent(
      "این یک فکت کوتاه",
    );
  });

  it("returns no dock node while the task view is inactive", () => {
    cinemaState.currentFact = makeFact();
    cinemaState.active = false;
    render(<CinemaCorner />);

    expect(screen.queryByTestId("cinema-dock")).not.toBeInTheDocument();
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
});
