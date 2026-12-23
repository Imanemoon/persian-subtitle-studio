import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Settings } from "../types";
import { SettingsPage } from "./SettingsPage";

const mocks = vi.hoisted(() => ({
  settings: null as Settings | null,
  reloadSettings: vi.fn(async () => {}),
  refreshTools: vi.fn(async () => {}),
  hasSubsourceApiKey: vi.fn(async () => false),
  setSubsourceApiKey: vi.fn(async (_key: string) => {}),
  deleteSubsourceApiKey: vi.fn(async () => {}),
  hasOpenSubtitlesApiKey: vi.fn(async () => false),
  setOpenSubtitlesApiKey: vi.fn(async (_key: string) => {}),
  deleteOpenSubtitlesApiKey: vi.fn(async () => {}),
  hasSubdlApiKey: vi.fn(async () => false),
  setSubdlApiKey: vi.fn(async (_key: string) => {}),
  deleteSubdlApiKey: vi.fn(async () => {}),
  openProviderApiPage: vi.fn(async (_provider: string) => {}),
  getSettings: vi.fn(),
  saveSettings: vi.fn(async (settings: Settings) => settings),
  setupStatus: vi.fn(async () => [] as never[]),
  getWatchFolderStatus: vi.fn(async () => ({
    enabled: false,
    active: false,
    pollIntervalSecs: 60,
    submittedCount: 0,
    files: [],
  })),
  pickFolder: vi.fn(async () => null as string | null),
}));

vi.mock("../hooks/useAppData", () => ({
  useAppData: () => ({
    settings: mocks.settings,
    reloadSettings: mocks.reloadSettings,
    refreshTools: mocks.refreshTools,
  }),
}));

vi.mock("../hooks/useUpdater", () => ({
  useUpdater: () => ({
    state: {
      status: "upToDate",
      currentVersion: "0.9.7",
      lastCheckedMs: Date.now(),
    },
    checking: false,
    actionError: null,
    manualCheck: vi.fn(async () => {}),
    openReleasePage: vi.fn(async () => {}),
  }),
}));

vi.mock("../lib/api", () => ({
  api: {
    getSettings: mocks.getSettings,
    hasSubsourceApiKey: mocks.hasSubsourceApiKey,
    setSubsourceApiKey: mocks.setSubsourceApiKey,
    deleteSubsourceApiKey: mocks.deleteSubsourceApiKey,
    hasOpenSubtitlesApiKey: mocks.hasOpenSubtitlesApiKey,
    setOpenSubtitlesApiKey: mocks.setOpenSubtitlesApiKey,
    deleteOpenSubtitlesApiKey: mocks.deleteOpenSubtitlesApiKey,
    hasSubdlApiKey: mocks.hasSubdlApiKey,
    setSubdlApiKey: mocks.setSubdlApiKey,
    deleteSubdlApiKey: mocks.deleteSubdlApiKey,
    openProviderApiPage: mocks.openProviderApiPage,
    saveSettings: mocks.saveSettings,
    setupStatus: mocks.setupStatus,
    getWatchFolderStatus: mocks.getWatchFolderStatus,
    pickFolder: mocks.pickFolder,
  },
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async () => () => {}),
}));

vi.mock("@tauri-apps/plugin-dialog", () => ({
  ask: vi.fn(async () => false),
}));

function settingsFixture(): Settings {
  return {
    processingPreset: "recommended",
    toolPaths: {
      ffmpeg: null,
      ffprobe: null,
      subsource: null,
      sevenZip: null,
      ffsubsync: null,
    },
    processing: {
      syncWorkers: 2,
      multiSegment: false,
      segmentCount: 3,
      skipIntroOutro: false,
      skipSyncOnLowQuality: false,
      subtitleOutputMode: "softSub",
    },
    hardsub: {
      encoder: "auto",
      quality: "fast",
      workers: 1,
      forceHardsub: false,
    },
    notifications: {
      enabled: true,
      pipelineDone: true,
      hardsubDone: true,
      softsubDone: true,
    },
    existingFileBehavior: "neverOverwrite",
    hardsubTypography: {
      enabled: false,
      fontName: "Vazirmatn",
      fontPath: null,
      fontSize: 28,
      primaryColor: "&H00FFFFFF",
      outlineColor: "&H00000000",
      outline: 2,
      shadow: 0,
      marginV: 30,
    },
    subtitleAppearance: {
      fontName: "Tahoma",
      fontSize: 56,
      primaryColor: "#FFFFFF",
      outlineColor: "#000000",
      outline: 3,
      shadow: 0,
      backgroundColor: "#000000",
      backgroundOpacity: 65,
      alignment: 2,
      marginV: 56,
    },
    setupCompleted: true,
  };
}

async function renderSettings() {
  render(<SettingsPage />);
  await screen.findByRole("heading", {
    name: "SubSource — منبع اصلی دانلود",
  });
}

