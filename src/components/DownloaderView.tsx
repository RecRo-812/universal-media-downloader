import { useEffect, useMemo, useState } from "react";
import {
  CheckCircle2,
  ClipboardPaste,
  Download,
  Film,
  FolderOpen,
  Loader2,
  Music,
  Search,
  Sparkles,
} from "lucide-react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  normalizeAppError,
  tauriApi,
  type AppError,
  type OutputMode,
  type VideoProbeResult,
} from "@/api/tauri";
import { useAppStore } from "@/store/appStore";
import { formatSecondsToTimecode, validateClipInputs } from "@/utils/timeRange";
import { ErrorAlert } from "@/components/ErrorAlert";
import { TimeRangePicker, type TimeRangeValue } from "@/components/TimeRangePicker";
import { QueueList } from "@/components/QueueList";

const QUALITY_PRESETS: Array<{ height: number; label: string }> = [
  { height: 2160, label: "2160p (4K)" },
  { height: 1440, label: "1440p (2K)" },
  { height: 1080, label: "1080p (Full HD)" },
  { height: 720, label: "720p (HD)" },
  { height: 480, label: "480p" },
  { height: 360, label: "360p" },
];

export function DownloaderView() {
  const settings = useAppStore((s) => s.settings);
  const activeDownloadDir = useAppStore((s) => s.activeDownloadDir);
  const setActiveDownloadDir = useAppStore((s) => s.setActiveDownloadDir);
  const setDefaultDownloadDir = useAppStore((s) => s.setDefaultDownloadDir);
  const enqueueDownload = useAppStore((s) => s.enqueueDownload);
  const redownloadUrl = useAppStore((s) => s.redownloadUrl);
  const clearRedownloadUrl = useAppStore((s) => s.clearRedownloadUrl);

  const [urlInput, setUrlInput] = useState("");
  const [probing, setProbing] = useState(false);
  const [probeError, setProbeError] = useState<AppError | null>(null);
  const [probeResult, setProbeResult] = useState<VideoProbeResult | null>(null);

  const [mode, setMode] = useState<OutputMode>("video_mp4");
  const [maxHeight, setMaxHeight] = useState<number | null>(null);
  const [compatibleMp4, setCompatibleMp4] = useState(true);
  const [saveAsDefault, setSaveAsDefault] = useState(true);
  const [defaultSavedBadge, setDefaultSavedBadge] = useState(false);
  const [clip, setClip] = useState<TimeRangeValue>({
    enabled: false,
    start: "00:00",
    end: "00:30",
    toEnd: false,
    forceKeyframes: false,
  });

  const outputDir = activeDownloadDir || settings?.download_dir || "";
  const isCurrentDefault =
    Boolean(outputDir) && outputDir === settings?.download_dir;

  useEffect(() => {
    if (settings) {
      if (!activeDownloadDir) {
        setActiveDownloadDir(settings.download_dir);
      }
      setCompatibleMp4(settings.compatible_mp4_default);
    }
  }, [settings, activeDownloadDir, setActiveDownloadDir]);

  const runProbe = async (targetUrl: string) => {
    const cleaned = targetUrl.trim();
    if (!cleaned) return;
    setProbing(true);
    setProbeError(null);
    try {
      const res = await tauriApi.probeUrl(cleaned);
      setProbeResult(res);
      setMaxHeight(null);
      if (res.duration_sec != null && res.duration_sec > 0) {
        const defaultEnd = Math.min(30, res.duration_sec);
        setClip((prev) => ({
          ...prev,
          start: "00:00",
          end: formatSecondsToTimecode(defaultEnd),
        }));
      }
    } catch (err) {
      setProbeResult(null);
      setProbeError(normalizeAppError(err));
    } finally {
      setProbing(false);
    }
  };

  useEffect(() => {
    if (redownloadUrl) {
      setUrlInput(redownloadUrl);
      clearRedownloadUrl();
      void runProbe(redownloadUrl);
    }
  }, [redownloadUrl, clearRedownloadUrl]);

  const availableQualityOptions = useMemo(() => {
    if (!probeResult || probeResult.available_heights.length === 0) {
      return [];
    }
    const maxFound = Math.max(...probeResult.available_heights);
    return QUALITY_PRESETS.filter(
      (p) =>
        p.height <= maxFound &&
        probeResult.available_heights.some((h) => h >= p.height || Math.abs(h - p.height) <= 20),
    );
  }, [probeResult]);

  const handlePaste = async () => {
    try {
      const text = await navigator.clipboard.readText();
      if (text) {
        setUrlInput(text.trim());
      }
    } catch {
      // Clipboard access denied; user can paste with Ctrl+V into the field.
    }
  };

  const handleChooseFolder = async () => {
    const selected = await openDialog({
      directory: true,
      multiple: false,
      defaultPath: outputDir || settings?.download_dir,
      title: "Выберите папку для сохранения",
    });
    if (typeof selected === "string" && selected.trim()) {
      setDefaultSavedBadge(false);
      if (saveAsDefault) {
        try {
          await setDefaultDownloadDir(selected);
          setDefaultSavedBadge(true);
        } catch (err) {
          setActiveDownloadDir(selected);
          setProbeError(normalizeAppError(err));
        }
      } else {
        setActiveDownloadDir(selected);
      }
    }
  };

  const handleMakeDefault = async () => {
    if (!outputDir) return;
    setProbeError(null);
    try {
      await setDefaultDownloadDir(outputDir);
      setDefaultSavedBadge(true);
    } catch (err) {
      setProbeError(normalizeAppError(err));
    }
  };

  const clipValidation = clip.enabled
    ? validateClipInputs(clip.start, clip.end, clip.toEnd, probeResult?.duration_sec)
    : { valid: true };

  const handleEnqueue = async () => {
    if (!probeResult || !clipValidation.valid) return;
    setProbeError(null);

    const qualityLabel =
      mode === "audio_mp3"
        ? "MP3"
        : mode === "audio_m4a"
          ? "M4A"
          : maxHeight != null
            ? `${maxHeight}p`
            : "Лучшее";

    try {
      await enqueueDownload({
        title: probeResult.title,
        extractor: probeResult.extractor,
        thumbnail_url: probeResult.thumbnail_url,
        quality_label: qualityLabel,
        duration_sec: probeResult.duration_sec,
        spec: {
          url: probeResult.url,
          output_dir: outputDir || settings?.download_dir || "",
          mode,
          max_height: mode === "video_mp4" ? maxHeight : null,
          compatible_mp4: mode === "video_mp4" ? compatibleMp4 : false,
          clip: clip.enabled
            ? {
                start: clip.start.trim(),
                end: clip.toEnd ? "inf" : clip.end.trim(),
                force_keyframes: clip.forceKeyframes,
              }
            : null,
        },
      });
    } catch (err) {
      setProbeError(normalizeAppError(err));
    }
  };

  return (
    <div className="space-y-6">
      {/* URL input bar */}
      <section className="rounded-2xl border border-slate-200 bg-white p-5 space-y-3">
        <div>
          <h1 className="text-lg font-semibold text-slate-900">
            Скачать видео или аудио
          </h1>
          <p className="text-xs text-slate-500 mt-0.5">
            Вставьте ссылку на ролик с YouTube, Shorts, TikTok, VK, Twitch, Instagram или другого сайта
          </p>
        </div>

        <form
          onSubmit={(e) => {
            e.preventDefault();
            void runProbe(urlInput);
          }}
          className="flex flex-col sm:flex-row gap-2.5"
        >
          <div className="relative flex-1 flex items-center">
            <input
              type="url"
              value={urlInput}
              onChange={(e) => setUrlInput(e.target.value)}
              placeholder="https://www.youtube.com/watch?v=..."
              className="w-full rounded-xl border border-slate-300 bg-white pl-3.5 pr-28 py-2.5 text-sm text-slate-900 placeholder:text-slate-400 focus:border-blue-600 focus:outline-none focus:ring-2 focus:ring-blue-600/20"
            />
            <button
              type="button"
              onClick={handlePaste}
              className="absolute right-1.5 inline-flex items-center gap-1 rounded-lg bg-slate-100 px-2.5 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-200 transition-colors"
            >
              <ClipboardPaste className="h-3.5 w-3.5" />
              Вставить
            </button>
          </div>

          <button
            type="submit"
            disabled={probing || !urlInput.trim()}
            className="inline-flex items-center justify-center gap-2 rounded-xl bg-blue-600 px-5 py-2.5 text-sm font-medium text-white hover:bg-blue-700 disabled:opacity-50 transition-colors shrink-0"
          >
            {probing ? (
              <>
                <Loader2 className="h-4 w-4 animate-spin" />
                Анализ...
              </>
            ) : (
              <>
                <Search className="h-4 w-4" />
                Найти видео
              </>
            )}
          </button>
        </form>

        {probeError && <ErrorAlert error={probeError} />}
      </section>

      {/* Probe preview + download options */}
      {probeResult && (
        <section className="rounded-2xl border border-slate-200 bg-white p-5 space-y-5">
          <div className="flex flex-col sm:flex-row gap-4">
            <div className="w-full sm:w-52 aspect-video rounded-xl bg-slate-100 overflow-hidden shrink-0 flex items-center justify-center border border-slate-200">
              {probeResult.thumbnail_url ? (
                <img
                  src={probeResult.thumbnail_url}
                  alt={probeResult.title}
                  className="h-full w-full object-cover"
                />
              ) : (
                <Film className="h-8 w-8 text-slate-400" />
              )}
            </div>

            <div className="min-w-0 flex-1 space-y-1.5">
              <div className="flex flex-wrap items-center gap-2">
                <span className="rounded-md bg-blue-50 px-2 py-0.5 text-xs font-medium text-blue-800">
                  {probeResult.extractor}
                </span>
                {probeResult.duration_sec != null && (
                  <span className="rounded-md bg-slate-100 px-2 py-0.5 text-xs text-slate-700 tabular-nums">
                    {formatSecondsToTimecode(probeResult.duration_sec)}
                  </span>
                )}
              </div>
              <h2 className="text-base font-semibold text-slate-900 leading-snug">
                {probeResult.title}
              </h2>
              {probeResult.channel && (
                <p className="text-xs text-slate-500">{probeResult.channel}</p>
              )}
            </div>
          </div>

          {/* Format and quality */}
          <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
            <div className="space-y-2">
              <label className="block text-xs font-medium text-slate-700">
                Режим загрузки
              </label>
              <div className="grid grid-cols-3 gap-2">
                <button
                  type="button"
                  onClick={() => setMode("video_mp4")}
                  className={`flex items-center justify-center gap-1.5 rounded-xl border px-3 py-2 text-xs font-medium transition-colors ${
                    mode === "video_mp4"
                      ? "border-blue-600 bg-blue-50 text-blue-900"
                      : "border-slate-200 bg-white text-slate-700 hover:bg-slate-50"
                  }`}
                >
                  <Film className="h-3.5 w-3.5" />
                  Видео (MP4)
                </button>
                <button
                  type="button"
                  onClick={() => setMode("audio_mp3")}
                  className={`flex items-center justify-center gap-1.5 rounded-xl border px-3 py-2 text-xs font-medium transition-colors ${
                    mode === "audio_mp3"
                      ? "border-blue-600 bg-blue-50 text-blue-900"
                      : "border-slate-200 bg-white text-slate-700 hover:bg-slate-50"
                  }`}
                >
                  <Music className="h-3.5 w-3.5" />
                  Аудио (MP3)
                </button>
                <button
                  type="button"
                  onClick={() => setMode("audio_m4a")}
                  className={`flex items-center justify-center gap-1.5 rounded-xl border px-3 py-2 text-xs font-medium transition-colors ${
                    mode === "audio_m4a"
                      ? "border-blue-600 bg-blue-50 text-blue-900"
                      : "border-slate-200 bg-white text-slate-700 hover:bg-slate-50"
                  }`}
                >
                  <Music className="h-3.5 w-3.5" />
                  Аудио (M4A)
                </button>
              </div>
            </div>

            {mode === "video_mp4" && (
              <div className="space-y-2">
                <label
                  htmlFor="quality-select"
                  className="block text-xs font-medium text-slate-700"
                >
                  Качество видео
                </label>
                <select
                  id="quality-select"
                  value={maxHeight == null ? "best" : String(maxHeight)}
                  onChange={(e) =>
                    setMaxHeight(e.target.value === "best" ? null : Number(e.target.value))
                  }
                  className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm text-slate-900 focus:border-blue-600 focus:outline-none focus:ring-2 focus:ring-blue-600/20"
                >
                  <option value="best">Лучшее доступное</option>
                  {availableQualityOptions.map((opt) => (
                    <option key={opt.height} value={opt.height}>
                      {opt.label}
                    </option>
                  ))}
                </select>
              </div>
            )}
          </div>

          {mode === "video_mp4" && (
            <label className="flex items-start gap-2.5 rounded-xl border border-slate-200 bg-slate-50/70 p-3 cursor-pointer select-none">
              <input
                type="checkbox"
                checked={compatibleMp4}
                onChange={(e) => setCompatibleMp4(e.target.checked)}
                className="mt-0.5 h-4 w-4 rounded border-slate-300 text-blue-600"
              />
              <span className="text-xs text-slate-600 leading-relaxed">
                <span className="inline-flex items-center gap-1 font-medium text-slate-900">
                  <Sparkles className="h-3.5 w-3.5 text-blue-600" />
                  Максимальная совместимость MP4 (H.264 + AAC)
                </span>
                <span className="block mt-0.5">
                  Гарантирует открытие в видеоредакторах, Telegram, на iPhone и старых плеерах.
                </span>
              </span>
            </label>
          )}

          {/* Time-range clipping */}
          <TimeRangePicker
            value={clip}
            durationSec={probeResult.duration_sec}
            onChange={setClip}
          />

          {/* Output folder + Download CTA */}
          <div className="flex flex-col sm:flex-row sm:items-end justify-between gap-3 pt-1">
            <div className="min-w-0 flex-1 space-y-2">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <label className="block text-xs font-medium text-slate-700">
                  Папка сохранения
                </label>
                {isCurrentDefault ? (
                  <span className="inline-flex items-center gap-1 text-[11px] font-medium text-emerald-700">
                    <CheckCircle2 className="h-3 w-3" />
                    {defaultSavedBadge ? "Сохранена по умолчанию" : "По умолчанию"}
                  </span>
                ) : (
                  <button
                    type="button"
                    onClick={() => void handleMakeDefault()}
                    className="text-[11px] font-medium text-blue-700 hover:text-blue-800 underline hover:no-underline"
                  >
                    Сделать папкой по умолчанию
                  </button>
                )}
              </div>

              <div className="flex items-center gap-2">
                <input
                  type="text"
                  value={outputDir}
                  readOnly
                  className="w-full rounded-xl border border-slate-200 bg-slate-50 px-3 py-2 text-xs text-slate-700 truncate"
                />
                <button
                  type="button"
                  onClick={() => void handleChooseFolder()}
                  className="inline-flex items-center gap-1.5 rounded-xl border border-slate-300 bg-white px-3 py-2 text-xs font-medium text-slate-700 hover:bg-slate-50 shrink-0 transition-colors"
                >
                  <FolderOpen className="h-3.5 w-3.5" />
                  Выбрать
                </button>
              </div>

              <label className="inline-flex items-center gap-2 text-xs text-slate-600 cursor-pointer select-none">
                <input
                  type="checkbox"
                  checked={saveAsDefault}
                  onChange={(e) => setSaveAsDefault(e.target.checked)}
                  className="h-3.5 w-3.5 rounded border-slate-300 text-blue-600"
                />
                <span>Запоминать выбранную папку по умолчанию</span>
              </label>
            </div>

            <button
              type="button"
              disabled={!clipValidation.valid || !outputDir}
              onClick={handleEnqueue}
              className="inline-flex items-center justify-center gap-2 rounded-xl bg-blue-600 px-6 py-2.5 text-sm font-medium text-white hover:bg-blue-700 disabled:opacity-50 transition-colors shrink-0"
            >
              <Download className="h-4 w-4" />
              Скачать
            </button>
          </div>
        </section>
      )}

      {/* Active & recent queue */}
      <QueueList />
    </div>
  );
}
