import { useEffect, useState } from "react";
import {
  CheckCircle2,
  Download,
  Globe,
  HardDrive,
  Loader2,
  ShieldCheck,
  Wifi,
  X,
  AlertTriangle,
} from "lucide-react";
import {
  normalizeAppError,
  tauriApi,
  type AppError,
  type EngineKind,
  type NetworkDiagnosticsResult,
  type ProxyMode,
} from "@/api/tauri";
import { useAppStore } from "@/store/appStore";
import { formatBytes } from "@/utils/formatBytes";
import { ErrorAlert } from "@/components/ErrorAlert";

const ENGINE_LABELS: Record<EngineKind, { title: string; subtitle: string }> = {
  yt_dlp: {
    title: "yt-dlp.exe",
    subtitle: "Основной загрузчик видео и аудио с сотен сайтов",
  },
  ffmpeg: {
    title: "FFmpeg + FFprobe",
    subtitle: "Склейка видео и звука, обрезка по таймкоду, конвертация MP3/MP4",
  },
  deno: {
    title: "Deno",
    subtitle: "JavaScript-движок для корректного разбора защищённых ссылок YouTube",
  },
};

function stageLabel(stage?: string): string {
  switch (stage) {
    case "checking":
      return "Поиск последнего релиза на GitHub...";
    case "downloading":
      return "Скачивание...";
    case "verifying":
      return "Проверка контрольной суммы SHA-256...";
    case "extracting":
      return "Распаковка архива...";
    case "done":
      return "Скачано и установлено";
    default:
      return "Ожидание...";
  }
}

