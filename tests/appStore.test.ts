import { beforeEach, describe, expect, it, vi } from "vitest";
import { tauriApi } from "../src/api/tauri";
import { useAppStore } from "../src/store/appStore";
import type { HistoryEntry, QueueJobSnapshot } from "../src/api/tauri";

function makeJob(id: string, status: QueueJobSnapshot["status"] = "queued"): QueueJobSnapshot {
  return {
    id,
    url: `https://example.com/${id}`,
    title: `Video ${id}`,
    extractor: "YouTube",
    thumbnail_url: null,
    mode: "video_mp4",
    quality_label: "1080p",
    clip_range: null,
    duration_sec: 120,
    output_dir: "C:/Downloads",
    status,
    percent: 0,
    downloaded_bytes: null,
    total_bytes: null,
    speed_bps: null,
    eta_sec: null,
    file_path: null,
    file_size_bytes: null,
    error: null,
    created_at: 1000,
    finished_at: null,
    spec: {
      url: `https://example.com/${id}`,
      output_dir: "C:/Downloads",
      mode: "video_mp4",
      max_height: 1080,
      compatible_mp4: true,
      clip: null,
    },
  };
}

function makeHistory(id: string): HistoryEntry {
  return {
    id,
    url: `https://example.com/${id}`,
    title: `Saved ${id}`,
    extractor: "YouTube",
    thumbnail_url: null,
    mode: "video_mp4",
    quality_label: "1080p",
    clip_range: null,
    file_path: `C:/Downloads/${id}.mp4`,
    file_exists: true,
    file_size_bytes: 2048,
    duration_sec: 120,
    status: "completed",
    error_message: null,
    created_at: 1000,
    finished_at: 1020,
  };
}

describe("appStore", () => {
  beforeEach(() => {
    useAppStore.getState().resetForTest();
  });

  it("applyProgressEvent updates only the matching job without mutating others", () => {
    const job1 = makeJob("job-1", "downloading");
    const job2 = makeJob("job-2", "queued");
    useAppStore.setState({ queue: [job1, job2] });

    useAppStore.getState().applyProgressEvent({
      job_id: "job-1",
      status: "downloading",
      percent: 42.5,
      downloaded_bytes: 4250,
      total_bytes: 10000,
      speed_bps: 1024,
      eta_sec: 6,
    });

    const state = useAppStore.getState();
    expect(state.queue[0].percent).toBe(42.5);
    expect(state.queue[0].downloaded_bytes).toBe(4250);
    expect(state.queue[0].eta_sec).toBe(6);
    expect(state.queue[1]).toEqual(job2);
  });

  it("applyJobUpdatedEvent prepends new jobs and updates existing ones, while history state updates cleanly", () => {
    const job1 = makeJob("job-1", "queued");
    useAppStore.getState().applyJobUpdatedEvent(job1);
    expect(useAppStore.getState().queue).toHaveLength(1);

    const completedJob1: QueueJobSnapshot = {
      ...job1,
      status: "completed",
      percent: 100,
      file_path: "C:/Downloads/job-1.mp4",
    };
    useAppStore.getState().applyJobUpdatedEvent(completedJob1);
    expect(useAppStore.getState().queue).toHaveLength(1);
    expect(useAppStore.getState().queue[0].status).toBe("completed");

    useAppStore.getState().setHistory([makeHistory("job-1")], ["YouTube"]);
    expect(useAppStore.getState().history).toHaveLength(1);
    expect(useAppStore.getState().historyExtractors).toEqual(["YouTube"]);

    useAppStore.getState().setHistory([], []);
    expect(useAppStore.getState().history).toHaveLength(0);
  });

  it("does not downgrade downloading job back to queued and updates components immediately on stage done", () => {
    const downloading = makeJob("job-1", "downloading");
    useAppStore.setState({ queue: [downloading] });

    useAppStore.getState().applyJobUpdatedEvent(makeJob("job-1", "queued"));
    expect(useAppStore.getState().queue[0].status).toBe("downloading");

    useAppStore.getState().applyComponentProgress({
      kind: "yt_dlp",
      stage: "done",
      downloaded_bytes: 1000,
      total_bytes: 1000,
      updated_components: [
        {
          kind: "yt_dlp",
          installed: true,
          valid: true,
          version: "2026.11.23",
          path: "C:/bin/yt-dlp.exe",
          system_path: null,
          system_version: null,
        },
      ],
    });

    expect(useAppStore.getState().components[0].installed).toBe(true);
    expect(useAppStore.getState().components[0].version).toBe("2026.11.23");
  });

  it("setDefaultDownloadDir persists folder in settings and updates activeDownloadDir", async () => {
    const initialSettings = {
      download_dir: "C:/Users/danil/Downloads",
      proxy_mode: "direct" as const,
      proxy_url: null,
      cookie_mode: "none" as const,
      cookie_browser: "firefox" as const,
      max_concurrent_downloads: 2,
      compatible_mp4_default: true,
    };
    useAppStore.setState({
      settings: initialSettings,
      activeDownloadDir: initialSettings.download_dir,
    });

    const spy = vi.spyOn(tauriApi, "saveSettings").mockImplementation(async (next) => next);
    await useAppStore.getState().setDefaultDownloadDir("D:/Videos");

    expect(spy).toHaveBeenCalledWith({
      ...initialSettings,
      download_dir: "D:/Videos",
    });
    expect(useAppStore.getState().settings?.download_dir).toBe("D:/Videos");
    expect(useAppStore.getState().activeDownloadDir).toBe("D:/Videos");
    spy.mockRestore();
  });
});
