import { act, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { useNativeFileDrop } from "./useNativeFileDrop";

type DragPayload =
  | { type: "enter"; paths: string[] }
  | { type: "over" }
  | { type: "drop"; paths: string[] }
  | { type: "leave" };

type DragEvent = { payload: DragPayload };

const webviewMock = vi.hoisted(() => ({
  handler: null as ((event: DragEvent) => void) | null,
  unlisten: vi.fn(),
}));

vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => ({
    onDragDropEvent: async (handler: (event: DragEvent) => void) => {
      webviewMock.handler = handler;
      return webviewMock.unlisten;
    },
  }),
}));

function Harness({ onDrop }: { onDrop: (paths: string[]) => void }) {
  const dragging = useNativeFileDrop(onDrop);
  return <div data-testid="state">{dragging ? "dragging" : "idle"}</div>;
}

describe("useNativeFileDrop", () => {
  afterEach(() => {
    webviewMock.handler = null;
    webviewMock.unlisten.mockReset();
  });

  it("tracks enter/over/leave and forwards real dropped paths", async () => {
    const onDrop = vi.fn();
    render(<Harness onDrop={onDrop} />);
    await waitFor(() => expect(webviewMock.handler).not.toBeNull());

    act(() =>
      webviewMock.handler?.({
        payload: { type: "enter", paths: ["C:\\Media\\A.mkv"] },
      }),
    );
    expect(screen.getByTestId("state")).toHaveTextContent("dragging");

    act(() => webviewMock.handler?.({ payload: { type: "over" } }));
    expect(screen.getByTestId("state")).toHaveTextContent("dragging");

    act(() =>
      webviewMock.handler?.({
        payload: { type: "drop", paths: ["C:\\Media\\A.mkv", "C:\\Media\\B.mp4"] },
      }),
    );
    expect(screen.getByTestId("state")).toHaveTextContent("idle");
    expect(onDrop).toHaveBeenCalledWith([
      "C:\\Media\\A.mkv",
      "C:\\Media\\B.mp4",
    ]);

    act(() =>
      webviewMock.handler?.({
        payload: { type: "enter", paths: ["C:\\Media\\C.mkv"] },
      }),
    );
    act(() => webviewMock.handler?.({ payload: { type: "leave" } }));
    expect(screen.getByTestId("state")).toHaveTextContent("idle");
  });

  it("uses the latest onDrop callback without re-registering", async () => {
    const first = vi.fn();
    const second = vi.fn();
    const { rerender } = render(<Harness onDrop={first} />);
    await waitFor(() => expect(webviewMock.handler).not.toBeNull());

    rerender(<Harness onDrop={second} />);
    act(() =>
      webviewMock.handler?.({
        payload: { type: "drop", paths: ["C:\\Media\\Latest.mkv"] },
      }),
    );
    expect(first).not.toHaveBeenCalled();
    expect(second).toHaveBeenCalledWith(["C:\\Media\\Latest.mkv"]);
  });

  it("removes the native listener on unmount", async () => {
    const { unmount } = render(<Harness onDrop={vi.fn()} />);
    await waitFor(() => expect(webviewMock.handler).not.toBeNull());
    unmount();
    expect(webviewMock.unlisten).toHaveBeenCalledTimes(1);
  });
});
