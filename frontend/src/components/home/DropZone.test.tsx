import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { DropZone } from "./DropZone";

function hero(overrides: Partial<Parameters<typeof DropZone>[0]> = {}) {
  return (
    <DropZone
      variant="hero"
      dragging={false}
      onChooseFiles={vi.fn()}
      onChooseFolder={vi.fn()}
      {...overrides}
    />
  );
}

describe("DropZone", () => {
  it("shows the drop-first copy and both selection routes", () => {
    const onChooseFiles = vi.fn();
    const onChooseFolder = vi.fn();
    render(hero({ onChooseFiles, onChooseFolder }));

    expect(screen.getByText("فایل‌هات رو اینجا رها کن")).toBeInTheDocument();
    expect(screen.getByText("فیلم، سریال یا حتی یک پوشه کامل")).toBeInTheDocument();
    expect(
      screen.getByText("یا برای انتخاب فایل و پوشه کلیک کن"),
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "انتخاب فایل‌ها" }));
    fireEvent.click(screen.getByRole("button", { name: "انتخاب پوشه" }));
    expect(onChooseFiles).toHaveBeenCalledTimes(1);
    expect(onChooseFolder).toHaveBeenCalledTimes(1);
  });

  it("reacts to native drag state and keeps the zone accessible", () => {
    const { rerender } = render(hero({ dragging: true }));
    const zone = screen.getByLabelText("افزودن ویدیو یا پوشه");
    expect(zone).toHaveAttribute("data-dragging", "true");
    expect(screen.getByText("رهایش کن")).toBeInTheDocument();

    rerender(hero({ dragging: false }));
    expect(zone).not.toHaveAttribute("data-dragging");
    expect(screen.getByText("فایل‌هات رو اینجا رها کن")).toBeInTheDocument();
  });

  it("shows live folder detection and a stop action", () => {
    const onStop = vi.fn();
    render(
      hero({
        scan: {
          folderName: "Series",
          index: 2,
          total: 3,
          videosFound: 14,
          onStop,
        },
      }),
    );

    expect(screen.getByText(/شناسایی ویدیوها در «Series»/)).toBeInTheDocument();
    expect(screen.getByText(/14 ویدیو/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "توقف" }));
    expect(onStop).toHaveBeenCalledTimes(1);
  });

  it("disables entry points while classification or scanning is busy", () => {
    render(hero({ busy: true }));
    expect(screen.getByRole("button", { name: "انتخاب فایل‌ها" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "انتخاب پوشه" })).toBeDisabled();
  });

  it("keeps a compact add-more control during processing", () => {
    const onChooseFiles = vi.fn();
    render(
      <DropZone
        variant="compact"
        dragging={false}
        onChooseFiles={onChooseFiles}
        onChooseFolder={vi.fn()}
      />,
    );
    expect(screen.getByText("افزودن ویدیو یا پوشه")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "انتخاب فایل" }));
    expect(onChooseFiles).toHaveBeenCalledTimes(1);
    expect(
      screen.getByRole("button", { name: "انتخاب فایل" }),
    ).toHaveAttribute("title", "افزودن یک فایل ویدیویی تازه");
    expect(
      screen.getByRole("button", { name: "انتخاب پوشه" }),
    ).toHaveAttribute("title", "افزودن همهٔ ویدیوهای یک پوشه");
  });
});
