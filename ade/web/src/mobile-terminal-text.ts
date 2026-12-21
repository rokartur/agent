// The words and choices of the paired device's terminal screen (MOB-05): the lines Select Text and Attach output
// take from what xterm shows, how a terminal reads in the list, which terminal follows one that went, and the text
// size. The numbers and the reference format are T3 Code's (apps/mobile/src/features/terminal in nightly 6517).
import type { TerminalSummary } from "./mobile-terminal-host";

/** The part of xterm's buffer the lines are read from. */
export type Rows = {
  length: number;
  getLine(index: number): { isWrapped: boolean; translateToString(trimRight?: boolean): string } | undefined;
};

/**
 * Rows `start` to `end` of a terminal as the lines they show: a line the terminal wrapped is one line again, the
 * padding to the right is gone, and so are the empty rows under the last line.
 */
export function linesOf(rows: Rows, start = 0, end = rows.length) {
  const lines: string[] = [];
  const last = Math.min(end, rows.length);
  for (let index = Math.max(0, start); index < last; index++) {
    const row = rows.getLine(index);
    if (!row) continue;
    // A row that goes on in the next one is full to its edge: its spaces there are the line's own.
    const goesOn = index + 1 < last && rows.getLine(index + 1)?.isWrapped === true;
    const text = row.translateToString(!goesOn);
    if (row.isWrapped && lines.length > 0 && index > Math.max(0, start)) lines[lines.length - 1] += text;
    else lines.push(text);
  }
  while (lines.length > 0 && lines[lines.length - 1]!.trim() === "") lines.pop();
  return lines.map((line) => line.trimEnd());
}

/** The most text one attachment of output holds, as in T3 Code. */
export const ATTACH_MOST = 64_000;

/**
 * Lines `from` to `to` of the screen as T3 Code references terminal output in a message: the terminal, then each
 * line under its number on the screen. Nothing for lines that say nothing.
 */
export function attachment(label: string, lines: string[], from: number, to: number) {
  const first = Math.max(0, Math.min(from, to));
  const last = Math.min(lines.length - 1, Math.max(from, to));
  const chosen = lines.slice(first, last + 1);
  if (chosen.join("").trim() === "") return "";
  return [`terminal: ${label} (visible output)`, ...chosen.map((line, index) => `${first + index + 1} | ${line}`)].join(
    "\n",
  );
}

/** T3 Code's word for a terminal's state. Whether a program runs in a ready shell this app does not know. */
export function statusOf(terminal: Pick<TerminalSummary, "status">) {
  return terminal.status === "running" ? "Ready" : "Exited";
}

/** A terminal's second line in the list: its state, then its folder. */
export function subtitleOf(terminal: Pick<TerminalSummary, "status" | "how" | "folder">) {
  const state = terminal.status === "exited" && terminal.how ? terminal.how : statusOf(terminal);
  return [state, terminal.folder].filter(Boolean).join(" · ");
}

/**
 * The terminal to show after `gone` went: the running one opened before it, else the oldest running one, as T3 Code
 * picks. Null when no shell of this session runs for this device.
 */
export function fallbackTerminal(terminals: TerminalSummary[], gone: string) {
  const at = terminals.findIndex((each) => each.terminal === gone);
  const running = (each: TerminalSummary) => each.status === "running" && each.terminal !== gone;
  const before = (at === -1 ? terminals : terminals.slice(0, at)).filter(running);
  return (before.at(-1) ?? terminals.find(running))?.terminal ?? null;
}

/** The text size, in CSS pixels: T3 Code's range for its phone terminal. */
export const FONT = { least: 6, most: 14, step: 0.5, first: 10.5 };
const FONT_KEY = "agent-mobile:terminal-font";

export function fontSizeOf(value: unknown) {
  const size = typeof value === "string" ? Number.parseFloat(value) : value;
  if (typeof size !== "number" || !Number.isFinite(size)) return FONT.first;
  return Math.min(FONT.most, Math.max(FONT.least, Math.round(size / FONT.step) * FONT.step));
}

export function fontStep(size: number, direction: -1 | 1) {
  return fontSizeOf(size + direction * FONT.step);
}

type Memory = Pick<Storage, "getItem" | "setItem"> | null;

/** The size this device chose. A browser that keeps nothing for the site shows the first size. */
export function readFontSize(memory: Memory) {
  try {
    return fontSizeOf(memory?.getItem(FONT_KEY) ?? undefined);
  } catch {
    return FONT.first;
  }
}

export function writeFontSize(memory: Memory, size: number) {
  try {
    memory?.setItem(FONT_KEY, String(fontSizeOf(size)));
  } catch {
    // The size still holds while the page is open.
  }
}
