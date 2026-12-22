import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { UpdateInstallState, UpdateState } from "../../types/update";
import { UpdateModal } from "./UpdateModal";

const STATE: UpdateState = {
  currentVersion: "0.9.7",
  status: "updateAvailable",
  latestVersion: "0.10.0",
  releasePageUrl:
    "https://github.com/Imanemoon/persian-subtitle-studio/releases/tag/v0.10.0",
  releaseNotes: "شروع سریع‌تر\nاعلان‌های بومی ویندوز",
  installer: {
    assetName: "SubSync-Studio_v0.10.0_x64-setup.exe",
    downloadUrl:
      "https://github.com/Imanemoon/persian-subtitle-studio/releases/download/v0.10.0/SubSync-Studio_v0.10.0_x64-setup.exe",
    checksumUrl:
      "https://github.com/Imanemoon/persian-subtitle-studio/releases/download/v0.10.0/SHA256SUMS.txt",
  },
};

function renderModal(
  patch: Partial<Parameters<typeof UpdateModal>[0]> = {},
) {
  const props = {
    open: true,
    state: STATE,
    checking: false,
    actionError: null,
    installState: null as UpdateInstallState | null,
    installError: null as string | null,
    onManualCheck: vi.fn(),
    onOpenReleasePage: vi.fn(),
    onInstallNow: vi.fn(),
    onCancelInstall: vi.fn(),
    onLater: vi.fn(),
    onClose: vi.fn(),
    ...patch,
  };
  render(<UpdateModal {...props} />);
  return props;
}

describe("UpdateModal", () => {
  it("shows current/new versions, release highlights and Persian install/later actions", () => {
    const props = renderModal();
    expect(screen.getByTestId("update-current-version")).toHaveTextContent(
      "0.9.7",
    );
    expect(screen.getByTestId("update-latest-version")).toHaveTextContent(
      "0.10.0",
    );
    expect(screen.getByTestId("update-release-notes")).toHaveTextContent(
      "شروع سریع‌تر",
    );

    fireEvent.click(screen.getByTestId("update-install-now"));
    expect(props.onInstallNow).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByTestId("update-later"));
    expect(props.onLater).toHaveBeenCalledTimes(1);
    expect(screen.getByTestId("update-install-now")).toHaveTextContent(
      "همین الان نصب می‌کنم",
    );
    expect(screen.getByTestId("update-later")).toHaveTextContent("بعداً");
  });

  it("shows download progress and lets the user cancel", () => {
    const props = renderModal({
      installState: {
        status: "downloading",
        downloadedBytes: 4_000_000,
        totalBytes: 12_000_000,
        percent: 33,
      },
    });
    expect(screen.getByTestId("update-progress")).toHaveAttribute(
      "aria-valuenow",
      "33",
    );
    fireEvent.click(screen.getByTestId("update-install-cancel"));
    expect(props.onCancelInstall).toHaveBeenCalledTimes(1);
    expect(props.onLater).not.toHaveBeenCalled();
  });

  it("reports a verified launch and shows the checksum safeguard", () => {
    renderModal({
      installState: {
        status: "launched",
        downloadedBytes: 12_000_000,
        totalBytes: 12_000_000,
        percent: 100,
        message: "نصب‌کننده باز شد.",
      },
    });
    expect(screen.getByTestId("update-install-message")).toHaveTextContent(
      "نصب‌کننده باز شد",
    );
    expect(screen.getByTestId("update-install-section")).toHaveTextContent(
      "سلامت فایل نصب پیش از اجرا تأیید شد",
    );
    expect(screen.getByTestId("update-close-launched")).toBeInTheDocument();
  });

  it("shows failure honestly without launching again automatically", () => {
    renderModal({
      installState: {
        status: "failed",
        downloadedBytes: 12_000_000,
        percent: 100,
        message: "سلامت فایل تأیید نشد.",
      },
    });
    expect(screen.getByTestId("update-install-message")).toHaveTextContent(
      "سلامت فایل تأیید نشد",
    );
    expect(screen.getByTestId("update-install-now")).toBeInTheDocument();
  });
});
