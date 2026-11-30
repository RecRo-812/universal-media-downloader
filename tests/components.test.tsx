import "@testing-library/jest-dom/vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useAppStore } from "../src/store/appStore";
import { ErrorAlert } from "../src/components/ErrorAlert";
import { TimeRangePicker } from "../src/components/TimeRangePicker";
import { ComponentsView } from "../src/components/ComponentsView";
import { HistoryView } from "../src/components/HistoryView";
import { App } from "../src/App";
import { tauriApi } from "../src/api/tauri";
import { DownloaderView } from "../src/components/DownloaderView";
import { QueueList } from "../src/components/QueueList";
import { SettingsView } from "../src/components/SettingsView";

describe("UI components", () => {
  beforeEach(() => {
    useAppStore.getState().resetForTest();
  });

  afterEach(() => {
    cleanup();
  });

  it("ErrorAlert shows contextual action and hides technical log until toggled", () => {
    render(
      <ErrorAlert
        error={{
          code: "BOT_CHECK",
          message: "Сайт запросил проверку на бота",
          hint: "Подключите cookies",
          detail: "ERROR: Sign in to confirm you're not a bot",
        }}
      />,
    );

    expect(screen.getByText("Сайт запросил проверку на бота")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Настроить Cookies/i })).toBeInTheDocument();
    expect(screen.queryByText(/ERROR: Sign in/)).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: /Технические детали/i }));
    expect(screen.getByText(/ERROR: Sign in/)).toBeInTheDocument();
  });

  it("TimeRangePicker displays error and quick-fix button when end exceeds video duration", () => {
    const onChange = vi.fn();
    render(
      <TimeRangePicker
        value={{
          enabled: true,
          start: "00:10",
          end: "03:00",
          toEnd: false,
          forceKeyframes: false,
        }}
        durationSec={100}
        onChange={onChange}
      />,
    );

    expect(screen.getByText(/больше длительности видео/i)).toBeInTheDocument();
    const fixBtn = screen.getByRole("button", { name: /Подставить конец видео/i });
    fireEvent.click(fixBtn);
    expect(onChange).toHaveBeenCalledWith(
      expect.objectContaining({ end: "01:40", toEnd: false }),
    );
  });

  it("ComponentsView disables update triggers while downloads are active", () => {
    useAppStore.setState({
      components: [
        {
          kind: "yt_dlp",
          installed: true,
          valid: true,
          version: "2026.11.01",
          path: "C:/bin/yt-dlp.exe",
          system_path: null,
          system_version: null,
        },
      ],
      queue: [
        {
          id: "job-1",
          url: "https://example.com/1",
          title: "Downloading item",
          extractor: "YouTube",
          thumbnail_url: null,
          mode: "video_mp4",
          quality_label: "1080p",
          clip_range: null,
          duration_sec: 60,
          output_dir: "C:/Downloads",
          status: "downloading",
          percent: 30,
          downloaded_bytes: 300,
          total_bytes: 1000,
          speed_bps: 100,
          eta_sec: 7,
          file_path: null,
          file_size_bytes: null,
          error: null,
          created_at: 100,
          finished_at: null,
          spec: {
            url: "https://example.com/1",
            output_dir: "C:/Downloads",
            mode: "video_mp4",
            max_height: 1080,
            compatible_mp4: true,
            clip: null,
          },
        },
      ],
    });

    render(<ComponentsView />);
    expect(screen.getByText(/временно заблокировано/i)).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: /Проверить и обновить всё/i }),
    ).toBeDisabled();
  });

  it("HistoryView marks deleted files and disables open button while keeping redownload enabled", () => {
    useAppStore.setState({
      loadHistory: vi.fn().mockResolvedValue(undefined),
      history: [
        {
          id: "h1",
          url: "https://youtube.com/watch?v=123",
          title: "Missing File Video",
          extractor: "YouTube",
          thumbnail_url: null,
          mode: "video_mp4",
          quality_label: "1080p",
          clip_range: null,
          file_path: "C:/Downloads/missing.mp4",
          file_exists: false,
          file_size_bytes: 5000,
          duration_sec: 90,
          status: "completed",
          error_message: null,
          created_at: 1700000000,
          finished_at: 1700000020,
        },
      ],
    });

    render(<HistoryView />);
    expect(screen.getByText("Файл перемещён или удалён")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Открыть файл/i })).toBeDisabled();
    expect(screen.getByRole("button", { name: /Скачать заново/i })).toBeEnabled();
  });

  it("SettingsView displays Windows Chromium cookies caveat when Chrome is chosen", () => {
    useAppStore.setState({
      settings: {
        download_dir: "C:/Downloads",
        proxy_mode: "direct",
        proxy_url: null,
        cookie_mode: "browser",
        cookie_browser: "chrome",
        max_concurrent_downloads: 2,
        compatible_mp4_default: true,
      },
    });

    render(<SettingsView />);
    expect(
      screen.getByText(/Chromium-браузеры \(Chrome, Edge, Brave\) могут блокировать/i),
    ).toBeInTheDocument();
  });

  it("App bootstraps and opens SetupWizardModal when components are missing", async () => {
    vi.spyOn(tauriApi, "getBootstrapState").mockResolvedValue({
      settings: {
        download_dir: "C:/Downloads",
        proxy_mode: "direct",
        proxy_url: null,
        cookie_mode: "none",
        cookie_browser: "firefox",
        max_concurrent_downloads: 2,
        compatible_mp4_default: true,
      },
      components: [
        {
          kind: "yt_dlp",
          installed: false,
          valid: false,
          version: null,
          path: "C:/bin/yt-dlp.exe",
          system_path: null,
          system_version: null,
        },
        {
          kind: "ffmpeg",
          installed: false,
          valid: false,
          version: null,
          path: "C:/bin/ffmpeg.exe",
          system_path: null,
          system_version: null,
        },
        {
          kind: "deno",
          installed: false,
          valid: false,
          version: null,
          path: "C:/bin/deno.exe",
          system_path: null,
          system_version: null,
        },
      ],
      queue: [],
      cookies_file_present: false,
      paths: { bin_dir: "C:/bin", data_dir: "C:/data", log_dir: "C:/logs" },
    });
    vi.spyOn(tauriApi, "queryHistory").mockResolvedValue([]);
    vi.spyOn(tauriApi, "listHistoryExtractors").mockResolvedValue([]);

    render(<App />);

    expect(
      await screen.findByText("Первоначальная настройка компонентов"),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Установить компоненты/i })).toBeInTheDocument();
    vi.restoreAllMocks();
  });

  it("QueueList shows remaining countdown timer while downloading", () => {
    useAppStore.setState({
      queue: [
        {
          id: "job-timer",
          url: "https://youtube.com/watch?v=1",
          title: "Downloading Video",
          extractor: "YouTube",
          thumbnail_url: null,
          mode: "video_mp4",
          quality_label: "1080p",
          clip_range: null,
          duration_sec: 120,
          output_dir: "C:/Downloads",
          status: "downloading",
          percent: 45,
          downloaded_bytes: 4500000,
          total_bytes: 10000000,
          speed_bps: 1024000,
          eta_sec: 85,
          file_path: null,
          file_size_bytes: null,
          error: null,
          created_at: 1000,
          finished_at: null,
          spec: {
            url: "https://youtube.com/watch?v=1",
            output_dir: "C:/Downloads",
            mode: "video_mp4",
            max_height: 1080,
            compatible_mp4: true,
            clip: null,
          },
        },
      ],
    });

    render(<QueueList />);
    expect(screen.getByText("Осталось: 01:25")).toBeInTheDocument();
  });

  it("ComponentsView shows detected PC component and import button", () => {
    useAppStore.setState({
      components: [
        {
          kind: "yt_dlp",
          installed: false,
          valid: false,
          version: null,
          path: "C:/app/bin/yt-dlp.exe",
          system_path: "C:/Python312/Scripts/yt-dlp.exe",
          system_version: "2026.11.23",
        },
      ],
    });

    render(<ComponentsView />);
    expect(screen.getByText(/Найдено на ПК \(2026\.11\.23\)/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Взять с ПК/i })).toBeInTheDocument();
  });

  it("DownloaderView lets user set active download folder as default after probing", async () => {
    useAppStore.setState({
      settings: {
        download_dir: "C:/Users/danil/Downloads",
        proxy_mode: "direct",
        proxy_url: null,
        cookie_mode: "none",
        cookie_browser: "firefox",
        max_concurrent_downloads: 2,
        compatible_mp4_default: true,
      },
      activeDownloadDir: "D:/Clips",
    });

    vi.spyOn(tauriApi, "probeUrl").mockResolvedValue({
      url: "https://youtube.com/watch?v=1",
      id: "1",
      title: "Test Video",
      extractor: "YouTube",
      channel: "Channel",
      duration_sec: 60,
      thumbnail_url: null,
      is_live: false,
      available_heights: [1080, 720],
    });
    const saveSpy = vi.spyOn(tauriApi, "saveSettings").mockImplementation(async (next) => next);

    render(<DownloaderView />);
    fireEvent.change(screen.getByPlaceholderText(/youtube\.com/i), {
      target: { value: "https://youtube.com/watch?v=1" },
    });
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: /Найти видео/i }));
    });

    const makeDefaultBtn = await screen.findByRole("button", {
      name: /Сделать папкой по умолчанию/i,
    });
    expect(screen.getByDisplayValue("D:/Clips")).toBeInTheDocument();

    await act(async () => {
      fireEvent.click(makeDefaultBtn);
    });
    expect(saveSpy).toHaveBeenCalledWith(
      expect.objectContaining({ download_dir: "D:/Clips" }),
    );
    expect(await screen.findByText(/Сохранена по умолчанию/i)).toBeInTheDocument();
    vi.restoreAllMocks();
  });
});
