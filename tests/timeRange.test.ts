import { describe, expect, it } from "vitest";
import {
  formatSecondsToTimecode,
  parseTimecodeToSeconds,
  validateClipInputs,
} from "../src/utils/timeRange";
import { formatBytes, formatEta, formatSpeed } from "../src/utils/formatBytes";

describe("timeRange utils", () => {
  it("parses mm:ss and hh:mm:ss cleanly", () => {
    expect(parseTimecodeToSeconds("01:10")).toBe(70);
    expect(parseTimecodeToSeconds("00:02:45")).toBe(165);
    expect(parseTimecodeToSeconds("1:05:09")).toBe(3909);
    expect(formatSecondsToTimecode(70)).toBe("01:10");
    expect(formatSecondsToTimecode(3909)).toBe("01:05:09");
  });

  it("rejects invalid chars, >59 seconds, start >= end, and end > duration", () => {
    expect(parseTimecodeToSeconds("abc")).toBeNull();
    expect(parseTimecodeToSeconds("01:75")).toBeNull();
    expect(parseTimecodeToSeconds("75:00")).toBeNull();
    expect(parseTimecodeToSeconds("-01:10")).toBeNull();

    const same = validateClipInputs("01:00", "01:00", false, 200);
    expect(same.valid).toBe(false);
    expect(same.error).toBeTruthy();

    const beyond = validateClipInputs("00:10", "03:00", false, 100);
    expect(beyond.valid).toBe(false);
    expect(beyond.error).toContain("длительности");
  });

  it("accepts toEnd=true mapped to inf", () => {
    const res = validateClipInputs("00:30", "", true, 120);
    expect(res.valid).toBe(true);
    expect(res.startSec).toBe(30);
    expect(res.endSec).toBeNull();

    const badStart = validateClipInputs("02:30", "", true, 120);
    expect(badStart.valid).toBe(false);
  });
});

describe("formatBytes utils", () => {
  it("formats sizes, speeds, and eta in Russian", () => {
    expect(formatBytes(0)).toBe("0 Б");
    expect(formatBytes(1024 * 1024 * 12.5)).toContain("МБ");
    expect(formatSpeed(2 * 1024 * 1024)).toContain("МБ/с");
    expect(formatEta(17)).toBe("17 сек");
    expect(formatEta(135)).toBe("2 мин 15 сек");
  });
});
