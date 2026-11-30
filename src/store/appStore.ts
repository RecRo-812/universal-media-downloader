import { create } from "zustand";
import {
  normalizeAppError,
  tauriApi,
  type AppError,
  type AppSettings,
  type BootstrapPathsInfo,
  type ComponentProgressEvent,
  type EngineKind,
  type EngineStatus,
  type EnqueueRequest,
  type HistoryEntry,
  type JobStatus,
  type ProgressUpdate,
  type QueueJobSnapshot,
} from "@/api/tauri";

export type AppTab = "downloader" | "history" | "components" | "settings";
export type SettingsSectionHint = "proxy" | "cookies" | null;

export interface HistoryFilterState {
  search: string;
  extractor: string;
  status: JobStatus | "all";
}

interface AppStoreState {
  bootstrapped: boolean;
  bootstrapError: AppError | null;
  activeTab: AppTab;
  settingsSectionHint: SettingsSectionHint;
  setupWizardOpen: boolean;

  settings: AppSettings | null;
  activeDownloadDir: string;
  pathsInfo: BootstrapPathsInfo | null;
  cookiesFilePresent: boolean;
  components: EngineStatus[];
  componentProgress: Partial<Record<EngineKind, ComponentProgressEvent>>;
  installingComponents: boolean;

  queue: QueueJobSnapshot[];
  history: HistoryEntry[];
  historyExtractors: string[];
  historyFilter: HistoryFilterState;
  redownloadUrl: string | null;

  bootstrap: () => Promise<void>;
  refreshComponents: () => Promise<void>;
  installComponents: (targets: EngineKind[]) => Promise<EngineStatus[]>;
  importSystemComponents: (targets: EngineKind[]) => Promise<EngineStatus[]>;
  saveSettings: (next: AppSettings) => Promise<AppSettings>;
  setActiveDownloadDir: (dir: string) => void;
  setDefaultDownloadDir: (dir: string) => Promise<AppSettings | null>;
  setCookiesFilePresent: (present: boolean) => void;
  enqueueDownload: (req: EnqueueRequest) => Promise<QueueJobSnapshot>;
  cancelDownload: (jobId: string) => Promise<void>;
  retryDownload: (jobId: string) => Promise<void>;

  loadHistory: (partialFilter?: Partial<HistoryFilterState>) => Promise<void>;
  deleteHistoryEntry: (id: string, deleteFile: boolean) => Promise<void>;
  clearHistory: (deleteFiles: boolean) => Promise<void>;
  setHistory: (items: HistoryEntry[], extractors?: string[]) => void;

  applyProgressEvent: (event: ProgressUpdate) => void;
  applyJobUpdatedEvent: (snapshot: QueueJobSnapshot) => void;
  applyComponentProgress: (event: ComponentProgressEvent) => void;

  setActiveTab: (tab: AppTab, hint?: SettingsSectionHint) => void;
  clearSettingsSectionHint: () => void;
  setSetupWizardOpen: (open: boolean) => void;
  requestRedownload: (url: string) => void;
  clearRedownloadUrl: () => void;
  resetForTest: () => void;
}

const initialHistoryFilter: HistoryFilterState = {
  search: "",
  extractor: "",
  status: "all",
};

const initialDataState = {
  bootstrapped: false,
  bootstrapError: null as AppError | null,
  activeTab: "downloader" as AppTab,
  settingsSectionHint: null as SettingsSectionHint,
  setupWizardOpen: false,
  settings: null as AppSettings | null,
  activeDownloadDir: "",
  pathsInfo: null as BootstrapPathsInfo | null,
  cookiesFilePresent: false,
  components: [] as EngineStatus[],
  componentProgress: {} as Partial<Record<EngineKind, ComponentProgressEvent>>,
  installingComponents: false,
  queue: [] as QueueJobSnapshot[],
  history: [] as HistoryEntry[],
  historyExtractors: [] as string[],
  historyFilter: { ...initialHistoryFilter },
  redownloadUrl: null as string | null,
};

export function hasMissingOrInvalidComponents(components: EngineStatus[]): boolean {
  if (components.length === 0) return true;
  return components.some((c) => !c.installed || !c.valid);
}

