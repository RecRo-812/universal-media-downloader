import { useEffect } from "react";
import {
  AlertTriangle,
  Download,
  History,
  Loader2,
  Package,
  Settings,
} from "lucide-react";
import { tauriApi } from "@/api/tauri";
import { hasMissingOrInvalidComponents, useAppStore, type AppTab } from "@/store/appStore";
import { SetupWizardModal } from "@/components/SetupWizardModal";
import { DownloaderView } from "@/components/DownloaderView";
import { ErrorAlert } from "@/components/ErrorAlert";

const NAV_ITEMS: Array<{ id: AppTab; label: string; icon: typeof Download }> = [
  { id: "downloader", label: "Загрузчик", icon: Download },
  { id: "history", label: "История", icon: History },
  { id: "components", label: "Компоненты", icon: Package },
  { id: "settings", label: "Настройки", icon: Settings },
];

export function App() {
  const bootstrapped = useAppStore((s) => s.bootstrapped);
  const bootstrapError = useAppStore((s) => s.bootstrapError);
  const activeTab = useAppStore((s) => s.activeTab);
  const components = useAppStore((s) => s.components);
  const queue = useAppStore((s) => s.queue);

  const bootstrap = useAppStore((s) => s.bootstrap);
  const setActiveTab = useAppStore((s) => s.setActiveTab);
  const setSetupWizardOpen = useAppStore((s) => s.setSetupWizardOpen);
  const applyProgressEvent = useAppStore((s) => s.applyProgressEvent);
  const applyJobUpdatedEvent = useAppStore((s) => s.applyJobUpdatedEvent);
  const applyComponentProgress = useAppStore((s) => s.applyComponentProgress);
  const loadHistory = useAppStore((s) => s.loadHistory);

  useEffect(() => {
    void bootstrap();

    const unlisteners: Array<() => void> = [];
    let disposed = false;

    void (async () => {
      const u1 = await tauriApi.onDownloadProgress((ev) => applyProgressEvent(ev));
      const u2 = await tauriApi.onDownloadUpdated((snap) => {
        applyJobUpdatedEvent(snap);
        if (snap.status === "completed" || snap.status === "failed") {
          void loadHistory();
        }
      });
      const u3 = await tauriApi.onComponentProgress((ev) => applyComponentProgress(ev));
      if (disposed) {
        u1();
        u2();
        u3();
      } else {
        unlisteners.push(u1, u2, u3);
      }
    })();

    return () => {
      disposed = true;
      unlisteners.forEach((fn) => fn());
    };
  }, [
    bootstrap,
    applyProgressEvent,
    applyJobUpdatedEvent,
    applyComponentProgress,
    loadHistory,
  ]);

  const missingComponents =
    bootstrapped && hasMissingOrInvalidComponents(components);
  const activeCount = queue.filter(
    (j) =>
      j.status === "queued" ||
      j.status === "downloading" ||
      j.status === "postprocessing",
  ).length;

  return (
    <div className="min-h-screen flex bg-slate-50 text-slate-900">
      {/* Left sidebar */}
      <aside className="w-60 shrink-0 border-r border-slate-200 bg-white flex flex-col justify-between p-4">
        <div className="space-y-6">
          <div className="flex items-center gap-2.5 px-2 pt-1">
            <div className="h-9 w-9 rounded-xl bg-blue-600 flex items-center justify-center text-white shrink-0">
              <Download className="h-5 w-5" />
            </div>
            <div className="min-w-0">
              <div className="text-sm font-semibold text-slate-900 leading-tight truncate">
                Media Downloader
              </div>
              <div className="text-[11px] text-slate-500 truncate">
                Для Windows
              </div>
            </div>
          </div>

          <nav className="space-y-1" aria-label="Основная навигация">
            {NAV_ITEMS.map((item) => {
              const Icon = item.icon;
              const isActive = activeTab === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => setActiveTab(item.id)}
                  className={`w-full flex items-center justify-between gap-2 rounded-xl px-3 py-2.5 text-sm font-medium transition-colors ${
                    isActive
                      ? "bg-blue-50 text-blue-700"
                      : "text-slate-700 hover:bg-slate-100"
                  }`}
                >
                  <span className="flex items-center gap-2.5">
                    <Icon className="h-4 w-4 shrink-0" />
                    <span>{item.label}</span>
                  </span>
                  {item.id === "downloader" && activeCount > 0 && (
                    <span className="rounded-full bg-blue-600 px-2 py-0.5 text-[11px] font-semibold text-white tabular-nums">
                      {activeCount}
                    </span>
                  )}
                  {item.id === "components" && missingComponents && (
                    <span
                      className="h-2 w-2 rounded-full bg-amber-500"
                      title="Требуется установка компонентов"
                    />
                  )}
                </button>
              );
            })}
          </nav>
        </div>

        {missingComponents && (
          <button
            type="button"
            onClick={() => setSetupWizardOpen(true)}
            className="flex items-start gap-2 rounded-xl border border-amber-200 bg-amber-50 p-3 text-left hover:bg-amber-100/70 transition-colors"
          >
            <AlertTriangle className="h-4 w-4 text-amber-600 shrink-0 mt-0.5" />
            <div className="text-xs text-amber-900 leading-snug">
              <span className="font-medium block">Движки не настроены</span>
              <span className="text-amber-800">Нажмите для установки</span>
            </div>
          </button>
        )}
      </aside>

      {/* Main workspace */}
      <main className="flex-1 min-w-0 overflow-y-auto p-6">
        <div className="mx-auto max-w-4xl">
          {!bootstrapped ? (
            <div className="flex items-center justify-center py-24 text-slate-500 gap-2.5">
              <Loader2 className="h-5 w-5 animate-spin text-blue-600" />
              <span className="text-sm">Загрузка настроек и проверка движков...</span>
            </div>
          ) : bootstrapError ? (
            <ErrorAlert error={bootstrapError} />
          ) : (
            <>
              {activeTab === "downloader" && <DownloaderView />}
              {activeTab === "history" && (
                <div className="rounded-2xl border border-slate-200 bg-white p-6 text-sm text-slate-600">
                  История загрузок загружается...
                </div>
              )}
              {activeTab === "components" && (
                <div className="rounded-2xl border border-slate-200 bg-white p-6 text-sm text-slate-600">
                  Менеджер компонентов загружается...
                </div>
              )}
              {activeTab === "settings" && (
                <div className="rounded-2xl border border-slate-200 bg-white p-6 text-sm text-slate-600">
                  Настройки загружаются...
                </div>
              )}
            </>
          )}
        </div>
      </main>

      <SetupWizardModal />
    </div>
  );
}

export default App;
