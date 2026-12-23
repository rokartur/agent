import { matchesKeyboardEvent } from "@tanstack/react-hotkeys";
import type { Edit } from "./composer-markdown";

const mac = navigator.userAgent.includes("Mac");

/** The text a key removed for the kill ring: Ctrl+Y puts it back. */
export type LineEdit = Edit & { killed?: string };

// Mirror cli/src/tui/editor.rs. Punctuation belongs to the word, and a word
// motion never crosses a hard line break. Browser offsets are UTF-16 indices.
export function lineEdit(event: KeyboardEvent, text: string, start: number, end: number): LineEdit | null {
  if (event.shiftKey || event.isComposing || event.defaultPrevented) return null;
  if (event.key !== "Home" && event.key !== "End" && !event.altKey && !event.metaKey && !event.ctrlKey) return null;
  const ctrl = event.ctrlKey && !event.altKey && !event.metaKey;
  const alt = event.altKey && !event.ctrlKey && !event.metaKey;
  const cmd = event.metaKey && !event.ctrlKey && !event.altKey;
  const plain = !event.ctrlKey && !event.metaKey && !event.altKey;
  if (!ctrl && !alt && !cmd && !plain) return null;
  const key = event.key;
  const cursor = (at: number) => ({ text, start: at, end: at });
  const remove = (a: number, b: number) => ({
    ...cursor(a),
    text: text.slice(0, a) + text.slice(b),
    killed: text.slice(a, b),
  });
  const lineStart = () => (start === 0 ? 0 : text.lastIndexOf("\n", start - 1) + 1);
  const lineEnd = () => {
    const next = text.indexOf("\n", end);
    return next < 0 ? text.length : next;
  };
  // Off macOS Ctrl+A selects the whole message, as in every field there.
  if (ctrl && !mac && matchesKeyboardEvent(event, "Control+A")) return null;
  if ((plain && key === "Home") || (cmd && key === "ArrowLeft") || (ctrl && matchesKeyboardEvent(event, "Control+A")))
    return cursor(lineStart());
  if ((plain && key === "End") || (cmd && key === "ArrowRight") || (ctrl && matchesKeyboardEvent(event, "Control+E")))
    return cursor(lineEnd());
  const back = ((ctrl || alt) && key === "ArrowLeft") || (alt && event.code === "KeyB");
  const forward = ((ctrl || alt) && key === "ArrowRight") || (alt && event.code === "KeyF");
  const wordAhead = ((alt || ctrl) && key === "Delete") || (alt && matchesKeyboardEvent(event, "Alt+D"));
  if (wordAhead && start !== end) return remove(start, end);
  if (forward || wordAhead) {
    const limit = lineEnd();
    let at = end;
    while (at < limit && /\s/.test(text[at])) at++;
    while (at < limit && !/\s/.test(text[at])) at++;
    return wordAhead ? remove(start, at) : cursor(at);
  }
  const word =
    ((alt || ctrl) && key === "Backspace") ||
    (ctrl && (matchesKeyboardEvent(event, "Control+W") || matchesKeyboardEvent(event, "Control+H")));
  const head = (cmd && key === "Backspace") || (ctrl && matchesKeyboardEvent(event, "Control+U"));
  const tail = ctrl && matchesKeyboardEvent(event, "Control+K");
  if ((word || head || tail) && start !== end) return remove(start, end);
  if (tail) return remove(start, lineEnd());
  // At the start of a line it joins the lines, and a line break is no kill.
  if (head && start === lineStart()) return { ...remove(Math.max(0, start - 1), start), killed: "" };
  if (head) return remove(lineStart(), start);
  if (back || word) {
    const limit = lineStart();
    let at = start;
    while (at > limit && /\s/.test(text[at - 1])) at--;
    while (at > limit && !/\s/.test(text[at - 1])) at--;
    return word ? remove(at, start) : cursor(at);
  }
  return null;
}

const KILLS = 32;

/**
 * The removed texts of one field, newest last, as the CLI's editor keeps them: Ctrl+Y writes the newest, then Alt+Y
 * puts the one before it in its place, round and round.
 */
export function createKillRing() {
  const ring: string[] = [];
  // Where the last yank landed. It holds while the field shows exactly what the yank left.
  let yanked: { text: string; start: number; end: number; index: number } | null = null;
  const write = (text: string, start: number, end: number, index: number): Edit => {
    const at = start + ring[index]!.length;
    yanked = { text: text.slice(0, start) + ring[index] + text.slice(end), start, end: at, index };
    return { text: yanked.text, start: at, end: at };
  };
  return {
    push(killed: string) {
      if (!killed) return;
      ring.push(killed);
      if (ring.length > KILLS) ring.shift();
    },
    yank: (text: string, start: number, end: number) => (ring.length ? write(text, start, end, ring.length - 1) : null),
    pop(text: string) {
      if (!yanked || yanked.text !== text || ring.length < 2) return null;
      return write(text, yanked.start, yanked.end, (yanked.index || ring.length) - 1);
    },
  };
}
export type KillRing = ReturnType<typeof createKillRing>;

/** Ctrl+Y and Alt+Y. Null leaves the key to the field: with nothing removed it is the platform's own (redo, `¥`). */
export function yankEdit(event: KeyboardEvent, ring: KillRing, text: string, start: number, end: number) {
  if (event.isComposing || event.defaultPrevented) return null;
  if (matchesKeyboardEvent(event, "Control+Y")) return ring.yank(text, start, end);
  if (matchesKeyboardEvent(event, "Alt+Y")) return ring.pop(text);
  return null;
}

/**
 * Option+O, the CLI's `/fast`. macOS types `ø` with it on most layouts; where it types a letter of the language, as `ó`
 * on the Polish one, the letter stays text.
 */
export const isSpeedKey = (event: KeyboardEvent, mac: boolean) =>
  matchesKeyboardEvent(event, "Alt+O") && (!mac || /^[oø]$/iu.test(event.key));

/** Ctrl+_, which terminals and keyboards also send as Ctrl+Shift+-: the CLI's undo on every system. */
export const isUndoKey = (event: KeyboardEvent) =>
  event.ctrlKey && !event.altKey && !event.metaKey && (event.key === "_" || (event.shiftKey && event.key === "-"));