export const useAppStore = create<AppStoreState>((set, get) => ({
  ...initialDataState,

  bootstrap: async () => {
    try {
      const state = await tauriApi.getBootstrapState();
      const needsWizard = hasMissingOrInvalidComponents(state.components);
      set({
        bootstrapped: true,
        bootstrapError: null,
        settings: state.settings,
        activeDownloadDir: state.settings.download_dir,
        components: state.components,
        queue: state.queue,
        cookiesFilePresent: state.cookies_file_present,
        pathsInfo: state.paths,
        setupWizardOpen: needsWizard,
      });
      await get().loadHistory();
    } catch (err) {
      set({
        bootstrapped: true,
        bootstrapError: normalizeAppError(err),
      });
    }
  },

  refreshComponents: async () => {
    const components = await tauriApi.inspectComponents();
    set({ components });
  },

  installComponents: async (targets) => {
    set({ installingComponents: true, componentProgress: {} });
    try {
      const updated = await tauriApi.installComponents(targets);
      set({
        components: updated,
        installingComponents: false,
        setupWizardOpen: hasMissingOrInvalidComponents(updated),
      });
      return updated;
    } catch (err) {
      set({ installingComponents: false });
      throw normalizeAppError(err);
    }
  },

  importSystemComponents: async (targets) => {
    set({ installingComponents: true });
    try {
      const updated = await tauriApi.importSystemComponents(targets);
      set({
        components: updated,
        installingComponents: false,
        setupWizardOpen: hasMissingOrInvalidComponents(updated),
      });
      return updated;
    } catch (err) {
      set({ installingComponents: false });
      throw normalizeAppError(err);
    }
  },

  saveSettings: async (next) => {
    const saved = await tauriApi.saveSettings(next);
    set({ settings: saved, activeDownloadDir: saved.download_dir });
    return saved;
  },

  setActiveDownloadDir: (dir) => set({ activeDownloadDir: dir }),

  setDefaultDownloadDir: async (dir) => {
    const current = get().settings;
    set({ activeDownloadDir: dir });
    if (!current) return null;
    const saved = await tauriApi.saveSettings({
      ...current,
      download_dir: dir,
    });
    set({ settings: saved, activeDownloadDir: saved.download_dir });
    return saved;
  },

  setCookiesFilePresent: (present) => set({ cookiesFilePresent: present }),

  enqueueDownload: async (req) => {
    const job = await tauriApi.enqueueDownload(req);
    get().applyJobUpdatedEvent(job);
    return job;
  },

  cancelDownload: async (jobId) => {
    const updated = await tauriApi.cancelDownload(jobId);
    get().applyJobUpdatedEvent(updated);
  },

  retryDownload: async (jobId) => {
    const updated = await tauriApi.retryDownload(jobId);
    get().applyJobUpdatedEvent(updated);
  },

  loadHistory: async (partialFilter) => {
    const nextFilter = {
      ...get().historyFilter,
      ...partialFilter,
    };
    set({ historyFilter: nextFilter });

    const [items, extractors] = await Promise.all([
      tauriApi.queryHistory({
        search: nextFilter.search.trim() || null,
        extractor: nextFilter.extractor || null,
        status: nextFilter.status === "all" ? null : nextFilter.status,
        limit: 200,
        offset: 0,
      }),
      tauriApi.listHistoryExtractors(),
    ]);
    set({ history: items, historyExtractors: extractors });
  },

  deleteHistoryEntry: async (id, deleteFile) => {
    await tauriApi.deleteHistoryEntry(id, deleteFile);
    await get().loadHistory();
  },

  clearHistory: async (deleteFiles) => {
    await tauriApi.clearHistory(deleteFiles);
    await get().loadHistory();
  },

  setHistory: (items, extractors) =>
    set((state) => ({
      history: items,
      historyExtractors: extractors ?? state.historyExtractors,
    })),

  applyProgressEvent: (event) => {
    set((state) => ({
      queue: state.queue.map((job) =>
        job.id === event.job_id
          ? {
              ...job,
              status: event.status,
              percent: event.percent,
              downloaded_bytes: event.downloaded_bytes,
              total_bytes: event.total_bytes,
              speed_bps: event.speed_bps,
              eta_sec: event.eta_sec,
            }
          : job,
      ),
    }));
  },

  applyJobUpdatedEvent: (snapshot) => {
    set((state) => {
      const idx = state.queue.findIndex((j) => j.id === snapshot.id);
      if (idx === -1) {
        return { queue: [snapshot, ...state.queue] };
      }
      const existing = state.queue[idx];
      // Prevent stale "queued" IPC reply from overwriting a job that already started.
      if (snapshot.status === "queued" && existing.status !== "queued") {
        return state;
      }
      const nextQueue = [...state.queue];
      nextQueue[idx] = snapshot;
      return { queue: nextQueue };
    });
  },

  applyComponentProgress: (event) => {
    set((state) => ({
      componentProgress: {
        ...state.componentProgress,
        [event.kind]: event,
      },
      components: event.updated_components ?? state.components,
    }));
  },

  setActiveTab: (tab, hint = null) =>
    set({ activeTab: tab, settingsSectionHint: hint }),

  clearSettingsSectionHint: () => set({ settingsSectionHint: null }),

  setSetupWizardOpen: (open) => set({ setupWizardOpen: open }),

  requestRedownload: (url) =>
    set({ activeTab: "downloader", redownloadUrl: url }),

  clearRedownloadUrl: () => set({ redownloadUrl: null }),

  resetForTest: () => set({ ...initialDataState, historyFilter: { ...initialHistoryFilter } }),
}));
