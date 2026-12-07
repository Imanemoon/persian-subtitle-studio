import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { Header } from "./Header";
import type { PageId } from "../types";

const focusState = vi.hoisted(() => ({
  focus: null as "pipeline" | "hardsub" | null,
  setFocus: vi.fn(),
}));

vi.mock("../hooks/useUpdater", () => ({
  useUpdater: () => ({
    state: null,
    checking: false,
    actionError: null,
    manualCheck: vi.fn(),
    openReleasePage: vi.fn(),
  }),
}));

vi.mock("../hooks/useTaskFocus", () => ({
  useTaskFocus: () => ({
    focus: focusState.focus,
    setFocus: focusState.setFocus,
  }),
}));

beforeEach(() => {
  focusState.focus = null;
  focusState.setFocus.mockReset();
});

describe("Header global navigation", () => {
  it("offers Home from every section and marks the active destination", () => {
    const onNavigate = vi.fn();
    const { rerender } = render(
      <Header onNavigate={onNavigate} page="settings" />,
    );

    expect(screen.getByRole("button", { name: "خانه" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "تنظیمات" })).toHaveAttribute(
      "aria-current",
      "page",
    );

    fireEvent.click(screen.getByRole("button", { name: "خانه" }));
    expect(onNavigate).toHaveBeenCalledWith("home");

    const destinations: Array<[PageId, string]> = [
      ["history", "تاریخچهٔ پردازش"],
      ["editor", "ویرایشگر زیرنویس"],
      ["settings", "تنظیمات"],
    ];
    for (const [page, label] of destinations) {
      rerender(<Header onNavigate={onNavigate} page={page} />);
      expect(screen.getByRole("button", { name: label })).toHaveAttribute(
        "aria-current",
        "page",
      );
      fireEvent.click(screen.getByRole("button", { name: label }));
      expect(onNavigate).toHaveBeenCalledWith(page);
    }
  });

  it("keeps the brand as a Home shortcut and the destination state visible", () => {
    const onNavigate = vi.fn();
    render(<Header onNavigate={onNavigate} page="history" />);

    fireEvent.click(screen.getByRole("button", { name: /SubSync Studio/ }));
    expect(onNavigate).toHaveBeenCalledWith("home");
    expect(
      screen.getByRole("button", { name: "تاریخچهٔ پردازش" }),
    ).toHaveAttribute("aria-current", "page");
  });

  it("leaves a Home task view without cancelling the background task", () => {
    focusState.focus = "pipeline";
    const onNavigate = vi.fn();
    render(<Header onNavigate={onNavigate} page="home" />);

    fireEvent.click(screen.getByRole("button", { name: "خانه" }));
    expect(focusState.setFocus).toHaveBeenCalledWith(null);
    expect(onNavigate).toHaveBeenCalledWith("home");
  });
});