describe("SettingsPage API providers", () => {
  beforeEach(() => {
    mocks.settings = settingsFixture();
    mocks.getSettings.mockResolvedValue(settingsFixture());
    mocks.hasSubsourceApiKey.mockResolvedValue(false);
    mocks.hasOpenSubtitlesApiKey.mockResolvedValue(false);
    mocks.hasSubdlApiKey.mockResolvedValue(false);
    vi.clearAllMocks();
  });

  it("shows SubSource as the only visible provider by default", async () => {
    mocks.hasSubsourceApiKey.mockResolvedValue(true);
    await renderSettings();

    expect(
      screen.getByRole("heading", { name: "SubSource — منبع اصلی دانلود" }),
    ).toBeVisible();
    expect(
      await screen.findByText("ذخیره‌شده — دانلود با حساب شما"),
    ).toBeVisible();
    expect(
      screen.getByPlaceholderText("API key را اینجا وارد کنید…"),
    ).toBeVisible();
    expect(
      screen.getByRole("button", { name: /سایت رسمی SubSource/ }),
    ).toBeVisible();

    const toggle = screen.getByRole("button", { name: "نمایش APIهای دیگر" });
    expect(toggle).toHaveAttribute("aria-expanded", "false");
    expect(toggle).toHaveAttribute("aria-controls", "other-api-providers");
    const panel = document.getElementById("other-api-providers");
    expect(panel).not.toBeNull();
    expect(panel).toHaveAttribute("hidden");
    expect(panel).not.toBeVisible();
    expect(
      screen.getByPlaceholderText("OpenSubtitles API key"),
    ).not.toBeVisible();
    expect(screen.getByPlaceholderText("SubDL API key")).not.toBeVisible();
    expect(
      screen.queryByRole("button", { name: /صفحهٔ رسمی API keys/ }),
    ).not.toBeInTheDocument();
    expect(mocks.saveSettings).not.toHaveBeenCalled();
  });

  it("reveals all other providers, preserves their inputs, and collapses them again", async () => {
    mocks.hasOpenSubtitlesApiKey.mockResolvedValue(true);
    await renderSettings();

    fireEvent.click(
      screen.getByRole("button", { name: "نمایش APIهای دیگر" }),
    );
    const toggle = screen.getByRole("button", {
      name: "پنهان کردن APIهای دیگر",
    });
    expect(toggle).toHaveAttribute("aria-expanded", "true");
    const panel = document.getElementById("other-api-providers");
    expect(panel).not.toHaveAttribute("hidden");
    expect(panel).toBeVisible();

    expect(
      screen.getByRole("heading", { name: "OpenSubtitles — منبع اختیاری" }),
    ).toBeVisible();
    expect(
      screen.getByRole("heading", { name: "SubDL — منبع اختیاری" }),
    ).toBeVisible();
    const openSubtitlesInput = screen.getByPlaceholderText(
      "OpenSubtitles API key",
    );
    expect(openSubtitlesInput).toBeVisible();
    expect(
      screen.getByText("ذخیره‌شده در Credential Manager"),
    ).toBeVisible();
    expect(
      screen.getByRole("button", { name: /صفحهٔ رسمی API keys/ }),
    ).toBeVisible();
    expect(
      screen.getByPlaceholderText("SubDL API key"),
    ).toBeVisible();
    expect(
      screen.getByText("تنظیم نشده — SubDL در جست‌وجو نیست"),
    ).toBeVisible();

    // مقدار واردشده با جمع‌کردن پنل از بین نمی‌رود و تنظیمات ذخیره نمی‌شود.
    fireEvent.change(openSubtitlesInput, { target: { value: "temp-key" } });
    expect(openSubtitlesInput).toHaveValue("temp-key");

    fireEvent.click(toggle);
    expect(
      screen.getByRole("button", { name: "نمایش APIهای دیگر" }),
    ).toHaveAttribute("aria-expanded", "false");
    expect(panel).toHaveAttribute("hidden");
    expect(panel).not.toBeVisible();

    fireEvent.click(
      screen.getByRole("button", { name: "نمایش APIهای دیگر" }),
    );
    expect(
      screen.getByPlaceholderText("OpenSubtitles API key"),
    ).toHaveValue("temp-key");
    expect(mocks.setOpenSubtitlesApiKey).not.toHaveBeenCalled();
    expect(mocks.setSubdlApiKey).not.toHaveBeenCalled();
    expect(mocks.setSubsourceApiKey).not.toHaveBeenCalled();
    expect(mocks.saveSettings).not.toHaveBeenCalled();
  });

  it("preserves tool paths installed while the settings draft is open", async () => {
    const installed = settingsFixture();
    installed.toolPaths = {
      ffmpeg: "C:\\app\\tools\\ffmpeg.exe",
      ffprobe: "C:\\app\\tools\\ffprobe.exe",
      subsource: null,
      sevenZip: null,
      ffsubsync: "C:\\app\\tools\\ffsubsync-venv\\Scripts\\ffs.exe",
    };
    mocks.getSettings.mockResolvedValue(installed);
    await renderSettings();

    fireEvent.change(screen.getByLabelText("نحوهٔ ذخیرهٔ زیرنویس"), {
      target: { value: "sidecar" },
    });
    fireEvent.click(screen.getByRole("button", { name: "ذخیره" }));

    await waitFor(() => expect(mocks.saveSettings).toHaveBeenCalled());
    expect(mocks.saveSettings).toHaveBeenCalledWith(
      expect.objectContaining({
        toolPaths: installed.toolPaths,
        processing: expect.objectContaining({ subtitleOutputMode: "sidecar" }),
      }),
    );
  });
});
