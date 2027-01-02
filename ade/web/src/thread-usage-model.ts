// The numbers of the usage and context rows of the thread details card, with no React in them. Rounding, tones, pace,
// labels and what a closed group shows are ported from T3 Code (ThreadDetailsUsage.tsx, usageLimits.ts and
// contextWindow.ts at 146d4b69). Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import type { UsageLimitWindow } from "./bindings";
import { interpolate, msg, type Translate } from "./internationalization";
import { windowState, type Pace } from "./usage-model";

export type Tone = "error" | "warning" | null;
export interface CardLimit {
  id: string;
  label: string;
  weekly: boolean;
  /** The weekly window of one model, "7d fable", next to the general one. */
  scoped: boolean;
  window: UsageLimitWindow;
}
export interface Reading {
  limit: CardLimit;
  left: number;
  displayed: number;
  /** Percent of the window's time still to come; null when the agent gave no reset. */
  timeLeft: number | null;
  /** Where even use of the window would be, on the same scale as `displayed`. */
  tick: number | null;
  resetsAt: number | null;
  pace: Pace | null;
  ahead: boolean;
  tone: Tone;
}

const LABELS: Record<string, string> = {
  "5h": msg("Session"),
  "7d": msg("Weekly"),
  "30d": msg("Monthly"),
  month: msg("Monthly"),
};

/** A window as the agent names it, "5h", "7d" or "7d fable" for one model's week. */
export function cardLimit(row: UsageLimitWindow): CardLimit {
  const [length = "", ...rest] = row.window.trim().split(/\s+/);
  const scope = rest.map((word) => word.slice(0, 1).toUpperCase() + word.slice(1)).join(" ");
  return {
    id: row.window,
    label: scope || LABELS[length] || row.window,
    weekly: length === "7d",
    scoped: !!scope,
    window: { ...row, window: length },
  };
}

/** Null once the window has reset: the percent the agent gave is of the week before. */
export function limitReading(limit: CardLimit, now: number, showUsed: boolean): Reading | null {
  const state = windowState(limit.window, now);
  if (limit.window.used === null || state.kind === "reset") return null;
  const left = Math.round(100 - state.used);
  const timeLeft = state.elapsed === null ? null : Math.round((1 - state.elapsed) * 100);
  const shown = (remaining: number) => (showUsed ? 100 - remaining : remaining);
  const ahead = state.pace === "ahead" && left > 0 && timeLeft !== null && left < timeLeft && timeLeft < 100;
  return {
    limit,
    left,
    displayed: shown(left),
    timeLeft,
    tick: timeLeft === null ? null : shown(timeLeft),
    resetsAt: state.resetsAt,
    pace: state.pace,
    ahead,
    tone: left <= 10 ? "error" : left <= 20 || ahead ? "warning" : null,
  };
}

/** "18:30", "tomorrow at 18:30" or "24.12 18:30". */
export function upcoming(
  at: number,
  now: number,
  time: (date: Date) => string,
  locale?: string,
  t: Translate = interpolate,
): string {
  const date = new Date(at);
  const today = new Date(now);
  const day = (value: Date) => Date.UTC(value.getFullYear(), value.getMonth(), value.getDate()) / 86_400_000;
  const days = day(date) - day(today);
  if (days === 0) return time(date);
  if (days === 1) return t("tomorrow at {time}", { time: time(date) });
  const year = date.getFullYear() === today.getFullYear() ? undefined : "numeric";
  return `${new Intl.DateTimeFormat(locale, { day: "numeric", month: "numeric", year }).format(date)} ${time(date)}`;
}

/** What a closed group shows: the general week when there is one, else its first windows. */
export function groupSummary(readings: readonly Reading[]) {
  const weekly = readings.find(({ limit }) => limit.weekly && !limit.scoped);
  const shown = weekly ? [weekly] : readings.length > 3 ? readings.slice(0, 2) : readings;
  return { weekly, shown, overflow: weekly ? 0 : readings.length - shown.length };
}

const compact = new Intl.NumberFormat("en", { maximumFractionDigits: 1, useGrouping: false });
/** 850, 9.5k, 341k, 1m. */
export function compactTokens(value: number): string {
  if (value < 1_000) return compact.format(Math.round(value));
  if (value < 10_000) return `${compact.format(Math.round(value / 100) / 10)}k`;
  if (value < 999_500) return `${compact.format(Math.round(value / 1_000))}k`;
  return `${compact.format(Math.round(value / 100_000) / 10)}m`;
}

export type Space = { used: number; total: number };
export const spacePercent = ({ used, total }: Space) =>
  total > 0 ? Math.round(Math.min(100, Math.max(0, (used / total) * 100))) : 0;

/** Three digits at most: "9.31 GB", "42.1 GB", "926 GB". */
export function machineBytes(bytes: number) {
  const units = ["B", "KB", "MB", "GB", "TB", "PB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  const digits = unit === 0 || Number(value.toFixed(1)) >= 100 ? 0 : Number(value.toFixed(2)) >= 10 ? 1 : 2;
  return `${value.toFixed(digits)} ${units[unit]}`;
}
