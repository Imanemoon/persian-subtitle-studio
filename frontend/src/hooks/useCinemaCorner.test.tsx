import { act, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { CINEMA_ROTATION_STORAGE_KEY } from "../content/cinema/rotation";
import { CinemaCornerProvider, useCinemaCorner } from "./useCinemaCorner";

const mocks = vi.hoisted(() => ({
  runActive: false,
  summary: null as { runId: string } | null,
}));

vi.mock("./usePipeline", () => ({
  usePipeline: () => ({ runActive: mocks.runActive, summary: mocks.summary }),
}));

function Probe() {
  const state = useCinemaCorner();
  const { currentFact, active } = state;
  return (
    <div
      data-testid="probe"
      data-fact={currentFact?.id ?? ""}
      data-active={active ? "1" : "0"}
      data-keys={Object.keys(state).sort().join(",")}
    />
  );
}

function renderProvider(active: boolean) {
  mocks.runActive = active;
  return render(
    <CinemaCornerProvider>
      <Probe />
    </CinemaCornerProvider>,
  );
}

function rerenderProvider(
  rerender: ReturnType<typeof render>["rerender"],
  active: boolean,
  children = <Probe />,
) {
  mocks.runActive = active;
  rerender(
    <CinemaCornerProvider>
      {children}
    </CinemaCornerProvider>,
  );
}

function probe() {
  return screen.getByTestId("probe");
}

function currentFactId() {
  return probe().getAttribute("data-fact") ?? "";
}

function storedSeenCount() {
  const raw = window.localStorage.getItem(CINEMA_ROTATION_STORAGE_KEY);
  if (!raw) return 0;
  try {
    const parsed = JSON.parse(raw) as { seenIds?: unknown };
    return Array.isArray(parsed.seenIds) ? parsed.seenIds.length : 0;
  } catch {
    return 0;
  }
}

function setHidden(hidden: boolean) {
  Object.defineProperty(document, "hidden", {
    configurable: true,
    get: () => hidden,
  });
}

describe("CinemaCornerProvider lifecycle", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2026-01-01T00:00:00.000Z"));
    window.localStorage.clear();
    mocks.runActive = false;
    mocks.summary = null;
  });

  afterEach(() => {
    Reflect.deleteProperty(document, "hidden");
    vi.useRealTimers();
  });

  it("shows the first fact immediately and exposes no counts or countdown", () => {
    renderProvider(true);

    expect(currentFactId()).not.toBe("");
    expect(storedSeenCount()).toBe(1);
    expect(probe().getAttribute("data-active")).toBe("1");
    expect(probe().getAttribute("data-keys")).toBe("active,currentFact");
    expect(vi.getTimerCount()).toBe(1);
  });

  it("keeps the dock active through the final summary without rotating it", () => {
    const { rerender } = renderProvider(true);
    const first = currentFactId();
    mocks.runActive = false;
    mocks.summary = { runId: "finished-run" };
    rerender(
      <CinemaCornerProvider>
        <Probe />
      </CinemaCornerProvider>,
    );

    expect(probe().getAttribute("data-active")).toBe("1");
    expect(currentFactId()).toBe(first);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("rotates to one new fact after two minutes", () => {
    renderProvider(true);
    const first = currentFactId();

    act(() => {
      vi.advanceTimersByTime(120_000);
    });

    expect(currentFactId()).not.toBe(first);
    expect(storedSeenCount()).toBe(2);
    expect(vi.getTimerCount()).toBe(1);
  });

  it("advances only one fact even when the timer callback runs late", () => {
    renderProvider(true);

    act(() => {
      vi.advanceTimersByTime(300_000);
    });

    expect(storedSeenCount()).toBe(2);
    expect(vi.getTimerCount()).toBe(1);
  });

  it("stops the timer when inactive and resumes the same cycle with an unseen fact", () => {
    const view = renderProvider(true);

    act(() => {
      vi.advanceTimersByTime(120_000);
    });
    expect(storedSeenCount()).toBe(2);
    const secondFact = currentFactId();

    rerenderProvider(view.rerender, false);
    expect(probe().getAttribute("data-active")).toBe("0");
    expect(currentFactId()).toBe(secondFact);
    expect(storedSeenCount()).toBe(2);
    expect(vi.getTimerCount()).toBe(0);

    act(() => {
      vi.advanceTimersByTime(600_000);
    });
    expect(storedSeenCount()).toBe(2);

    rerenderProvider(view.rerender, true);
    expect(probe().getAttribute("data-active")).toBe("1");
    expect(storedSeenCount()).toBe(3);
    expect(currentFactId()).not.toBe(secondFact);
    expect(vi.getTimerCount()).toBe(1);
  });

  it("keeps one rotation sequence when navigation rerenders the tree", () => {
    const view = renderProvider(true);
    expect(vi.getTimerCount()).toBe(1);

    rerenderProvider(
      view.rerender,
      true,
      <>
        <Probe />
        <div data-testid="other-page" />
      </>,
    );

    expect(screen.getByTestId("other-page")).toBeInTheDocument();
    expect(vi.getTimerCount()).toBe(1);

    act(() => {
      vi.advanceTimersByTime(120_000);
    });
    expect(storedSeenCount()).toBe(2);
  });

  it("keeps rotating while another file is still processing", () => {
    const view = renderProvider(true);
    expect(vi.getTimerCount()).toBe(1);

    rerenderProvider(
      view.rerender,
      true,
      <>
        <Probe />
        <span>one file finished</span>
      </>,
    );
    expect(vi.getTimerCount()).toBe(1);

    act(() => {
      vi.advanceTimersByTime(120_000);
    });
    expect(storedSeenCount()).toBe(2);
  });

  it("pauses while the window is hidden and catches up once on restore", () => {
    setHidden(true);
    renderProvider(true);
    const first = currentFactId();
    expect(storedSeenCount()).toBe(1);
    expect(vi.getTimerCount()).toBe(0);

    act(() => {
      vi.advanceTimersByTime(300_000);
    });
    expect(currentFactId()).toBe(first);
    expect(storedSeenCount()).toBe(1);

    setHidden(false);
    act(() => {
      document.dispatchEvent(new Event("visibilitychange"));
    });
    act(() => {
      vi.advanceTimersByTime(0);
    });

    expect(currentFactId()).not.toBe(first);
    expect(storedSeenCount()).toBe(2);
    expect(vi.getTimerCount()).toBe(1);
  });

  it("cleans up its timer when unmounted", () => {
    const view = renderProvider(true);
    expect(vi.getTimerCount()).toBe(1);

    view.unmount();
    expect(vi.getTimerCount()).toBe(0);
  });

  it("restores the cycle across a remount and continues with unseen facts", () => {
    const first = renderProvider(true);
    const veryFirstFact = currentFactId();

    act(() => {
      vi.advanceTimersByTime(120_000);
    });
    expect(storedSeenCount()).toBe(2);
    first.unmount();

    renderProvider(true);
    expect(storedSeenCount()).toBe(3);
    expect(currentFactId()).not.toBe("");
    expect(currentFactId()).not.toBe(veryFirstFact);
    expect(vi.getTimerCount()).toBe(1);
  });

  it("does not start the rotation when no processing is active", () => {
    renderProvider(false);
    expect(currentFactId()).toBe("");
    expect(storedSeenCount()).toBe(0);
    expect(vi.getTimerCount()).toBe(0);
  });
});
