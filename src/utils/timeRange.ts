export function parseTimecodeToSeconds(raw: string): number | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;

  const parts = trimmed.split(":");
  if (parts.length !== 2 && parts.length !== 3) return null;

  const nums: number[] = [];
  for (const part of parts) {
    if (!/^\d{1,3}$/.test(part)) return null;
    nums.push(Number(part));
  }

  if (nums.length === 2) {
    const [mm, ss] = nums;
    if (mm >= 60 || ss >= 60) return null;
    return mm * 60 + ss;
  }

  const [hh, mm, ss] = nums;
  if (mm >= 60 || ss >= 60) return null;
  return hh * 3600 + mm * 60 + ss;
}

export function formatSecondsToTimecode(totalSeconds: number | null | undefined): string {
  if (totalSeconds == null || !Number.isFinite(totalSeconds) || totalSeconds < 0) {
    return "—";
  }
  const whole = Math.floor(totalSeconds);
  const h = Math.floor(whole / 3600);
  const m = Math.floor((whole % 3600) / 60);
  const s = whole % 60;
  const mm = String(m).padStart(2, "0");
  const ss = String(s).padStart(2, "0");
  if (h > 0) {
    return `${String(h).padStart(2, "0")}:${mm}:${ss}`;
  }
  return `${mm}:${ss}`;
}

export interface ClipValidationResult {
  valid: boolean;
  error?: string;
  canClampToDuration?: boolean;
  startSec?: number;
  endSec?: number | null;
}

export function validateClipInputs(
  start: string,
  end: string,
  toEnd: boolean,
  durationSec?: number | null,
): ClipValidationResult {
  const startSec = parseTimecodeToSeconds(start);
  if (startSec === null) {
    return {
      valid: false,
      error: "Укажите время начала в формате ММ:СС или ЧЧ:ММ:СС (секунды до 59)",
    };
  }

  if (toEnd) {
    if (durationSec != null && startSec >= durationSec) {
      return {
        valid: false,
        error: `Время начала не может превышать длительность видео (${formatSecondsToTimecode(durationSec)})`,
      };
    }
    return { valid: true, startSec, endSec: null };
  }

  const endSec = parseTimecodeToSeconds(end);
  if (endSec === null) {
    return {
      valid: false,
      error: "Укажите время окончания в формате ММ:СС или ЧЧ:ММ:СС (секунды до 59)",
    };
  }

  if (startSec >= endSec) {
    return {
      valid: false,
      error: "Время начала должно быть меньше времени окончания",
    };
  }

  if (durationSec != null && endSec > durationSec) {
    return {
      valid: false,
      error: `Время окончания больше длительности видео (${formatSecondsToTimecode(durationSec)})`,
      canClampToDuration: true,
    };
  }

  return { valid: true, startSec, endSec };
}
