import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { Button } from "./ui";

/**
 * Tailwind کلاس‌های هم‌گروه را به ترتیب تولید اعمال می‌کند، نه ترتیب متن؛
 * بنابراین Button نباید h-10/px-4 پایه را کنار اندازهٔ صریح فراخوان بگذارد.
 */
describe("Button size composition", () => {
  it("uses the default size when the caller gives no size classes", () => {
    render(<Button>ذخیره</Button>);
    const button = screen.getByRole("button", { name: "ذخیره" });
    expect(button).toHaveClass("h-10", "px-4", "text-sm");
  });

  it("keeps an icon-only button truly square and compact", () => {
    render(
      <Button className="h-8 w-8 px-0" aria-label="بازگشت">
        <span aria-hidden>←</span>
      </Button>,
    );
    const button = screen.getByRole("button", { name: "بازگشت" });
    expect(button).toHaveClass("h-8", "w-8", "px-0");
    expect(button).not.toHaveClass("h-10");
    expect(button).not.toHaveClass("px-4");
  });

  it("honors an explicit font size without losing default padding", () => {
    render(<Button className="text-xs">بستن</Button>);
    const button = screen.getByRole("button", { name: "بستن" });
    expect(button).toHaveClass("h-10", "px-4", "text-xs");
    expect(button).not.toHaveClass("text-sm");
  });
});
