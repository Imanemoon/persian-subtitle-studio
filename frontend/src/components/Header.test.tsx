import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { Header } from "./Header";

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
  it("offers Home and Settings and no public History/Editor entries", () => {
    const onNavigate = vi.fn();
    render(<Header onNavigate={onNavigate} page="settings" />);

    expect(screen.getByRole("button", { name: "خانه" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "تنظیمات" })).toHaveAttribute(
      "aria-current",
      "page",
    );
    expect(
      screen.queryByRole("button", { name: "تاریخچهٔ پردازش" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "ویرایشگر زیرنویس" }),
    ).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "خانه" }));
    expect(onNavigate).toHaveBeenCalledWith("home");
    fireEvent.click(screen.getByRole("button", { name: "تنظیمات" }));
    expect(onNavigate).toHaveBeenCalledWith("settings");
  });

  it("keeps the brand as a Home shortcut and the destination state visible", () => {
    const onNavigate = vi.fn();
    render(<Header onNavigate={onNavigate} page="settings" />);

    fireEvent.click(screen.getByRole("button", { name: /SubSync Studio/ }));
    expect(onNavigate).toHaveBeenCalledWith("home");
    expect(screen.getByRole("button", { name: "تنظیمات" })).toHaveAttribute(
      "aria-current",
      "page",
    );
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
