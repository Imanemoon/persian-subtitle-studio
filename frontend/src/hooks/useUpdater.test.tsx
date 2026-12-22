import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { UpdateInstallState, UpdateState } from "../types/update";
import {
  UPDATE_RECHECK_INTERVAL_MS,
  UpdateProvider,
  useUpdater,
} from "./useUpdater";

type Listener = (event: { payload: unknown }) => void;

const mocks = vi.hoisted(() => ({
  getUpdateState: vi.fn(),
  checkForUpdates: vi.fn(),
  openReleasePage: vi.fn(),
  getUpdateInstallState: vi.fn(),
  startUpdateInstall: vi.fn(),
  cancelUpdateInstall: vi.fn(),
  listeners: new Map<string, Listener>(),
  unlisten: vi.fn(),
}));

vi.mock("../lib/api", () => ({
  api: {
    getUpdateState: mocks.getUpdateState,
    checkForUpdates: mocks.checkForUpdates,
    openReleasePage: mocks.openReleasePage,
    getUpdateInstallState: mocks.getUpdateInstallState,
    startUpdateInstall: mocks.startUpdateInstall,
    cancelUpdateInstall: mocks.cancelUpdateInstall,
  },
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (name: string, handler: Listener) => {
    mocks.listeners.set(name, handler);
    return () => {
      mocks.listeners.delete(name);
      mocks.unlisten(name);
    };
  }),
}));

function available(version = "0.10.0"): UpdateState {
  return {
    currentVersion: "0.9.7",
    status: "updateAvailable",
    latestVersion: version,
    releasePageUrl:
      "https://github.com/Imanemoon/persian-subtitle-studio/releases/tag/v0.10.0",
    publishedAtMs: 1_770_000_000_000,
    releaseNotes: "بهبود سرعت شروع و اعلان‌های بومی",
    installer: {
      assetName: `SubSync-Studio_v${version}_x64-setup.exe`,
      downloadUrl: `https://github.com/Imanemoon/persian-subtitle-studio/releases/download/v${version}/SubSync-Studio_v${version}_x64-setup.exe`,
      checksumUrl: `https://github.com/Imanemoon/persian-subtitle-studio/releases/download/v${version}/SHA256SUMS.txt`,
      sizeBytes: 12_000_000,
    },
    lastCheckedMs: Date.now(),
  };
}

function Probe() {
  const updater = useUpdater();
  return (
    <div>
      <output data-testid="prompt">{String(updater.promptOpen)}</output>
      <output data-testid="version">{updater.state?.latestVersion ?? ""}</output>
      <output data-testid="install">{updater.installState?.status ?? "none"}</output>
      <output data-testid="install-error">{updater.installError ?? ""}</output>
      <button type="button" onClick={updater.dismissPrompt}>
        later
      </button>
      <button type="button" onClick={() => void updater.startInstall()}>
        install
      </button>
      <button type="button" onClick={() => void updater.cancelInstall()}>
        cancel
      </button>
    </div>
  );
}

function emitInstall(state: UpdateInstallState) {
  act(() => {
    mocks.listeners.get("update:install")?.({ payload: state });
  });
}

beforeEach(() => {
  vi.clearAllMocks();
  mocks.listeners.clear();
  mocks.getUpdateState.mockResolvedValue(available());
  mocks.checkForUpdates.mockResolvedValue(available());
  mocks.getUpdateInstallState.mockResolvedValue({
    status: "idle",
    downloadedBytes: 0,
    percent: 0,
  } satisfies UpdateInstallState);
  mocks.startUpdateInstall.mockResolvedValue({
    status: "downloading",
    downloadedBytes: 0,
    totalBytes: 12_000_000,
    percent: 0,
  } satisfies UpdateInstallState);
  mocks.cancelUpdateInstall.mockResolvedValue(true);
});

