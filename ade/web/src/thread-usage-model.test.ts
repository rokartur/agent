import { expect, test } from "vitest";
import {
  cardLimit,
  compactTokens,
  groupSummary,
  limitReading,
  machineBytes,
  spacePercent,
  upcoming,
} from "./thread-usage-model";

const DAY = 86_400_000;
const now = Date.UTC(2026, 11, 22, 12);
const read = (window: string, used: number, resets: number, showUsed = false) =>
  limitReading(cardLimit({ window, used, resets_at: resets / 1000 }), now, showUsed);

test("windows read as T3 Code names them, one model's week by its model", () => {
  expect(
    ["5h", "7d", "7d fable", "7d opus 5", "month", "45m"].map(
      (window) => cardLimit({ window, used: 0, resets_at: 0 }).label,
    ),
  ).toEqual(["Session", "Weekly", "Fable", "Opus 5", "Monthly", "45m"]);
});

test("a reading fills with what is left and marks the time left; with used shown both turn around", () => {
  expect(read("7d", 3, now + 3.5 * DAY)).toMatchObject({ displayed: 97, tick: 50, pace: "under", tone: null });
  expect(read("7d", 3, now + 3.5 * DAY, true)).toMatchObject({ displayed: 3, tick: 50, left: 97 });
  expect(read("7d fable", 0, now + 7 * DAY)).toMatchObject({ displayed: 100, tick: 100 });
  expect(read("7d", 70, now + 3.5 * DAY)).toMatchObject({ ahead: true, tone: "warning" });
  expect(read("7d", 95, now + DAY)).toMatchObject({ tone: "error" });
  expect(read("7d", 3, 0)).toMatchObject({ displayed: 97, tick: null, resetsAt: null });
  expect(read("7d", 3, now - DAY)).toBeNull();
});

test("a closed group shows the general week, else at most three windows", () => {
  const readings = (...windows: string[]) => windows.map((window) => read(window, 10, now + 1000)!);
  const ids = (...windows: string[]) => {
    const { weekly, shown, overflow } = groupSummary(readings(...windows));
    return [!!weekly, shown.map(({ limit }) => limit.id), overflow];
  };
  expect(ids("5h", "7d", "7d fable")).toEqual([true, ["7d"], 0]);
  expect(ids("5h", "month")).toEqual([false, ["5h", "month"], 0]);
  expect(ids("5h", "month", "1h", "2h")).toEqual([false, ["5h", "month"], 2]);
});

test("tokens and reset times are short", () => {
  expect([850, 9_460, 340_900, 999_499, 999_500, 1_000_000, 1_250_000].map(compactTokens)).toEqual([
    "850",
    "9.5k",
    "341k",
    "999k",
    "1m",
    "1m",
    "1.3m",
  ]);
  const time = () => "18:30";
  expect(upcoming(now + 1000, now, time)).toBe("18:30");
  expect(upcoming(now + DAY, now, time)).toBe("tomorrow at 18:30");
  expect(upcoming(now + 3 * DAY, now, time, "en")).toBe("12/25 18:30");
  expect(upcoming(now - DAY, now, time, "en")).toBe("12/21 18:30");
  expect(upcoming(now + DAY, now, time, "pl", (source) => `pl: ${source}`)).toBe("pl: tomorrow at {time}");
});

test("memory and disk are three digits and a share of what there is", () => {
  const GB = 1024 ** 3;
  expect(
    [512, 1536, 9.314 * GB, 9.999 * GB, 42.06 * GB, 99.96 * GB, 926.4 * GB, 1.8 * 1024 * GB].map(machineBytes),
  ).toEqual(["512 B", "1.50 KB", "9.31 GB", "10.0 GB", "42.1 GB", "100 GB", "926 GB", "1.80 TB"]);
  expect(spacePercent({ used: 3, total: 8 })).toBe(38);
  expect(spacePercent({ used: 0, total: 0 })).toBe(0);
});
