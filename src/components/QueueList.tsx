import { useEffect, useState } from "react";
import {
  CheckCircle2,
  Clock,
  ExternalLink,
  FolderOpen,
  Loader2,
  RotateCcw,
  Scissors,
  Timer,
  XCircle,
  Ban,
} from "lucide-react";
import {
  normalizeAppError,
  tauriApi,
  type AppError,
  type JobStatus,
  type QueueJobSnapshot,
} from "@/api/tauri";
import { useAppStore } from "@/store/appStore";
import { formatBytes, formatSpeed } from "@/utils/formatBytes";
import { formatSecondsToTimecode } from "@/utils/timeRange";
import { ErrorAlert } from "@/components/ErrorAlert";

function statusMeta(status: JobStatus): {
  label: string;
  badgeClass: string;
} {
  switch (status) {
    case "queued":
      return {
        label: "В очереди",
        badgeClass: "bg-slate-100 text-slate-700",
      };
    case "downloading":
      return {
        label: "Загрузка",
        badgeClass: "bg-blue-50 text-blue-700",
      };
    case "postprocessing":
      return {
        label: "Обработка (FFmpeg)",
        badgeClass: "bg-indigo-50 text-indigo-700",
      };
    case "completed":
      return {
        label: "Готово",
        badgeClass: "bg-emerald-50 text-emerald-700",
      };
    case "cancelled":
      return {
        label: "Отменено",
        badgeClass: "bg-amber-50 text-amber-800",
      };
    case "failed":
      return {
        label: "Ошибка",
        badgeClass: "bg-red-50 text-red-700",
      };
  }
}

function StatusIcon({ status }: { status: JobStatus }) {
  switch (status) {
    case "queued":
      return <Clock className="h-3.5 w-3.5" />;
    case "downloading":
    case "postprocessing":
      return <Loader2 className="h-3.5 w-3.5 animate-spin" />;
    case "completed":
      return <CheckCircle2 className="h-3.5 w-3.5" />;
    case "cancelled":
      return <Ban className="h-3.5 w-3.5" />;
    case "failed":
      return <XCircle className="h-3.5 w-3.5" />;
  }
}

function RemainingTimer({
  status,
  etaSec,
}: {
  status: JobStatus;
  etaSec: number | null;
}) {
  const [displayEta, setDisplayEta] = useState<number | null>(etaSec);

  useEffect(() => {
    setDisplayEta(etaSec);
  }, [etaSec]);

  useEffect(() => {
    if (status !== "downloading" || displayEta == null || displayEta <= 0) {
      return;
    }
    const id = window.setInterval(() => {
      setDisplayEta((prev) => (prev != null && prev > 1 ? prev - 1 : prev));
    }, 1000);
    return () => window.clearInterval(id);
  }, [status, displayEta != null]);

  if (status === "postprocessing") {
    return (
      <span className="inline-flex items-center gap-1 rounded-md bg-indigo-50 px-2 py-0.5 text-xs font-medium text-indigo-700">
        <Timer className="h-3.5 w-3.5" />
        Сборка файла...
      </span>
    );
  }

  if (status !== "downloading") {
    return null;
  }

  return (
    <span className="inline-flex items-center gap-1 rounded-md bg-blue-50 px-2 py-0.5 text-xs font-medium text-blue-800 tabular-nums">
      <Timer className="h-3.5 w-3.5" />
      {displayEta != null
        ? `Осталось: ${formatSecondsToTimecode(displayEta)}`
        : "Расчёт времени..."}
    </span>
  );
}