describe("UpdateProvider install and prompt lifecycle", () => {
  it("checks in background, opens the dialog automatically, and keeps Later session-only", async () => {
    let recheck: (() => void) | null = null;
    const realSetInterval = window.setInterval.bind(window);
    const setIntervalSpy = vi
      .spyOn(window, "setInterval")
      .mockImplementation(((handler: TimerHandler, timeout?: number) => {
        if (recheck === null && timeout === UPDATE_RECHECK_INTERVAL_MS) {
          recheck = handler as () => void;
          return 999_999 as unknown as number;
        }
        return realSetInterval(handler, timeout);
      }) as typeof window.setInterval);
    render(
      <UpdateProvider>
        <Probe />
      </UpdateProvider>,
    );
    await waitFor(() =>
      expect(screen.getByTestId("prompt")).toHaveTextContent("true"),
    );
    expect(screen.getByTestId("version")).toHaveTextContent("0.10.0");
    expect(mocks.getUpdateState).toHaveBeenCalledTimes(1);
    expect(setIntervalSpy).toHaveBeenCalledWith(
      expect.any(Function),
      UPDATE_RECHECK_INTERVAL_MS,
    );

    fireEvent.click(screen.getByRole("button", { name: "later" }));
    expect(screen.getByTestId("prompt")).toHaveTextContent("false");

    // Periodic recheck in the same session must not re-open for the same version.
    expect(recheck).not.toBeNull();
    act(() => {
      recheck?.();
    });
    await waitFor(() =>
      expect(mocks.checkForUpdates).toHaveBeenCalledTimes(1),
    );
    expect(screen.getByTestId("prompt")).toHaveTextContent("false");

    // A newer version later in the same session does open the prompt again.
    mocks.checkForUpdates.mockResolvedValueOnce(available("0.11.0"));
    act(() => {
      recheck?.();
    });
    await waitFor(() => expect(mocks.checkForUpdates).toHaveBeenCalledTimes(2));
    await waitFor(() =>
      expect(screen.getByTestId("prompt")).toHaveTextContent("true"),
    );
    expect(screen.getByTestId("version")).toHaveTextContent("0.11.0");
    setIntervalSpy.mockRestore();
  });

  it("tracks download progress, cancellation and install errors through events", async () => {
    render(
      <UpdateProvider>
        <Probe />
      </UpdateProvider>,
    );
    await waitFor(() =>
      expect(screen.getByTestId("prompt")).toHaveTextContent("true"),
    );
    await waitFor(() => expect(mocks.listeners.has("update:install")).toBe(true));

    fireEvent.click(screen.getByRole("button", { name: "install" }));
    await waitFor(() =>
      expect(screen.getByTestId("install")).toHaveTextContent("downloading"),
    );

    emitInstall({
      status: "downloading",
      downloadedBytes: 3_000_000,
      totalBytes: 12_000_000,
      percent: 25,
      message: "در حال دریافت…",
    });
    expect(screen.getByTestId("install")).toHaveTextContent("downloading");

    emitInstall({
      status: "verifying",
      downloadedBytes: 12_000_000,
      totalBytes: 12_000_000,
      percent: 100,
      message: "بررسی سلامت فایل…",
    });
    expect(screen.getByTestId("install")).toHaveTextContent("verifying");

    fireEvent.click(screen.getByRole("button", { name: "cancel" }));
    await waitFor(() =>
      expect(mocks.cancelUpdateInstall).toHaveBeenCalledTimes(1),
    );

    emitInstall({
      status: "failed",
      downloadedBytes: 0,
      percent: 0,
      message: "سلامت فایل تأیید نشد.",
    });
    expect(screen.getByTestId("install")).toHaveTextContent("failed");

    mocks.startUpdateInstall.mockRejectedValueOnce("شروع نصب ممکن نشد.");
    fireEvent.click(screen.getByRole("button", { name: "install" }));
    await waitFor(() =>
      expect(screen.getByTestId("install-error")).toHaveTextContent(
        "شروع نصب ممکن نشد",
      ),
    );
  });
});
