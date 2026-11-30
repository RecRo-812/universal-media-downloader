import { useState } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  Download,
  HardDrive,
  Loader2,
  RefreshCw,
  ShieldCheck,
} from "lucide-react";
import {
  normalizeAppError,
  type AppError,
  type EngineKind,
} from "@/api/tauri";
import { useAppStore } from "@/store/appStore";
import { formatBytes } from "@/utils/formatBytes";
import { ErrorAlert } from "@/components/ErrorAlert";

const ENGINE_DETAILS: Record<
  EngineKind,
  { name: string; role: string; source: string }
> = {
  yt_dlp: {
    name: "yt-dlp.exe",
    role: "Загрузка видео и аудио с YouTube, TikTok, VK, Twitch и др.",
    source: "yt-dlp/yt-dlp",
  },
  ffmpeg: {
    name: "FFmpeg + FFprobe",
    role: "Объединение дорожек, обрезка по таймкоду и конвертация в MP4/MP3",
    source: "BtbN/FFmpeg-Builds",
  },
  deno: {
    name: "deno.exe",
    role: "JavaScript-среда для решения проверок YouTube",
    source: "denoland/deno",
  },
};

export function ComponentsView() {
  const components = useAppStore((s) => s.components);
  const componentProgress = useAppStore((s) => s.componentProgress);
  const installing = useAppStore((s) => s.installingComponents);
  const pathsInfo = useAppStore((s) => s.pathsInfo);
  const queue = useAppStore((s) => s.queue);
  const refreshComponents = useAppStore((s) => s.refreshComponents);
  const installComponents = useAppStore((s) => s.installComponents);
  const importSystemComponents = useAppStore((s) => s.importSystemComponents);

  const [error, setError] = useState<AppError | null>(null);
  const [statusMessage, setStatusMessage] = useState<string | null>(null);

  const activeDownloads = queue.filter(
    (j) =>
      j.status === "queued" ||
      j.status === "downloading" ||
      j.status === "postprocessing",
  ).length;

  const updateBlocked = activeDownloads > 0 || installing;
  const pcMissing = components
    .filter((c) => (!c.installed || !c.valid) && Boolean(c.system_path))
    .map((c) => c.kind);

  const handleUpdate = async (targets: EngineKind[], label: string) => {
    setError(null);
    setStatusMessage(null);
    try {
      await installComponents(targets);
      setStatusMessage(`${label} успешно установлено и проверено по SHA-256.`);
    } catch (err) {
      setError(normalizeAppError(err));
    }
  };

  const handleImportFromPc = async (targets: EngineKind[], label: string) => {
    setError(null);
    setStatusMessage(null);
    try {
      await importSystemComponents(targets);
      setStatusMessage(`${label} успешно перенесено с вашего ПК в папку приложения.`);
    } catch (err) {
      setError(normalizeAppError(err));
    }
  };

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-lg font-semibold text-slate-900">
            Внешние компоненты
          </h1>
          <p className="text-xs text-slate-500 mt-0.5">
            Приложение проверяет движки у себя в папке и на ПК; при загрузке с GitHub выполняется проверка SHA-256
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            disabled={installing}
            onClick={() => void refreshComponents()}
            className="inline-flex items-center gap-1.5 rounded-xl border border-slate-300 bg-white px-3 py-2 text-xs font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-50 transition-colors"
          >
            <RefreshCw className="h-3.5 w-3.5" />
            Проверить статус
          </button>

          {pcMissing.length > 0 && (
            <button
              type="button"
              disabled={updateBlocked}
              onClick={() => void handleImportFromPc(pcMissing, "Найденные на ПК компоненты")}
              className="inline-flex items-center gap-1.5 rounded-xl bg-emerald-600 px-3.5 py-2 text-xs font-medium text-white hover:bg-emerald-700 disabled:opacity-50 transition-colors"
            >
              <HardDrive className="h-3.5 w-3.5" />
              Подхватить с ПК ({pcMissing.length})
            </button>
          )}

          <button
            type="button"
            disabled={updateBlocked}
            onClick={() =>
              void handleUpdate(
                ["yt_dlp", "ffmpeg", "deno"],
                "Все компоненты",
              )
            }
            title={
              activeDownloads > 0
                ? "Дождитесь завершения активных загрузок"
                : undefined
            }
            className="inline-flex items-center gap-1.5 rounded-xl bg-blue-600 px-4 py-2 text-xs font-medium text-white hover:bg-blue-700 disabled:opacity-50 transition-colors"
          >
            {installing ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            ) : (
              <Download className="h-3.5 w-3.5" />
            )}
            Проверить и обновить всё
          </button>
        </div>
      </div>

      {activeDownloads > 0 && (
        <div className="flex items-center gap-2.5 rounded-xl border border-amber-200 bg-amber-50 p-3.5 text-xs text-amber-900">
          <AlertTriangle className="h-4 w-4 text-amber-600 shrink-0" />
          <span>
            Обновление компонентов временно заблокировано, пока идут активные загрузки ({activeDownloads}).
          </span>
        </div>
      )}

      {statusMessage && (
        <div className="flex items-center gap-2 rounded-xl border border-emerald-200 bg-emerald-50 p-3.5 text-xs font-medium text-emerald-900">
          <ShieldCheck className="h-4 w-4 text-emerald-600 shrink-0" />
          <span>{statusMessage}</span>
        </div>
      )}

      {error && <ErrorAlert error={error} />}

      <div className="space-y-3">
        {components.map((item) => {
          const info = ENGINE_DETAILS[item.kind];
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
              className="rounded-2xl border border-slate-200 bg-white p-4 space-y-3"
            >
              <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
                <div className="min-w-0 space-y-1">
                  <div className="flex flex-wrap items-center gap-2">
                    <h2 className="text-sm font-semibold text-slate-900">
                      {info.name}
                    </h2>
                    {isReady ? (
                      <span className="inline-flex items-center gap-1 rounded-full bg-emerald-50 px-2.5 py-0.5 text-xs font-medium text-emerald-700">
                        <CheckCircle2 className="h-3.5 w-3.5" />
                        Установлен
                      </span>
                    ) : isCorrupted ? (
                      <span className="inline-flex items-center gap-1 rounded-full bg-amber-50 px-2.5 py-0.5 text-xs font-medium text-amber-800">
                        <AlertTriangle className="h-3.5 w-3.5" />
                        Повреждён
                      </span>
                    ) : (
                      <span className="inline-flex items-center gap-1 rounded-full bg-red-50 px-2.5 py-0.5 text-xs font-medium text-red-700">
                        Не найден
                      </span>
                    )}

                    {item.version && (
                      <span className="rounded-md bg-slate-100 px-2 py-0.5 text-[11px] font-medium text-slate-700 tabular-nums">
                        Версия: {item.version}
                      </span>
                    )}
                  </div>
                  <p className="text-xs text-slate-600">{info.role}</p>
                  <p className="text-[11px] text-slate-400 truncate" title={item.path}>
                    Путь: {item.path}
                  </p>
                  {item.system_path && (
                    <p
                      className="text-[11px] text-emerald-700 truncate"
                      title={item.system_path}
                    >
                      Найдено на ПК{item.system_version ? ` (${item.system_version})` : ""}:{" "}
                      {item.system_path}
                    </p>
                  )}
                </div>

                <div className="flex items-center gap-2 shrink-0">
                  {item.system_path && !isReady && (
                    <button
                      type="button"
                      disabled={updateBlocked}
                      onClick={() => void handleImportFromPc([item.kind], info.name)}
                      className="inline-flex items-center justify-center gap-1.5 rounded-xl border border-emerald-300 bg-emerald-50 px-3 py-2 text-xs font-medium text-emerald-800 hover:bg-emerald-100 disabled:opacity-50 transition-colors"
                    >
                      <HardDrive className="h-3.5 w-3.5" />
                      Взять с ПК
                    </button>
                  )}

                  <button
                    type="button"
                    disabled={updateBlocked}
                    onClick={() => void handleUpdate([item.kind], info.name)}
                    className="inline-flex items-center justify-center gap-1.5 rounded-xl border border-slate-300 bg-white px-3.5 py-2 text-xs font-medium text-slate-800 hover:bg-slate-50 disabled:opacity-50 transition-colors"
                  >
                    <RefreshCw className="h-3.5 w-3.5" />
                    {isReady ? "Обновить" : "Скачать"}
                  </button>
                </div>
              </div>

              {prog && installing && (
                <div className="space-y-1.5">
                  <div className="flex items-center justify-between text-xs text-slate-600 tabular-nums">
                    <span>
                      {prog.stage === "checking"
                        ? "Проверка релиза на GitHub..."
                        : prog.stage === "downloading"
                          ? "Скачивание..."
                          : prog.stage === "verifying"
                            ? "Проверка SHA-256..."
                            : prog.stage === "extracting"
                              ? "Распаковка..."
                              : "Скачано и установлено"}
                    </span>
                    <span>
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
                        prog.stage === "done" ? "bg-emerald-600" : "bg-blue-600"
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
      </div>

      {pathsInfo && (
        <div className="rounded-2xl border border-slate-200 bg-slate-50/80 p-4 text-xs text-slate-600 space-y-1">
          <div className="font-medium text-slate-800">Каталоги хранения данных:</div>
          <div className="truncate">Движки: {pathsInfo.bin_dir}</div>
          <div className="truncate">Настройки и история: {pathsInfo.data_dir}</div>
          <div className="truncate">Логи: {pathsInfo.log_dir}</div>
        </div>
      )}
    </div>
  );
}
