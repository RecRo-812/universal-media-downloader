import { useEffect, useRef, useState } from "react";
import {
  CheckCircle2,
  Cookie,
  FolderOpen,
  Globe,
  Info,
  Loader2,
  Save,
  Upload,
  Wifi,
} from "lucide-react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import {
  normalizeAppError,
  tauriApi,
  type AppError,
  type AppSettings,
  type BrowserKind,
  type CookieMode,
  type NetworkDiagnosticsResult,
  type ProxyMode,
} from "@/api/tauri";
import { useAppStore } from "@/store/appStore";
import { ErrorAlert } from "@/components/ErrorAlert";

const BROWSER_OPTIONS: Array<{ value: BrowserKind; label: string }> = [
  { value: "firefox", label: "Firefox (рекомендуется на Windows)" },
  { value: "chrome", label: "Google Chrome" },
  { value: "edge", label: "Microsoft Edge" },
  { value: "brave", label: "Brave" },
];

export function SettingsView() {
  const settings = useAppStore((s) => s.settings);
  const cookiesFilePresent = useAppStore((s) => s.cookiesFilePresent);
  const settingsSectionHint = useAppStore((s) => s.settingsSectionHint);
  const clearSettingsSectionHint = useAppStore((s) => s.clearSettingsSectionHint);
  const saveSettings = useAppStore((s) => s.saveSettings);
  const setDefaultDownloadDir = useAppStore((s) => s.setDefaultDownloadDir);
  const setCookiesFilePresent = useAppStore((s) => s.setCookiesFilePresent);

  const [draft, setDraft] = useState<AppSettings | null>(settings);
  const [saving, setSaving] = useState(false);
  const [savedNotice, setSavedNotice] = useState(false);
  const [error, setError] = useState<AppError | null>(null);

  const [testingNet, setTestingNet] = useState(false);
  const [netResult, setNetResult] = useState<NetworkDiagnosticsResult | null>(null);
  const [cookiesMsg, setCookiesMsg] = useState<string | null>(null);
  const [dragOver, setDragOver] = useState(false);

  const proxySectionRef = useRef<HTMLElement | null>(null);
  const cookiesSectionRef = useRef<HTMLElement | null>(null);

  useEffect(() => {
    if (settings) {
      setDraft(settings);
    }
  }, [settings]);

  useEffect(() => {
    if (settingsSectionHint === "proxy" && proxySectionRef.current) {
      proxySectionRef.current.scrollIntoView({ behavior: "smooth", block: "center" });
      clearSettingsSectionHint();
    } else if (settingsSectionHint === "cookies" && cookiesSectionRef.current) {
      cookiesSectionRef.current.scrollIntoView({ behavior: "smooth", block: "center" });
      clearSettingsSectionHint();
    }
  }, [settingsSectionHint, clearSettingsSectionHint]);

  // Listen to native Tauri v2 OS drag-and-drop events for cookies.txt.
  useEffect(() => {
    if (typeof window === "undefined" || !("__TAURI_INTERNALS__" in window)) {
      return;
    }

    let unlisten: (() => void) | null = null;
    let disposed = false;

    void (async () => {
      try {
        const fn = await getCurrentWebview().onDragDropEvent(async (event) => {
          if (event.payload.type === "enter") {
            setDragOver(true);
          } else if (event.payload.type === "leave") {
            setDragOver(false);
          } else if (event.payload.type === "drop") {
            setDragOver(false);
            const firstPath = event.payload.paths[0];
            if (!firstPath) return;
            setError(null);
            setCookiesMsg(null);
            try {
              const res = await tauriApi.importCookiesFile({ sourcePath: firstPath });
              setCookiesFilePresent(res.cookies_file_present);
              setCookiesMsg(res.message);
              setDraft((prev) => (prev ? { ...prev, cookie_mode: "file" } : prev));
            } catch (err) {
              setError(normalizeAppError(err));
            }
          }
        });
        if (disposed) {
          fn();
        } else {
          unlisten = fn;
        }
      } catch {
        // Ignore outside Tauri runtime.
      }
    })();

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [setCookiesFilePresent]);

  if (!draft) return null;

  const handleChooseFolder = async () => {
    const selected = await openDialog({
      directory: true,
      multiple: false,
      defaultPath: draft.download_dir,
      title: "Папка для скачанных файлов по умолчанию",
    });
    if (typeof selected === "string" && selected.trim()) {
      setError(null);
      setDraft({ ...draft, download_dir: selected });
      try {
        await setDefaultDownloadDir(selected);
        setSavedNotice(true);
      } catch (err) {
        setError(normalizeAppError(err));
      }
    }
  };

  const handleTestNetwork = async () => {
    setError(null);
    setTestingNet(true);
    try {
      const proxyArg =
        draft.proxy_mode === "custom" ? (draft.proxy_url ?? "").trim() : null;
      const res = await tauriApi.testNetwork(proxyArg);
      setNetResult(res);
    } catch (err) {
      setError(normalizeAppError(err));
      setNetResult(null);
    } finally {
      setTestingNet(false);
    }
  };

  const handlePickCookiesFile = async () => {
    setError(null);
    setCookiesMsg(null);
    const selected = await openDialog({
      directory: false,
      multiple: false,
      filters: [{ name: "Netscape Cookies (*.txt)", extensions: ["txt"] }],
      title: "Выберите файл cookies.txt",
    });
    if (typeof selected === "string" && selected.trim()) {
      try {
        const res = await tauriApi.importCookiesFile({ sourcePath: selected });
        setCookiesFilePresent(res.cookies_file_present);
        setCookiesMsg(res.message);
        setDraft({ ...draft, cookie_mode: "file" });
      } catch (err) {
        setError(normalizeAppError(err));
      }
    }
  };

  const handleDomDrop = async (e: React.DragEvent<HTMLDivElement>) => {
    e.preventDefault();
    setDragOver(false);
    const file = e.dataTransfer.files?.[0];
    if (!file) return;
    setError(null);
    setCookiesMsg(null);
    try {
      const rawContent = await file.text();
      const res = await tauriApi.importCookiesFile({ rawContent });
      setCookiesFilePresent(res.cookies_file_present);
      setCookiesMsg(res.message);
      setDraft({ ...draft, cookie_mode: "file" });
    } catch (err) {
      setError(normalizeAppError(err));
    }
  };

  const handleSave = async () => {
    setError(null);
    setSavedNotice(false);
    setSaving(true);
    try {
      const updated = await saveSettings({
        ...draft,
        proxy_url:
          draft.proxy_mode === "custom"
            ? (draft.proxy_url ?? "").trim()
            : draft.proxy_url,
      });
      setDraft(updated);
      setSavedNotice(true);
    } catch (err) {
      setError(normalizeAppError(err));
    } finally {
      setSaving(false);
    }
  };

  const showChromiumCaveat =
    draft.cookie_mode === "browser" && draft.cookie_browser !== "firefox";

  return (
    <div className="space-y-5">
      <div>
        <h1 className="text-lg font-semibold text-slate-900">Настройки</h1>
        <p className="text-xs text-slate-500 mt-0.5">
          Папка загрузок, параллельность очереди, прокси-сервер и авторизация через cookies
        </p>
      </div>

      {error && <ErrorAlert error={error} />}

      {/* General */}
      <section className="rounded-2xl border border-slate-200 bg-white p-5 space-y-4">
        <h2 className="text-sm font-semibold text-slate-900">Основные параметры</h2>

        <div>
          <label className="block text-xs font-medium text-slate-700 mb-1">
            Папка загрузки по умолчанию
          </label>
          <div className="flex items-center gap-2">
            <input
              type="text"
              value={draft.download_dir}
              readOnly
              className="w-full rounded-xl border border-slate-200 bg-slate-50 px-3 py-2 text-xs text-slate-700 truncate"
            />
            <button
              type="button"
              onClick={handleChooseFolder}
              className="inline-flex items-center gap-1.5 rounded-xl border border-slate-300 bg-white px-3.5 py-2 text-xs font-medium text-slate-700 hover:bg-slate-50 shrink-0 transition-colors"
            >
              <FolderOpen className="h-3.5 w-3.5" />
              Выбрать
            </button>
          </div>
        </div>

        <div className="grid grid-cols-1 sm:grid-cols-2 gap-4 items-start">
          <div>
            <label className="block text-xs font-medium text-slate-700 mb-1.5">
              Одновременных загрузок
            </label>
            <div className="grid grid-cols-4 gap-2">
              {[1, 2, 3, 4].map((n) => (
                <button
                  key={n}
                  type="button"
                  onClick={() => {
                    setDraft({ ...draft, max_concurrent_downloads: n });
                    setSavedNotice(false);
                  }}
                  className={`rounded-xl border py-2 text-xs font-semibold tabular-nums transition-colors ${
                    draft.max_concurrent_downloads === n
                      ? "border-blue-600 bg-blue-50 text-blue-900"
                      : "border-slate-200 bg-white text-slate-700 hover:bg-slate-50"
                  }`}
                >
                  {n}
                </button>
              ))}
            </div>
            <p className="text-[11px] text-slate-500 mt-1">
              Рекомендуется 2 для стабильного соединения без перегрузки.
            </p>
          </div>

          <label className="flex items-start gap-2.5 rounded-xl border border-slate-200 bg-slate-50/70 p-3 cursor-pointer select-none sm:mt-5">
            <input
              type="checkbox"
              checked={draft.compatible_mp4_default}
              onChange={(e) => {
                setDraft({ ...draft, compatible_mp4_default: e.target.checked });
                setSavedNotice(false);
              }}
              className="mt-0.5 h-4 w-4 rounded border-slate-300 text-blue-600"
            />
            <span className="text-xs text-slate-700 leading-relaxed">
              <strong className="font-medium text-slate-900 block">
                Совместимый MP4 (H.264 + AAC) по умолчанию
              </strong>
              Чтобы видео открывалось в любом плеере, Telegram и монтаже.
            </span>
          </label>
        </div>
      </section>

      {/* Network & Proxy */}
      <section
        ref={proxySectionRef}
        className="rounded-2xl border border-slate-200 bg-white p-5 space-y-4"
      >
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Globe className="h-4 w-4 text-blue-600" />
            <h2 className="text-sm font-semibold text-slate-900">Сеть и прокси</h2>
          </div>

          <button
            type="button"
            onClick={handleTestNetwork}
            disabled={testingNet}
            className="inline-flex items-center gap-1.5 rounded-xl border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-50 transition-colors"
          >
            {testingNet ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            ) : (
              <Wifi className="h-3.5 w-3.5 text-blue-600" />
            )}
            Проверить соединение
          </button>
        </div>

        <div className="grid grid-cols-2 gap-2">
          {(
            [
              { value: "direct", label: "Напрямую (без прокси)" },
              { value: "custom", label: "Свой прокси" },
            ] as Array<{ value: ProxyMode; label: string }>
          ).map((opt) => (
            <button
              key={opt.value}
              type="button"
              onClick={() => {
                setDraft({ ...draft, proxy_mode: opt.value });
                setSavedNotice(false);
              }}
              className={`rounded-xl border px-3.5 py-2.5 text-left text-xs font-medium transition-colors ${
                draft.proxy_mode === opt.value
                  ? "border-blue-600 bg-blue-50 text-blue-900"
                  : "border-slate-200 bg-white text-slate-700 hover:bg-slate-50"
              }`}
            >
              {opt.label}
            </button>
          ))}
        </div>

        {draft.proxy_mode === "custom" && (
          <div>
            <label className="block text-xs font-medium text-slate-700 mb-1">
              Адрес прокси (HTTP, HTTPS, SOCKS5 или SOCKS5H)
            </label>
            <input
              type="text"
              value={draft.proxy_url ?? ""}
              onChange={(e) => {
                setDraft({ ...draft, proxy_url: e.target.value });
                setSavedNotice(false);
              }}
              placeholder="http://логин:пароль@127.0.0.1:8080 или socks5h://127.0.0.1:1080"
              className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm text-slate-900 placeholder:text-slate-400 focus:border-blue-600 focus:outline-none focus:ring-2 focus:ring-blue-600/20"
            />
            <p className="text-[11px] text-slate-500 mt-1">
              Пароль прокси скрывается в логах и сообщениях об ошибках.
            </p>
          </div>
        )}

        {netResult && (
          <div className="rounded-xl border border-slate-200 bg-slate-50/70 p-3 space-y-1.5">
            {netResult.proxy_used && (
              <div className="text-[11px] text-slate-500">
                Использован прокси: {netResult.proxy_used}
              </div>
            )}
            {netResult.checks.map((item) => (
              <div
                key={item.name}
                className="flex items-center justify-between gap-2 text-xs"
              >
                <span className="text-slate-800">{item.name}</span>
                <span
                  className={
                    item.ok
                      ? "font-medium text-emerald-700 tabular-nums"
                      : "font-medium text-red-700"
                  }
                >
                  {item.ok
                    ? `Доступен (${item.latency_ms} мс)`
                    : item.error || "Недоступен"}
                </span>
              </div>
            ))}
          </div>
        )}
      </section>

      {/* Cookies */}
      <section
        ref={cookiesSectionRef}
        className="rounded-2xl border border-slate-200 bg-white p-5 space-y-4"
      >
        <div className="flex items-center gap-2">
          <Cookie className="h-4 w-4 text-blue-600" />
          <h2 className="text-sm font-semibold text-slate-900">
            Cookies (если сайт требует вход или проверку на бота)
          </h2>
        </div>

        <div className="grid grid-cols-3 gap-2">
          {(
            [
              { value: "none", label: "Не использовать" },
              { value: "browser", label: "Из браузера" },
              { value: "file", label: "Файл cookies.txt" },
            ] as Array<{ value: CookieMode; label: string }>
          ).map((opt) => (
            <button
              key={opt.value}
              type="button"
              onClick={() => {
                setDraft({ ...draft, cookie_mode: opt.value });
                setSavedNotice(false);
              }}
              className={`rounded-xl border px-3 py-2 text-xs font-medium transition-colors ${
                draft.cookie_mode === opt.value
                  ? "border-blue-600 bg-blue-50 text-blue-900"
                  : "border-slate-200 bg-white text-slate-700 hover:bg-slate-50"
              }`}
            >
              {opt.label}
            </button>
          ))}
        </div>

        {draft.cookie_mode === "browser" && (
          <div className="space-y-3">
            <div>
              <label className="block text-xs font-medium text-slate-700 mb-1">
                Браузер с выполненным входом
              </label>
              <select
                value={draft.cookie_browser}
                onChange={(e) => {
                  setDraft({
                    ...draft,
                    cookie_browser: e.target.value as BrowserKind,
                  });
                  setSavedNotice(false);
                }}
                className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm text-slate-900 focus:border-blue-600 focus:outline-none focus:ring-2 focus:ring-blue-600/20"
              >
                {BROWSER_OPTIONS.map((b) => (
                  <option key={b.value} value={b.value}>
                    {b.label}
                  </option>
                ))}
              </select>
            </div>

            {showChromiumCaveat && (
              <div className="flex items-start gap-2 rounded-xl border border-amber-200 bg-amber-50 p-3 text-xs text-amber-900 leading-relaxed">
                <Info className="h-4 w-4 text-amber-600 shrink-0 mt-0.5" />
                <span>
                  На Windows Chromium-браузеры (Chrome, Edge, Brave) могут блокировать или шифровать базу cookies. Если возникнет ошибка доступа, выберите Firefox или импортируйте cookies.txt.
                </span>
              </div>
            )}
          </div>
        )}

        {draft.cookie_mode === "file" && (
          <div className="space-y-3">
            <div className="flex items-center justify-between gap-2">
              <span className="text-xs text-slate-600">
                Статус файла:{" "}
                <strong
                  className={
                    cookiesFilePresent ? "text-emerald-700" : "text-amber-700"
                  }
                >
                  {cookiesFilePresent
                    ? "Файл cookies.txt загружен"
                    : "Файл ещё не импортирован"}
                </strong>
              </span>
              <button
                type="button"
                onClick={handlePickCookiesFile}
                className="inline-flex items-center gap-1.5 rounded-xl border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50 transition-colors"
              >
                <Upload className="h-3.5 w-3.5" />
                Выбрать файл...
              </button>
            </div>

            <div
              onDragOver={(e) => {
                e.preventDefault();
                setDragOver(true);
              }}
              onDragLeave={() => setDragOver(false)}
              onDrop={handleDomDrop}
              className={`rounded-xl border-2 border-dashed p-5 text-center transition-colors ${
                dragOver
                  ? "border-blue-600 bg-blue-50/70"
                  : "border-slate-300 bg-slate-50/60"
              }`}
            >
              <Upload className="h-5 w-5 text-slate-400 mx-auto mb-1.5" />
              <p className="text-xs font-medium text-slate-700">
                Перетащите файл cookies.txt сюда
              </p>
              <p className="text-[11px] text-slate-500 mt-0.5">
                Поддерживается стандартный формат Netscape HTTP Cookie File (.txt)
              </p>
            </div>

            {cookiesMsg && (
              <div className="flex items-center gap-2 rounded-xl border border-emerald-200 bg-emerald-50 p-3 text-xs font-medium text-emerald-900">
                <CheckCircle2 className="h-4 w-4 text-emerald-600 shrink-0" />
                <span>{cookiesMsg}</span>
              </div>
            )}

            <div className="rounded-xl border border-slate-200 bg-slate-50/80 p-3.5 text-xs text-slate-600 space-y-1">
              <div className="font-medium text-slate-800">
                Как получить cookies.txt за 3 шага:
              </div>
              <ol className="list-decimal list-inside space-y-1">
                <li>Установите расширение «Get cookies.txt LOCALLY» в браузер и войдите в аккаунт на нужном сайте.</li>
                <li>Нажмите на расширение и экспортируйте файл в формате Netscape (.txt).</li>
                <li>Перетащите сохранённый файл в окно выше или выберите его кнопкой.</li>
              </ol>
            </div>
          </div>
        )}
      </section>

      {/* Save bar */}
      <div className="flex items-center justify-between gap-3">
        <div>
          {savedNotice && (
            <span className="inline-flex items-center gap-1.5 text-xs font-medium text-emerald-700">
              <CheckCircle2 className="h-4 w-4" />
              Настройки сохранены
            </span>
          )}
        </div>

        <button
          type="button"
          disabled={saving}
          onClick={handleSave}
          className="inline-flex items-center gap-2 rounded-xl bg-blue-600 px-5 py-2.5 text-sm font-medium text-white hover:bg-blue-700 disabled:opacity-50 transition-colors"
        >
          {saving ? (
            <Loader2 className="h-4 w-4 animate-spin" />
          ) : (
            <Save className="h-4 w-4" />
          )}
          Сохранить настройки
        </button>
      </div>
    </div>
  );
}