export function SetupWizardModal() {
  const open = useAppStore((s) => s.setupWizardOpen);
  const setOpen = useAppStore((s) => s.setSetupWizardOpen);
  const settings = useAppStore((s) => s.settings);
  const components = useAppStore((s) => s.components);
  const componentProgress = useAppStore((s) => s.componentProgress);
  const installing = useAppStore((s) => s.installingComponents);
  const saveSettings = useAppStore((s) => s.saveSettings);
  const installComponents = useAppStore((s) => s.installComponents);
  const importSystemComponents = useAppStore((s) => s.importSystemComponents);

  const [proxyMode, setProxyMode] = useState<ProxyMode>("direct");
  const [proxyUrl, setProxyUrl] = useState("");
  const [testingNet, setTestingNet] = useState(false);
  const [netResult, setNetResult] = useState<NetworkDiagnosticsResult | null>(null);
  const [error, setError] = useState<AppError | null>(null);

  useEffect(() => {
    if (settings) {
      setProxyMode(settings.proxy_mode);
      setProxyUrl(settings.proxy_url ?? "");
    }
  }, [settings, open]);

  if (!open) return null;

  const missingTargets = components
    .filter((c) => !c.installed || !c.valid)
    .map((c) => c.kind);
  const importableFromPc = components
    .filter((c) => (!c.installed || !c.valid) && Boolean(c.system_path))
    .map((c) => c.kind);
  const allReady = components.length > 0 && missingTargets.length === 0;

  const handleTestNetwork = async () => {
    setError(null);
    setTestingNet(true);
    try {
      const proxyArg = proxyMode === "custom" ? proxyUrl.trim() : null;
      const res = await tauriApi.testNetwork(proxyArg);
      setNetResult(res);
    } catch (err) {
      setError(normalizeAppError(err));
      setNetResult(null);
    } finally {
      setTestingNet(false);
    }
  };

  const handleImportFromPc = async (targets: EngineKind[]) => {
    setError(null);
    try {
      await importSystemComponents(targets);
    } catch (err) {
      setError(normalizeAppError(err));
    }
  };

  const handleInstall = async () => {
    if (!settings) return;
    setError(null);
    try {
      await saveSettings({
        ...settings,
        proxy_mode: proxyMode,
        proxy_url: proxyMode === "custom" ? proxyUrl.trim() : settings.proxy_url,
      });

      const targets: EngineKind[] =
        missingTargets.length > 0 ? missingTargets : ["yt_dlp", "ffmpeg", "deno"];
      await installComponents(targets);
    } catch (err) {
      setError(normalizeAppError(err));
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/50 backdrop-blur-[2px] p-4"
      role="dialog"
      aria-modal="true"
      aria-labelledby="setup-wizard-title"
    >
      <div className="w-full max-w-2xl rounded-2xl border border-slate-200 bg-white shadow-xl overflow-hidden flex flex-col max-h-[90vh]">
        <div className="flex items-start justify-between gap-4 border-b border-slate-100 px-6 py-4">
          <div>
            <h2 id="setup-wizard-title" className="text-lg font-semibold text-slate-900">
              Первоначальная настройка компонентов
            </h2>
            <p className="text-sm text-slate-600 mt-1">
              Приложению нужны 3 внешних движка. Их можно подхватить с вашего ПК (если они уже
              установлены) или скачать с GitHub с проверкой SHA-256.
            </p>
          </div>
          {!installing && (
            <button
              type="button"
              onClick={() => setOpen(false)}
              className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-100 hover:text-slate-700 transition-colors"
              aria-label="Закрыть окно"
            >
              <X className="h-5 w-5" />
            </button>
          )}
        </div>

        <div className="overflow-y-auto px-6 py-5 space-y-5">
          {/* Detected on PC banner */}
          {importableFromPc.length > 0 && (
            <section className="rounded-xl border border-emerald-200 bg-emerald-50/80 p-4 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
              <div className="flex items-start gap-2.5">
                <HardDrive className="h-4 w-4 text-emerald-700 shrink-0 mt-0.5" />
                <div className="text-xs text-emerald-950">
                  <div className="font-semibold">
                    Найдены уже установленные на ПК компоненты ({importableFromPc.length})
                  </div>
                  <div className="text-emerald-800 mt-0.5">
                    Можно скопировать их в папку приложения мгновенно — без повторного скачивания с GitHub.
                  </div>
                </div>
              </div>
              <button
                type="button"
                disabled={installing}
                onClick={() => void handleImportFromPc(importableFromPc)}
                className="inline-flex items-center justify-center gap-1.5 rounded-lg bg-emerald-600 px-3.5 py-2 text-xs font-medium text-white hover:bg-emerald-700 disabled:opacity-50 shrink-0 transition-colors"
              >
                <HardDrive className="h-3.5 w-3.5" />
                Подхватить с ПК (0 МБ)
              </button>
            </section>
          )}

          {/* Step 1: Proxy for downloading engines */}
          <section className="rounded-xl border border-slate-200 bg-slate-50/70 p-4 space-y-3">
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-2 text-sm font-medium text-slate-900">
                <Globe className="h-4 w-4 text-blue-600" />
                <span>Подключение к сети и GitHub (опционально)</span>
              </div>
              <button
                type="button"
                onClick={handleTestNetwork}
                disabled={testingNet || installing}
                className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300 bg-white px-2.5 py-1 text-xs font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-50"
              >
                {testingNet ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <Wifi className="h-3.5 w-3.5 text-blue-600" />
                )}
                Проверить связь
              </button>
            </div>

            <div className="grid grid-cols-2 gap-2">
              <button
                type="button"
                disabled={installing}
                onClick={() => setProxyMode("direct")}
                className={`rounded-lg border px-3 py-2 text-left text-xs font-medium transition-colors ${
                  proxyMode === "direct"
                    ? "border-blue-600 bg-blue-50 text-blue-900"
                    : "border-slate-200 bg-white text-slate-700 hover:bg-slate-50"
                }`}
              >
                Напрямую (без прокси)
              </button>
              <button
                type="button"
                disabled={installing}
                onClick={() => setProxyMode("custom")}
                className={`rounded-lg border px-3 py-2 text-left text-xs font-medium transition-colors ${
                  proxyMode === "custom"
                    ? "border-blue-600 bg-blue-50 text-blue-900"
                    : "border-slate-200 bg-white text-slate-700 hover:bg-slate-50"
                }`}
              >
                Свой прокси (HTTP / SOCKS5)
              </button>
            </div>

            {proxyMode === "custom" && (
              <div>
                <input
                  type="text"
                  value={proxyUrl}
                  disabled={installing}
                  onChange={(e) => setProxyUrl(e.target.value)}
                  placeholder="http://127.0.0.1:8080 или socks5h://логин:пароль@хост:1080"
                  className="w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm text-slate-900 placeholder:text-slate-400 focus:border-blue-600 focus:outline-none focus:ring-2 focus:ring-blue-600/20"
                />
                <p className="text-[11px] text-slate-500 mt-1">
                  Этот же прокси будет использоваться и для скачивания видео.
                </p>
              </div>
            )}

            {netResult && (
              <div className="rounded-lg border border-slate-200 bg-white p-2.5 space-y-1">
                {netResult.checks.map((item) => (
                  <div
                    key={item.name}
                    className="flex items-center justify-between text-xs gap-2"
                  >
                    <span className="text-slate-700 truncate">{item.name}</span>
                    <span
                      className={
                        item.ok
                          ? "font-medium text-emerald-700 tabular-nums shrink-0"
                          : "font-medium text-red-700 shrink-0"
                      }
                    >
                      {item.ok
                        ? `Доступен (${item.latency_ms} мс)`
                        : item.error || "Нет доступа"}
                    </span>
                  </div>
                ))}
              </div>
            )}
          </section>

          {/* Step 2: Engine list */}
          <section className="space-y-2.5">
            {components.map((item) => {
              const meta = ENGINE_LABELS[item.kind];
              const prog = componentProgress[item.kind];
              const isReady = (item.installed && item.valid) || prog?.stage === "done";
              const isCorrupted = !isReady && item.installed && !item.valid;
              const pct =
                prog?.total_bytes && prog.total_bytes > 0
                  ? Math.min(100, Math.round((prog.downloaded_bytes / prog.total_bytes) * 100))
                  : null;

              return (
                <div
                  key={item.kind}
                  className="rounded-xl border border-slate-200 bg-white p-3.5"
                >
                  <div className="flex items-center justify-between gap-3">
                    <div className="min-w-0">
                      <div className="flex items-center gap-2">
                        <span className="text-sm font-medium text-slate-900">
                          {meta.title}
                        </span>
                        {item.version && isReady && (
                          <span className="rounded-md bg-slate-100 px-1.5 py-0.5 text-[11px] font-medium text-slate-700 tabular-nums">
                            {item.version}
                          </span>
                        )}
                      </div>
                      <p className="text-xs text-slate-500 mt-0.5">{meta.subtitle}</p>
                      {!isReady && item.system_path && (
                        <p className="text-[11px] text-emerald-700 mt-1 truncate">
                          Найден на ПК{item.system_version ? ` (${item.system_version})` : ""}: {item.system_path}
                        </p>
                      )}
                    </div>

                    <div className="flex items-center gap-2 shrink-0">
                      {!isReady && item.system_path && (
                        <button
                          type="button"
                          disabled={installing}
                          onClick={() => void handleImportFromPc([item.kind])}
                          className="rounded-lg border border-emerald-300 bg-emerald-50 px-2.5 py-1 text-xs font-medium text-emerald-800 hover:bg-emerald-100 disabled:opacity-50"
                        >
                          Взять с ПК
                        </button>
                      )}

                      {isReady ? (
                        <span className="inline-flex items-center gap-1 rounded-full bg-emerald-50 px-2.5 py-1 text-xs font-medium text-emerald-700">
                          <CheckCircle2 className="h-3.5 w-3.5" />
                          Установлен
                        </span>
                      ) : isCorrupted ? (
                        <span className="inline-flex items-center gap-1 rounded-full bg-amber-50 px-2.5 py-1 text-xs font-medium text-amber-800">
                          <AlertTriangle className="h-3.5 w-3.5" />
                          Повреждён
                        </span>
                      ) : (
                        <span className="inline-flex items-center gap-1 rounded-full bg-slate-100 px-2.5 py-1 text-xs font-medium text-slate-600">
                          Не найден
                        </span>
                      )}
                    </div>
                  </div>

                  {prog && installing && (
                    <div className="mt-2.5 space-y-1.5">
                      <div className="flex items-center justify-between text-xs text-slate-600">
                        <span>{stageLabel(prog.stage)}</span>
                        <span className="tabular-nums">
                          {prog.total_bytes
                            ? `${formatBytes(prog.downloaded_bytes)} / ${formatBytes(prog.total_bytes)} (${pct ?? 0}%)`
                            : prog.downloaded_bytes > 0
                              ? formatBytes(prog.downloaded_bytes)
                              : ""}
                        </span>
                      </div>
                      <div className="h-1.5 w-full rounded-full bg-slate-100 overflow-hidden">
                        <div
                          className={`h-full rounded-full transition-all duration-150 ${
                            prog.stage === "done"
                              ? "bg-emerald-600"
                              : "bg-blue-600"
                          }`}
                          style={{
                            width:
                              prog.stage === "done" ||
                              prog.stage === "verifying" ||
                              prog.stage === "extracting"
                                ? "100%"
                                : `${pct ?? 20}%`,
                          }}
                        />
                      </div>
                    </div>
                  )}
                </div>
              );
            })}
          </section>

          {error && <ErrorAlert error={error} compact />}
        </div>

        <div className="flex items-center justify-between gap-3 border-t border-slate-100 bg-slate-50/70 px-6 py-4">
          <div className="flex items-center gap-1.5 text-xs text-slate-500">
            <ShieldCheck className="h-4 w-4 text-emerald-600 shrink-0" />
            <span>Проверка SHA-256 при скачивании с GitHub</span>
          </div>

          <div className="flex items-center gap-2.5">
            {allReady ? (
              <button
                type="button"
                onClick={() => setOpen(false)}
                className="inline-flex items-center gap-2 rounded-xl bg-emerald-600 px-4 py-2 text-sm font-medium text-white hover:bg-emerald-700 transition-colors"
              >
                <CheckCircle2 className="h-4 w-4" />
                Готово — начать работу
              </button>
            ) : (
              <button
                type="button"
                disabled={installing}
                onClick={handleInstall}
                className="inline-flex items-center gap-2 rounded-xl bg-blue-600 px-4 py-2 text-sm font-medium text-white hover:bg-blue-700 disabled:opacity-60 transition-colors"
              >
                {installing ? (
                  <>
                    <Loader2 className="h-4 w-4 animate-spin" />
                    Установка...
                  </>
                ) : (
                  <>
                    <Download className="h-4 w-4" />
                    {missingTargets.length < components.length
                      ? `Скачать недостающие (${missingTargets.length})`
                      : "Установить компоненты"}
                  </>
                )}
              </button>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
