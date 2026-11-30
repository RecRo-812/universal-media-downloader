import { useState } from "react";
import { AlertCircle, ChevronDown, ChevronUp, Cookie, Globe, Package } from "lucide-react";
import type { AppError } from "@/api/tauri";
import { useAppStore } from "@/store/appStore";

interface ErrorAlertProps {
  error: AppError;
  compact?: boolean;
}

export function ErrorAlert({ error, compact = false }: ErrorAlertProps) {
  const [showDetails, setShowDetails] = useState(false);
  const setActiveTab = useAppStore((s) => s.setActiveTab);
  const setSetupWizardOpen = useAppStore((s) => s.setSetupWizardOpen);

  const renderActionButton = () => {
    switch (error.code) {
      case "MISSING_COMPONENTS":
        return (
          <button
            type="button"
            onClick={() => setSetupWizardOpen(true)}
            className="inline-flex items-center gap-1.5 rounded-lg bg-red-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-red-700 transition-colors"
          >
            <Package className="h-3.5 w-3.5" />
            Открыть установку компонентов
          </button>
        );
      case "BOT_CHECK":
        return (
          <button
            type="button"
            onClick={() => setActiveTab("settings", "cookies")}
            className="inline-flex items-center gap-1.5 rounded-lg bg-red-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-red-700 transition-colors"
          >
            <Cookie className="h-3.5 w-3.5" />
            Настроить Cookies
          </button>
        );
      case "NETWORK_TLS":
        return (
          <button
            type="button"
            onClick={() => setActiveTab("settings", "proxy")}
            className="inline-flex items-center gap-1.5 rounded-lg bg-red-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-red-700 transition-colors"
          >
            <Globe className="h-3.5 w-3.5" />
            Проверить прокси
          </button>
        );
      default:
        return null;
    }
  };

  return (
    <div
      role="alert"
      className={
        compact
          ? "rounded-xl border border-red-200 bg-red-50/90 p-3 text-red-950"
          : "rounded-xl border border-red-200 bg-red-50/90 p-4 text-red-950"
      }
    >
      <div className="flex items-start gap-2.5">
        <AlertCircle className="h-4 w-4 text-red-600 shrink-0 mt-0.5" />
        <div className="flex-1 min-w-0">
          <p className="text-sm font-medium text-red-900">{error.message}</p>
          {error.hint && (
            <p className="text-xs text-red-800 mt-1 leading-relaxed">{error.hint}</p>
          )}

          <div className="mt-2.5 flex flex-wrap items-center gap-2">
            {renderActionButton()}
            {error.detail && (
              <button
                type="button"
                onClick={() => setShowDetails((v) => !v)}
                className="inline-flex items-center gap-1 rounded-lg border border-red-200 bg-white px-2.5 py-1.5 text-xs font-medium text-red-800 hover:bg-red-100/60 transition-colors"
              >
                {showDetails ? (
                  <>
                    <ChevronUp className="h-3.5 w-3.5" />
                    Скрыть детали
                  </>
                ) : (
                  <>
                    <ChevronDown className="h-3.5 w-3.5" />
                    Технические детали
                  </>
                )}
              </button>
            )}
          </div>

          {showDetails && error.detail && (
            <pre className="mt-2.5 max-h-40 overflow-auto rounded-lg border border-red-200 bg-white p-2.5 text-[11px] font-mono text-slate-700 whitespace-pre-wrap break-all">
              {error.detail}
            </pre>
          )}
        </div>
      </div>
    </div>
  );
}