export function QueueList() {
  const queue = useAppStore((s) => s.queue);
  const cancelDownload = useAppStore((s) => s.cancelDownload);
  const retryDownload = useAppStore((s) => s.retryDownload);
  const [actionError, setActionError] = useState<AppError | null>(null);

  const handleOpenFile = async (job: QueueJobSnapshot) => {
    if (!job.file_path) return;
    setActionError(null);
    try {
      await tauriApi.openDownloadedFile(job.file_path);
    } catch (err) {
      setActionError(normalizeAppError(err));
    }
  };

  const handleRevealFolder = async (job: QueueJobSnapshot) => {
    setActionError(null);
    try {
      await tauriApi.revealInFolder(job.file_path ?? job.output_dir);
    } catch (err) {
      setActionError(normalizeAppError(err));
    }
  };

  const handleRetry = async (jobId: string) => {
    setActionError(null);
    try {
      await retryDownload(jobId);
    } catch (err) {
      setActionError(normalizeAppError(err));
    }
  };

  return (
    <section className="space-y-3">
      <div className="flex items-center justify-between">
        <h2 className="text-base font-semibold text-slate-900">
          Очередь загрузок
        </h2>
        {queue.length > 0 && (
          <span className="text-xs text-slate-500 tabular-nums">
            Задач: {queue.length}
          </span>
        )}
      </div>

      {actionError && <ErrorAlert error={actionError} compact />}

      {queue.length === 0 ? (
        <div className="rounded-xl border border-dashed border-slate-300 bg-white/60 p-8 text-center">
          <p className="text-sm font-medium text-slate-700">
            Очередь загрузок пока пуста
          </p>
          <p className="text-xs text-slate-500 mt-1">
            Вставьте ссылку сверху, выберите качество и нажмите «Скачать» — файлы появятся здесь.
          </p>
        </div>
      ) : (
        <div className="space-y-3">
          {queue.map((job) => {
            const meta = statusMeta(job.status);
            const isActive =
              job.status === "queued" ||
              job.status === "downloading" ||
              job.status === "postprocessing";
            const pct = Math.min(100, Math.max(0, Math.round(job.percent || 0)));

            return (
              <article
                key={job.id}
                className="rounded-xl border border-slate-200 bg-white p-4 space-y-3"
              >
                <div className="flex items-start justify-between gap-3">
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-2 mb-1">
                      <span
                        className={`inline-flex items-center gap-1 rounded-full px-2.5 py-0.5 text-xs font-medium ${meta.badgeClass}`}
                      >
                        <StatusIcon status={job.status} />
                        {meta.label}
                      </span>
                      <span className="rounded-md bg-slate-100 px-2 py-0.5 text-[11px] font-medium text-slate-700">
                        {job.extractor}
                      </span>
                      <span className="rounded-md bg-slate-100 px-2 py-0.5 text-[11px] text-slate-700">
                        {job.quality_label}
                      </span>
                      {job.clip_range && (
                        <span className="inline-flex items-center gap-1 rounded-md bg-blue-50 px-2 py-0.5 text-[11px] font-medium text-blue-800 tabular-nums">
                          <Scissors className="h-3 w-3" />
                          {job.clip_range}
                        </span>
                      )}
                      <RemainingTimer status={job.status} etaSec={job.eta_sec} />
                    </div>
                    <h3
                      className="text-sm font-medium text-slate-900 truncate"
                      title={job.title}
                    >
                      {job.title}
                    </h3>
                  </div>

                  <div className="flex items-center gap-1.5 shrink-0">
                    {isActive && (
                      <button
                        type="button"
                        onClick={() => cancelDownload(job.id)}
                        className="rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50 transition-colors"
                      >
                        Отменить
                      </button>
                    )}

                    {(job.status === "failed" || job.status === "cancelled") && (
                      <button
                        type="button"
                        onClick={() => handleRetry(job.id)}
                        className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50 transition-colors"
                      >
                        <RotateCcw className="h-3.5 w-3.5" />
                        Повторить
                      </button>
                    )}

                    {job.status === "completed" && job.file_path && (
                      <>
                        <button
                          type="button"
                          onClick={() => handleOpenFile(job)}
                          className="inline-flex items-center gap-1.5 rounded-lg bg-blue-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-blue-700 transition-colors"
                        >
                          <ExternalLink className="h-3.5 w-3.5" />
                          Открыть файл
                        </button>
                        <button
                          type="button"
                          onClick={() => handleRevealFolder(job)}
                          className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50 transition-colors"
                        >
                          <FolderOpen className="h-3.5 w-3.5" />
                          Показать в папке
                        </button>
                      </>
                    )}
                  </div>
                </div>

                {(job.status === "downloading" || job.status === "postprocessing") && (
                  <div className="space-y-1.5">
                    <div className="h-2 w-full rounded-full bg-slate-100 overflow-hidden">
                      <div
                        className={`h-full rounded-full transition-all duration-150 ${
                          job.status === "postprocessing"
                            ? "bg-indigo-600 animate-pulse"
                            : "bg-blue-600"
                        }`}
                        style={{
                          width: `${
                            job.status === "postprocessing" ? 100 : Math.max(pct, 4)
                          }%`,
                        }}
                      />
                    </div>
                    <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-slate-600 tabular-nums">
                      <span>
                        {job.status === "postprocessing"
                          ? "Склейка и обработка через FFmpeg..."
                          : `${pct}%${
                              job.downloaded_bytes != null
                                ? ` · ${formatBytes(job.downloaded_bytes)}${
                                    job.total_bytes != null &&
                                    job.total_bytes >= job.downloaded_bytes
                                      ? ` / ${formatBytes(job.total_bytes)}`
                                      : ""
                                  }`
                                : ""
                            }`}
                      </span>
                      {job.status === "downloading" && job.speed_bps != null && (
                        <span>Скорость: {formatSpeed(job.speed_bps)}</span>
                      )}
                    </div>
                  </div>
                )}

                {job.status === "completed" && job.file_size_bytes != null && (
                  <p className="text-xs text-slate-500 tabular-nums">
                    Размер файла: {formatBytes(job.file_size_bytes)}
                  </p>
                )}

                {job.status === "failed" && job.error && (
                  <ErrorAlert error={job.error} compact />
                )}
              </article>
            );
          })}
        </div>
      )}
    </section>
  );
}
