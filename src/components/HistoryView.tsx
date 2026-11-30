import { useEffect, useState } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  ExternalLink,
  Film,
  FolderOpen,
  RotateCcw,
  Scissors,
  Search,
  Trash2,
  XCircle,
} from "lucide-react";
import {
  normalizeAppError,
  tauriApi,
  type AppError,
  type HistoryEntry,
  type JobStatus,
} from "@/api/tauri";
import { useAppStore } from "@/store/appStore";
import { formatBytes } from "@/utils/formatBytes";
import { formatSecondsToTimecode } from "@/utils/timeRange";
import { ErrorAlert } from "@/components/ErrorAlert";

function formatDateRu(unixSec: number): string {
  return new Date(unixSec * 1000).toLocaleString("ru-RU", {
    day: "2-digit",
    month: "2-digit",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export function HistoryView() {
  const history = useAppStore((s) => s.history);
  const extractors = useAppStore((s) => s.historyExtractors);
  const filter = useAppStore((s) => s.historyFilter);
  const loadHistory = useAppStore((s) => s.loadHistory);
  const deleteHistoryEntry = useAppStore((s) => s.deleteHistoryEntry);
  const clearHistory = useAppStore((s) => s.clearHistory);
  const requestRedownload = useAppStore((s) => s.requestRedownload);

  const [searchDraft, setSearchDraft] = useState(filter.search);
  const [confirmClearOpen, setConfirmClearOpen] = useState(false);
  const [clearDeleteFiles, setClearDeleteFiles] = useState(false);
  const [pendingDeleteId, setPendingDeleteId] = useState<string | null>(null);
  const [actionError, setActionError] = useState<AppError | null>(null);

  useEffect(() => {
    void loadHistory();
  }, [loadHistory]);

  useEffect(() => {
    const timer = window.setTimeout(() => {
      if (searchDraft !== filter.search) {
        void loadHistory({ search: searchDraft });
      }
    }, 180);
    return () => window.clearTimeout(timer);
  }, [searchDraft, filter.search, loadHistory]);

  const handleOpen = async (entry: HistoryEntry) => {
    if (!entry.file_path || !entry.file_exists) return;
    setActionError(null);
    try {
      await tauriApi.openDownloadedFile(entry.file_path);
    } catch (err) {
      setActionError(normalizeAppError(err));
      void loadHistory();
    }
  };

  const handleReveal = async (entry: HistoryEntry) => {
    if (!entry.file_path) return;
    setActionError(null);
    try {
      await tauriApi.revealInFolder(entry.file_path);
    } catch (err) {
      setActionError(normalizeAppError(err));
      void loadHistory();
    }
  };

  const handleClear = async () => {
    setActionError(null);
    try {
      await clearHistory(clearDeleteFiles);
      setConfirmClearOpen(false);
      setClearDeleteFiles(false);
    } catch (err) {
      setActionError(normalizeAppError(err));
    }
  };

  const handleDeleteOne = async (id: string, deleteFile: boolean) => {
    setActionError(null);
    try {
      await deleteHistoryEntry(id, deleteFile);
      setPendingDeleteId(null);
    } catch (err) {
      setActionError(normalizeAppError(err));
    }
  };

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-lg font-semibold text-slate-900">
            История загрузок
          </h1>
          <p className="text-xs text-slate-500 mt-0.5">
            Все завершённые и ошибочные загрузки с проверкой наличия файла на диске
          </p>
        </div>

        {history.length > 0 && (
          <button
            type="button"
            onClick={() => setConfirmClearOpen((v) => !v)}
            className="inline-flex items-center gap-1.5 rounded-xl border border-slate-300 bg-white px-3 py-2 text-xs font-medium text-slate-700 hover:bg-slate-50 transition-colors"
          >
            <Trash2 className="h-3.5 w-3.5 text-slate-500" />
            Очистить историю
          </button>
        )}
      </div>

      {confirmClearOpen && (
        <div className="rounded-xl border border-amber-200 bg-amber-50 p-4 space-y-3">
          <p className="text-sm font-medium text-amber-950">
            Очистить список истории загрузок?
          </p>
          <label className="flex items-center gap-2 text-xs text-amber-900 cursor-pointer select-none">
            <input
              type="checkbox"
              checked={clearDeleteFiles}
              onChange={(e) => setClearDeleteFiles(e.target.checked)}
              className="h-4 w-4 rounded border-amber-400 text-red-600"
            />
            <span>Удалить также скачанные файлы с диска (по умолчанию удаляются только записи)</span>
          </label>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={handleClear}
              className="rounded-lg bg-red-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-red-700 transition-colors"
            >
              {clearDeleteFiles ? "Удалить записи и файлы" : "Очистить только список"}
            </button>
            <button
              type="button"
              onClick={() => {
                setConfirmClearOpen(false);
                setClearDeleteFiles(false);
              }}
              className="rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50 transition-colors"
            >
              Отмена
            </button>
          </div>
        </div>
      )}

      {/* Search & filters */}
      <div className="rounded-2xl border border-slate-200 bg-white p-4 grid grid-cols-1 md:grid-cols-[1fr_180px_180px] gap-3">
        <div className="relative flex items-center">
          <Search className="h-4 w-4 text-slate-400 absolute left-3 pointer-events-none" />
          <input
            type="text"
            value={searchDraft}
            onChange={(e) => setSearchDraft(e.target.value)}
            placeholder="Поиск по названию или ссылке..."
            className="w-full rounded-xl border border-slate-300 bg-white pl-9 pr-3 py-2 text-sm text-slate-900 placeholder:text-slate-400 focus:border-blue-600 focus:outline-none focus:ring-2 focus:ring-blue-600/20"
          />
        </div>

        <select
          aria-label="Фильтр по сайту"
          value={filter.extractor}
          onChange={(e) => void loadHistory({ extractor: e.target.value })}
          className="rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm text-slate-900 focus:border-blue-600 focus:outline-none focus:ring-2 focus:ring-blue-600/20"
        >
          <option value="">Все сайты</option>
          {extractors.map((ext) => (
            <option key={ext} value={ext}>
              {ext}
            </option>
          ))}
        </select>

        <select
          aria-label="Фильтр по статусу"
          value={filter.status}
          onChange={(e) =>
            void loadHistory({ status: e.target.value as JobStatus | "all" })
          }
          className="rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm text-slate-900 focus:border-blue-600 focus:outline-none focus:ring-2 focus:ring-blue-600/20"
        >
          <option value="all">Все статусы</option>
          <option value="completed">Успешные</option>
          <option value="failed">Ошибки</option>
        </select>
      </div>

      {actionError && <ErrorAlert error={actionError} compact />}

      {history.length === 0 ? (
        <div className="rounded-2xl border border-dashed border-slate-300 bg-white/70 p-10 text-center">
          <p className="text-sm font-medium text-slate-700">
            В истории пока нет подходящих записей
          </p>
          <p className="text-xs text-slate-500 mt-1">
            После завершения загрузок здесь появятся все файлы, статусы и быстрые действия.
          </p>
        </div>
      ) : (
        <div className="space-y-3">
          {history.map((entry) => {
            const isSuccess = entry.status === "completed";
            const missingPath = isSuccess && !entry.file_path;
            const fileMissing = isSuccess && Boolean(entry.file_path) && !entry.file_exists;

            return (
              <article
                key={entry.id}
                className="rounded-2xl border border-slate-200 bg-white p-4 space-y-3"
              >
                <div className="flex flex-col sm:flex-row gap-3.5">
                  <div className="w-full sm:w-32 aspect-video rounded-xl bg-slate-100 overflow-hidden shrink-0 flex items-center justify-center border border-slate-200">
                    {entry.thumbnail_url ? (
                      <img
                        src={entry.thumbnail_url}
                        alt={entry.title}
                        className="h-full w-full object-cover"
                      />
                    ) : (
                      <Film className="h-6 w-6 text-slate-400" />
                    )}
                  </div>

                  <div className="min-w-0 flex-1 space-y-1.5">
                    <div className="flex flex-wrap items-center gap-1.5">
                      {isSuccess ? (
                        <span className="inline-flex items-center gap-1 rounded-full bg-emerald-50 px-2.5 py-0.5 text-xs font-medium text-emerald-700">
                          <CheckCircle2 className="h-3.5 w-3.5" />
                          Готово
                        </span>
                      ) : (
                        <span className="inline-flex items-center gap-1 rounded-full bg-red-50 px-2.5 py-0.5 text-xs font-medium text-red-700">
                          <XCircle className="h-3.5 w-3.5" />
                          Ошибка
                        </span>
                      )}

                      <span className="rounded-md bg-slate-100 px-2 py-0.5 text-[11px] font-medium text-slate-700">
                        {entry.extractor}
                      </span>
                      <span className="rounded-md bg-slate-100 px-2 py-0.5 text-[11px] text-slate-700">
                        {entry.quality_label}
                      </span>
                      {entry.clip_range && (
                        <span className="inline-flex items-center gap-1 rounded-md bg-blue-50 px-2 py-0.5 text-[11px] font-medium text-blue-800 tabular-nums">
                          <Scissors className="h-3 w-3" />
                          {entry.clip_range}
                        </span>
                      )}
                      {fileMissing && (
                        <span className="inline-flex items-center gap-1 rounded-md bg-amber-50 px-2 py-0.5 text-[11px] font-medium text-amber-800">
                          <AlertTriangle className="h-3 w-3" />
                          Файл перемещён или удалён
                        </span>
                      )}
                      {missingPath && (
                        <span className="inline-flex items-center gap-1 rounded-md bg-slate-100 px-2 py-0.5 text-[11px] font-medium text-slate-600">
                          <AlertTriangle className="h-3 w-3" />
                          Путь файла не зафиксирован
                        </span>
                      )}
                    </div>

                    <h3
                      className="text-sm font-semibold text-slate-900 truncate"
                      title={entry.title}
                    >
                      {entry.title}
                    </h3>

                    <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-slate-500 tabular-nums">
                      <span>{formatDateRu(entry.created_at)}</span>
                      {entry.duration_sec != null && (
                        <span>Длительность: {formatSecondsToTimecode(entry.duration_sec)}</span>
                      )}
                      {entry.file_size_bytes != null && (
                        <span>Размер: {formatBytes(entry.file_size_bytes)}</span>
                      )}
                    </div>

                    {entry.error_message && (
                      <p className="text-xs text-red-700">{entry.error_message}</p>
                    )}
                  </div>
                </div>

                <div className="flex flex-wrap items-center justify-between gap-2 pt-1 border-t border-slate-100">
                  <div className="flex flex-wrap items-center gap-2">
                    <button
                      type="button"
                      disabled={!isSuccess || !entry.file_exists || !entry.file_path}
                      onClick={() => handleOpen(entry)}
                      className="inline-flex items-center gap-1.5 rounded-lg bg-blue-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-blue-700 disabled:bg-slate-200 disabled:text-slate-500 transition-colors"
                    >
                      <ExternalLink className="h-3.5 w-3.5" />
                      Открыть файл
                    </button>

                    <button
                      type="button"
                      disabled={!entry.file_path || !entry.file_exists}
                      onClick={() => handleReveal(entry)}
                      className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-50 transition-colors"
                    >
                      <FolderOpen className="h-3.5 w-3.5" />
                      Показать в папке
                    </button>

                    <button
                      type="button"
                      onClick={() => requestRedownload(entry.url)}
                      className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50 transition-colors"
                    >
                      <RotateCcw className="h-3.5 w-3.5" />
                      Скачать заново
                    </button>
                  </div>

                  {pendingDeleteId === entry.id ? (
                    <div className="flex flex-wrap items-center gap-1.5">
                      <button
                        type="button"
                        onClick={() => void handleDeleteOne(entry.id, false)}
                        className="rounded-lg bg-slate-800 px-2.5 py-1 text-xs font-medium text-white hover:bg-slate-900"
                      >
                        Только из списка
                      </button>
                      {entry.file_exists && (
                        <button
                          type="button"
                          onClick={() => void handleDeleteOne(entry.id, true)}
                          className="rounded-lg bg-red-600 px-2.5 py-1 text-xs font-medium text-white hover:bg-red-700"
                        >
                          Удалить и файл
                        </button>
                      )}
                      <button
                        type="button"
                        onClick={() => setPendingDeleteId(null)}
                        className="rounded-lg border border-slate-300 bg-white px-2.5 py-1 text-xs text-slate-700 hover:bg-slate-50"
                      >
                        Отмена
                      </button>
                    </div>
                  ) : (
                    <button
                      type="button"
                      onClick={() => setPendingDeleteId(entry.id)}
                      className="inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-xs font-medium text-slate-500 hover:bg-red-50 hover:text-red-700 transition-colors"
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                      Удалить
                    </button>
                  )}
                </div>
              </article>
            );
          })}
        </div>
      )}
    </div>
  );
}
