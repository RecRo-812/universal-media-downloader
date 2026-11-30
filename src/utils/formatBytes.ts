export function formatBytes(bytes: number | null | undefined): string {
  if (bytes == null || !Number.isFinite(bytes) || bytes < 0) return "—";
  if (bytes === 0) return "0 Б";

  const units = ["Б", "КБ", "МБ", "ГБ"];
  let value = bytes;
  let unitIdx = 0;

  while (value >= 1024 && unitIdx < units.length - 1) {
    value /= 1024;
    unitIdx += 1;
  }

  const formatted = unitIdx === 0 ? String(Math.round(value)) : value.toFixed(1);
  return `${formatted} ${units[unitIdx]}`;
}

export function formatSpeed(bps: number | null | undefined): string {
  if (bps == null || !Number.isFinite(bps) || bps <= 0) return "—";
  return `${formatBytes(bps)}/с`;
}

export function formatEta(seconds: number | null | undefined): string {
  if (seconds == null || !Number.isFinite(seconds) || seconds < 0) return "—";
  const whole = Math.round(seconds);
  if (whole < 60) return `${whole} сек`;

  const mins = Math.floor(whole / 60);
  const secs = whole % 60;
  if (mins < 60) {
    return secs > 0 ? `${mins} мин ${secs} сек` : `${mins} мин`;
  }

  const hours = Math.floor(mins / 60);
  const remMins = mins % 60;
  return `${hours} ч ${String(remMins).padStart(2, "0")} мин`;
}
