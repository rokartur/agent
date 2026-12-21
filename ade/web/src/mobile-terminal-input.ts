// What the paired device's terminal sends to the computer (MOB-05): the keys a touch keyboard lacks, a sticky Ctrl or
// Alt on the next key, a paste, and the pieces a long write goes in. The rules are T3 Code's for its phone terminal
// (packages/client-runtime/src/mobileTerminalInput.ts in nightly 6517), with two additions a browser can make because
// xterm knows the program's modes: arrows follow the application cursor mode, and a paste is bracketed where the
// program asked for it.
const ESC = "\u001b";

/** The most the computer takes in one write, in bytes of UTF-8 (`MAX_WRITE_BYTES` in mobile_terminal/policy.rs). */
export const WRITE_BYTES = 65_536;

export type Modifier = "ctrl" | "alt";
export type Modifiers = { ctrl: boolean; alt: boolean };
export const PLAIN: Modifiers = { ctrl: false, alt: false };

export function toggled(modifiers: Modifiers, which: Modifier): Modifiers {
  return { ...modifiers, [which]: !modifiers[which] };
}

export type Arrow = "up" | "down" | "right" | "left";
const ARROW_FINAL: Record<Arrow, string> = { up: "A", down: "B", right: "C", left: "D" };

export type BarKey =
  | { kind: "arrow"; id: Arrow; label: string; name: string }
  | { kind: "text"; id: string; label: string; name: string; data: string }
  | { kind: "modifier"; id: Modifier; label: string; name: string }
  | { kind: "action"; id: "clear" | "paste" | "keyboard"; label: string; name: string };

/** The bar above the keyboard, in T3 Code's order; Ctrl+C has a key of its own, as this app's bar always had. */
export const BAR_KEYS: BarKey[] = [
  { kind: "arrow", id: "up", label: "↑", name: "Up" },
  { kind: "arrow", id: "down", label: "↓", name: "Down" },
  { kind: "arrow", id: "left", label: "←", name: "Left" },
  { kind: "arrow", id: "right", label: "→", name: "Right" },
  { kind: "text", id: "escape", label: "esc", name: "Escape", data: ESC },
  { kind: "modifier", id: "ctrl", label: "ctrl", name: "Control" },
  { kind: "modifier", id: "alt", label: "alt", name: "Alt" },
  { kind: "text", id: "tab", label: "tab", name: "Tab", data: "\t" },
  { kind: "text", id: "interrupt", label: "^C", name: "Control C, interrupt", data: "\u0003" },
  { kind: "action", id: "clear", label: "clear", name: "Clear terminal" },
  { kind: "text", id: "tilde", label: "~", name: "Tilde", data: "~" },
  { kind: "text", id: "pipe", label: "|", name: "Pipe", data: "|" },
  { kind: "text", id: "slash", label: "/", name: "Slash", data: "/" },
  { kind: "text", id: "dash", label: "-", name: "Dash", data: "-" },
  { kind: "action", id: "paste", label: "Paste", name: "Paste" },
  { kind: "action", id: "keyboard", label: "⌨", name: "Keyboard" },
];

/** xterm's number for the modifiers held with a cursor key: 3 Alt, 5 Ctrl, 7 both. */
const modifierCode = (modifiers: Modifiers) => 1 + (modifiers.alt ? 2 : 0) + (modifiers.ctrl ? 4 : 0);

/** An arrow key. `application` is the program's cursor key mode (DECCKM), which a modifier does not follow. */
export function arrow(which: Arrow, modifiers: Modifiers, application: boolean) {
  const final = ARROW_FINAL[which];
  if (modifiers.ctrl || modifiers.alt) return `${ESC}[1;${modifierCode(modifiers)}${final}`;
  return `${ESC}${application ? "O" : "["}${final}`;
}

/** Ctrl with `key`: the control character a terminal reads for it, or the key where Ctrl changes nothing. */
function withCtrl(key: string) {
  const lower = key.toLowerCase();
  if (lower >= "a" && lower <= "z") return String.fromCharCode(lower.charCodeAt(0) - 96);
  switch (key) {
    case "@":
    case " ":
      return "\u0000";
    case "[":
      return ESC;
    case "\\":
      return "\u001c";
    case "]":
      return "\u001d";
    case "^":
      return "\u001e";
    case "_":
      return "\u001f";
    case "?":
      return "\u007f";
    default:
      return key;
  }
}

const ARROW_SENT = new RegExp(`^${ESC}[\\[O]([ABCD])$`);

/**
 * What the keyboard sent, with the sticky modifiers on it. A modifier is for one key: more than one character, such
 * as a word a swipe keyboard typed, goes as it is.
 */
export function modified(data: string, modifiers: Modifiers) {
  if (!modifiers.ctrl && !modifiers.alt) return data;
  const cursor = ARROW_SENT.exec(data);
  if (cursor) return `${ESC}[1;${modifierCode(modifiers)}${cursor[1]}`;
  if (Array.from(data).length !== 1) return data;
  const key = modifiers.ctrl ? withCtrl(data) : data;
  return modifiers.alt ? ESC + key : key;
}

// Everything below a space except tab, line feed and carriage return, and DEL: what could act by itself in a shell
// or end a bracketed paste early.
function safeControl(char: string) {
  return char === "\t" || char === "\n" || char === "\r" ? char : " ";
}

/**
 * Pasted text as it is typed: control characters become spaces, a line end becomes Return. `bracketed` is whether the
 * program asked for bracketed pastes (DECSET 2004), so it takes the text as a paste and not as typing.
 */
export function pasteData(text: string, bracketed: boolean) {
  const typed = text.replace(/\p{Cc}/gu, safeControl).replace(/\r\n|\n/g, "\r");
  if (!typed) return "";
  return bracketed ? `${ESC}[200~${typed}${ESC}[201~` : typed;
}

/** The end of a bracketed paste `data` starts and has not ended when only part of it was sent. */
export function closingOf(data: string) {
  return data.startsWith(`${ESC}[200~`) ? `${ESC}[201~` : null;
}

function bytesOf(code: number) {
  if (code < 0x80) return 1;
  if (code < 0x800) return 2;
  // A lone half of a surrogate pair leaves as U+FFFD, three bytes, like every other character below U+10000.
  return code < 0x10000 ? 3 : 4;
}

/** How many bytes `text` is as the computer counts it: UTF-8. */
export function byteLength(text: string) {
  let bytes = 0;
  for (const char of text) bytes += bytesOf(char.codePointAt(0)!);
  return bytes;
}

/** `data` in pieces of at most `limit` bytes, none ending inside a character. */
export function pieces(data: string, limit = WRITE_BYTES) {
  const parts: string[] = [];
  let part = "";
  let bytes = 0;
  for (const char of data) {
    const size = bytesOf(char.codePointAt(0)!);
    if (bytes + size > limit && part) {
      parts.push(part);
      part = "";
      bytes = 0;
    }
    part += char;
    bytes += size;
  }
  if (part) parts.push(part);
  return parts;
}

/** Ctrl+C or Ctrl+D by itself: it goes before whatever still waits to be sent. */
export function isInterrupt(data: string) {
  return data === "\u0003" || data === "\u0004";
}
