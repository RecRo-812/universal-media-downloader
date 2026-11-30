import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type ErrorCode =
  | "MISSING_COMPONENTS"
  | "BOT_CHECK"
  | "NETWORK_TLS"
  | "UNAVAILABLE"
  | "LIVE_STREAM"
  | "PLAYLIST_UNSUPPORTED"
  | "INVALID_CLIP_RANGE"
  | "DISK_ERROR"
  | "INVALID_URL"
  | "INVALID_SETTINGS"
  | "ACTIVE_DOWNLOADS"
  | "INTERNAL";

export interface AppError {
  code: ErrorCode;
  message: string;
  hint?: string | null;
  detail?: string | null;
}

export type ProxyMode = "direct" | "custom";
export type CookieMode = "none" | "browser" | "file";
export type BrowserKind = "firefox" | "chrome" | "edge" | "brave";

export interface AppSettings {
  download_dir: string;
  proxy_mode: ProxyMode;
  proxy_url: string | null;
  cookie_mode: CookieMode;
  cookie_browser: BrowserKind;
  max_concurrent_downloads: number;
  compatible_mp4_default: boolean;
}

export type EngineKind = "yt_dlp" | "ffmpeg" | "deno";

export interface EngineStatus {
  kind: EngineKind;
  installed: boolean;
  valid: boolean;
  version: string | null;
  path: string;
  system_path: string | null;
  system_version: string | null;
}

export interface ComponentProgressEvent {
  kind: EngineKind;
  stage: string;
  downloaded_bytes: number;
  total_bytes: number | null;
  updated_components: EngineStatus[] | null;
}

export interface NetworkCheckItem {
  name: string;
  url: string;
  ok: boolean;
  status_code: number | null;
  latency_ms: number;
  error: string | null;
}

export interface NetworkDiagnosticsResult {
  ok: boolean;
  proxy_used: string | null;
  checks: NetworkCheckItem[];
}

export type OutputMode = "video_mp4" | "audio_mp3" | "audio_m4a";

export interface ClipRange {
  start: string;
  end: string;
  force_keyframes: boolean;
}

export interface VideoProbeResult {
  url: string;
  id: string;
  title: string;
  extractor: string;
  channel: string | null;
  duration_sec: number | null;
  thumbnail_url: string | null;
  is_live: boolean;
  available_heights: number[];
}

export interface DownloadJobSpec {
  url: string;
  output_dir: string;
  mode: OutputMode;
  max_height: number | null;
  compatible_mp4: boolean;
  clip: ClipRange | null;
}

export type JobStatus =
  | "queued"
  | "downloading"
  | "postprocessing"
  | "completed"
  | "failed"
  | "cancelled";

export interface ProgressUpdate {
  job_id: string;
  status: JobStatus;
  percent: number;
  downloaded_bytes: number | null;
  total_bytes: number | null;
  speed_bps: number | null;
  eta_sec: number | null;
}

export interface QueueJobSnapshot {
  id: string;
  url: string;
  title: string;
  extractor: string;
  thumbnail_url: string | null;
  mode: OutputMode;
  quality_label: string;
  clip_range: string | null;
  duration_sec: number | null;
  output_dir: string;
  status: JobStatus;
  percent: number;
  downloaded_bytes: number | null;
  total_bytes: number | null;
  speed_bps: number | null;
  eta_sec: number | null;
  file_path: string | null;
  file_size_bytes: number | null;
  error: AppError | null;
  created_at: number;
  finished_at: number | null;
  spec: DownloadJobSpec;
}

export interface EnqueueRequest {
  title: string;
  extractor: string;
  thumbnail_url: string | null;
  quality_label: string;
  duration_sec: number | null;
  spec: DownloadJobSpec;
}

export interface HistoryEntry {
  id: string;
  url: string;
  title: string;
  extractor: string;
  thumbnail_url: string | null;
  mode: OutputMode;
  quality_label: string;
  clip_range: string | null;
  file_path: string | null;
  file_exists: boolean;
  file_size_bytes: number | null;
  duration_sec: number | null;
  status: JobStatus;
  error_message: string | null;
  created_at: number;
  finished_at: number | null;
}

