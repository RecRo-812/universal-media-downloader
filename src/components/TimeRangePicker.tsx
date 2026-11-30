import { Scissors } from "lucide-react";
import {
  formatSecondsToTimecode,
  validateClipInputs,
} from "@/utils/timeRange";

export interface TimeRangeValue {
  enabled: boolean;
  start: string;
  end: string;
  toEnd: boolean;
  forceKeyframes: boolean;
}

interface TimeRangePickerProps {
  value: TimeRangeValue;
  durationSec?: number | null;
  onChange: (next: TimeRangeValue) => void;
}

export function TimeRangePicker({
  value,
  durationSec,
  onChange,
}: TimeRangePickerProps) {
  const validation = value.enabled
    ? validateClipInputs(value.start, value.end, value.toEnd, durationSec)
    : { valid: true };

  return (
    <div className="rounded-xl border border-slate-200 bg-slate-50/70 p-3.5 space-y-3">
      <div className="flex items-center justify-between gap-3">
        <label className="flex items-center gap-2.5 cursor-pointer select-none">
          <input
            type="checkbox"
            checked={value.enabled}
            onChange={(e) => onChange({ ...value, enabled: e.target.checked })}
            className="h-4 w-4 rounded border-slate-300 text-blue-600 focus:ring-blue-600"
          />
          <span className="inline-flex items-center gap-1.5 text-sm font-medium text-slate-900">
            <Scissors className="h-4 w-4 text-slate-600" />
            Скачать только фрагмент (по таймкоду)
          </span>
        </label>

        {durationSec != null && (
          <span className="text-xs text-slate-500 tabular-nums">
            Длительность: {formatSecondsToTimecode(durationSec)}
          </span>
        )}
      </div>

      {value.enabled && (
        <div className="space-y-3 pt-1">
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
            <div>
              <label className="block text-xs font-medium text-slate-700 mb-1">
                Начало (ММ:СС или ЧЧ:ММ:СС)
              </label>
              <input
                type="text"
                value={value.start}
                onChange={(e) => onChange({ ...value, start: e.target.value })}
                placeholder="00:00"
                className="w-full rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-sm text-slate-900 tabular-nums focus:border-blue-600 focus:outline-none focus:ring-2 focus:ring-blue-600/20"
              />
            </div>

            <div>
              <div className="flex items-center justify-between mb-1">
                <label className="block text-xs font-medium text-slate-700">
                  Конец
                </label>
                <label className="inline-flex items-center gap-1.5 text-xs text-slate-600 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={value.toEnd}
                    onChange={(e) =>
                      onChange({ ...value, toEnd: e.target.checked })
                    }
                    className="h-3.5 w-3.5 rounded border-slate-300 text-blue-600"
                  />
                  До конца ролика
                </label>
              </div>
              <input
                type="text"
                value={value.toEnd ? "До конца ролика" : value.end}
                disabled={value.toEnd}
                onChange={(e) => onChange({ ...value, end: e.target.value })}
                placeholder="01:30"
                className="w-full rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-sm text-slate-900 tabular-nums disabled:bg-slate-100 disabled:text-slate-500 focus:border-blue-600 focus:outline-none focus:ring-2 focus:ring-blue-600/20"
              />
            </div>
          </div>

          {!validation.valid && validation.error && (
            <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-red-200 bg-red-50 px-3 py-2 text-xs text-red-800">
              <span>{validation.error}</span>
              {validation.canClampToDuration && durationSec != null && (
                <button
                  type="button"
                  onClick={() =>
                    onChange({
                      ...value,
                      toEnd: false,
                      end: formatSecondsToTimecode(durationSec),
                    })
                  }
                  className="font-medium text-red-900 underline hover:no-underline"
                >
                  Подставить конец видео ({formatSecondsToTimecode(durationSec)})
                </button>
              )}
            </div>
          )}

          <label className="flex items-start gap-2 cursor-pointer select-none">
            <input
              type="checkbox"
              checked={value.forceKeyframes}
              onChange={(e) =>
                onChange({ ...value, forceKeyframes: e.target.checked })
              }
              className="mt-0.5 h-4 w-4 rounded border-slate-300 text-blue-600"
            />
            <span className="text-xs text-slate-600 leading-relaxed">
              <strong className="font-medium text-slate-800">
                Точная обрезка по кадрам
              </strong>{" "}
              — убирает замирание первых кадров за счёт перекодирования границ (занимает немного больше времени).
            </span>
          </label>
        </div>
      )}
    </div>
  );
}
