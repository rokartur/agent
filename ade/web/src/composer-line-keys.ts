import { matchesKeyboardEvent } from "@tanstack/react-hotkeys";
import type { Edit } from "./composer-markdown";

const mac = navigator.userAgent.includes("Mac");

// Mirror cli/src/tui/editor.rs. Punctuation belongs to the word, and a word
// motion never crosses a hard line break. Browser offsets are UTF-16 indices.
export function lineEdit(event: KeyboardEvent, text: string, start: number, end: number): Edit | null {
  if (event.shiftKey || event.isComposing || event.defaultPrevented) return null;
  if (event.key !== "Home" && event.key !== "End" && !event.altKey && !event.metaKey && !event.ctrlKey) return null;
  const ctrl = event.ctrlKey && !event.altKey && !event.metaKey;
  const alt = event.altKey && !event.ctrlKey && !event.metaKey;
  const cmd = event.metaKey && !event.ctrlKey && !event.altKey;
  const plain = !event.ctrlKey && !event.metaKey && !event.altKey;
  if (!ctrl && !alt && !cmd && !plain) return null;
  const key = event.key;
  const cursor = (at: number) => ({ text, start: at, end: at });
  const remove = (a: number, b: number) => ({ ...cursor(a), text: text.slice(0, a) + text.slice(b) });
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
  if (forward) {
    const limit = lineEnd();
    let at = end;
    while (at < limit && /\s/.test(text[at])) at++;
    while (at < limit && !/\s/.test(text[at])) at++;
    return cursor(at);
  }
  const word =
    ((alt || ctrl) && key === "Backspace") ||
    (ctrl && (matchesKeyboardEvent(event, "Control+W") || matchesKeyboardEvent(event, "Control+H")));
  const head = (cmd && key === "Backspace") || (ctrl && matchesKeyboardEvent(event, "Control+U"));
  const tail = ctrl && matchesKeyboardEvent(event, "Control+K");
  if ((word || head || tail) && start !== end) return remove(start, end);
  if (tail) return remove(start, lineEnd());
  if (head) return remove(start === lineStart() ? Math.max(0, start - 1) : lineStart(), start);
  if (back || word) {
    const limit = lineStart();
    let at = start;
    while (at > limit && /\s/.test(text[at - 1])) at--;
    while (at > limit && !/\s/.test(text[at - 1])) at--;
    return word ? remove(at, start) : cursor(at);
  }
  return null;
}