export interface HistoryQuery {
  search?: string | null;
  extractor?: string | null;
  status?: JobStatus | null;
  limit: number;
  offset: number;
}

export interface BootstrapPathsInfo {
  bin_dir: string;
  data_dir: string;
  log_dir: string;
}

export interface BootstrapState {
  settings: AppSettings;
  components: EngineStatus[];
  queue: QueueJobSnapshot[];
  cookies_file_present: boolean;
  paths: BootstrapPathsInfo;
}

export interface CookiesImportResult {
  cookies_file_present: boolean;
  message: string;
}

export function normalizeAppError(err: unknown): AppError {
  if (err && typeof err === "object" && "code" in err && "message" in err) {
    const candidate = err as AppError;
    return {
      code: candidate.code,
      message: String(candidate.message),
      hint: candidate.hint ?? null,
      detail: candidate.detail ?? null,
    };
  }
  if (err instanceof Error) {
    return {
      code: "INTERNAL",
      message: err.message,
      hint: null,
      detail: err.stack ?? null,
    };
  }
  return {
    code: "INTERNAL",
    message: typeof err === "string" ? err : "Неизвестная ошибка приложения",
    hint: null,
    detail: null,
  };
}

export const tauriApi = {
  getBootstrapState: () => invoke<BootstrapState>("get_bootstrap_state"),
  inspectComponents: () => invoke<EngineStatus[]>("inspect_components"),
  installComponents: (targets: EngineKind[]) =>
    invoke<EngineStatus[]>("install_components", { targets }),
  importSystemComponents: (targets: EngineKind[]) =>
    invoke<EngineStatus[]>("import_system_components", { targets }),
  saveSettings: (settings: AppSettings) =>
    invoke<AppSettings>("save_settings", { settings }),
  testNetwork: (proxyUrl: string | null) =>
    invoke<NetworkDiagnosticsResult>("test_network", { proxyUrl }),
  importCookiesFile: (params: { sourcePath?: string | null; rawContent?: string | null }) =>
    invoke<CookiesImportResult>("import_cookies_file", {
      sourcePath: params.sourcePath ?? null,
      rawContent: params.rawContent ?? null,
    }),
  probeUrl: (url: string) => invoke<VideoProbeResult>("probe_url", { url }),
  enqueueDownload: (req: EnqueueRequest) =>
    invoke<QueueJobSnapshot>("enqueue_download", { req }),
  cancelDownload: (jobId: string) =>
    invoke<QueueJobSnapshot>("cancel_download", { jobId }),
  retryDownload: (jobId: string) =>
    invoke<QueueJobSnapshot>("retry_download", { jobId }),
  listQueue: () => invoke<QueueJobSnapshot[]>("list_queue"),
  queryHistory: (query: HistoryQuery) =>
    invoke<HistoryEntry[]>("query_history", { query }),
  listHistoryExtractors: () => invoke<string[]>("list_history_extractors"),
  deleteHistoryEntry: (id: string, deleteFile: boolean) =>
    invoke<void>("delete_history_entry", { id, deleteFile }),
  clearHistory: (deleteFiles: boolean) =>
    invoke<void>("clear_history", { deleteFiles }),
  openDownloadedFile: (path: string) =>
    invoke<void>("open_downloaded_file", { path }),
  revealInFolder: (path: string) => invoke<void>("reveal_in_folder", { path }),

  onDownloadProgress: (cb: (event: ProgressUpdate) => void): Promise<UnlistenFn> =>
    listen<ProgressUpdate>("download://progress", (e) => cb(e.payload)),
  onDownloadUpdated: (cb: (event: QueueJobSnapshot) => void): Promise<UnlistenFn> =>
    listen<QueueJobSnapshot>("download://updated", (e) => cb(e.payload)),
  onComponentProgress: (
    cb: (event: ComponentProgressEvent) => void,
  ): Promise<UnlistenFn> =>
    listen<ComponentProgressEvent>("components://progress", (e) => cb(e.payload)),
};
