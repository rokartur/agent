// Keys as the gpui ADE writes them (`ade/src/keys.rs`): each command keeps its id, and `~/.agents/app/keybindings.json`
// maps an id to its key, or to null for no key, so a user's file works unchanged in both apps.
import { useQuery } from "@tanstack/react-query";
import { useMemo } from "react";
import { keybindings } from "./ipc";

const mac = navigator.userAgent.includes("Mac");

/** The commands the page runs from a key or the command palette, with the gpui ADE's default keys. */
export const COMMANDS = [
  { id: "ade::Quit", title: "Quit", key: "secondary-q" },
  { id: "ade::NewSession", title: "New session", key: "secondary-n" },
  { id: "ade::OpenSettings", title: "Open settings", key: "secondary-," },
  { id: "ade::JumpPalette", title: "Jump to session", key: "secondary-j" },
  { id: "ade::CommandPalette", title: "Command palette", key: "secondary-k" },
  { id: "ade::ShowShortcuts", title: "Keyboard shortcuts", key: "secondary-/" },
  { id: "ade::QuickOpen", title: "Open a file", key: "secondary-p" },
  { id: "ade::SearchFiles", title: "Search the files", key: "secondary-shift-f" },
  { id: "ade::SearchSessions", title: "Search the sessions", key: "secondary-shift-j" },
  { id: "ade::ToggleSidebar", title: "Toggle sidebar", key: "secondary-b" },
  { id: "ade::TogglePanel", title: "Toggle panel", key: "secondary-alt-b" },
  { id: "ade::NextTab", title: "Next tab", key: "secondary-shift-]" },
  { id: "ade::PreviousTab", title: "Previous tab", key: "secondary-shift-[" },
  { id: "ade::CloseTab", title: "Close tab", key: "secondary-w" },
  { id: "ade::PreviousRecentTab", title: "Previous recent tab", key: "ctrl-tab" },
  // F6 walks the panes as in VS Code and Windows; Tab stays with the controls inside a pane.
  { id: "ade::FocusNextPane", title: "Focus next pane", key: "f6" },
  { id: "ade::FocusPreviousPane", title: "Focus previous pane", key: "shift-f6" },
  { id: "ade::OpenBrowser", title: "Open browser", key: null },
  { id: "ade::ShowFiles", title: "Show files", key: null },
  { id: "ade::ReviewChanges", title: "Review the changes", key: null },
  { id: "ade::ShowPullRequests", title: "Show pull requests", key: null },
  { id: "ade::ShowIssues", title: "Show issues", key: null },
  { id: "ade::ShowActivity", title: "Show activity", key: null },
  { id: "terminal::ToggleTerminal", title: "Toggle terminal", key: "ctrl-`" },
  { id: "terminal::NewTerminal", title: "New terminal", key: null },
] as const;

export type CommandId = (typeof COMMANDS)[number]["id"];
export type Stroke = { key: string; ctrl: boolean; alt: boolean; shift: boolean; meta: boolean };

/** Each command's key under the user's `keybindings.json`; a command the file unassigns has none. */
export function useKeys() {
  const overrides = useQuery({ queryKey: ["keybindings"], queryFn: keybindings, staleTime: Infinity });
  // Stable while the file is: useQuitHold restarts its listeners, and drops a running hold, when its key changes.
  return useMemo(() => resolve(overrides.data ?? {}), [overrides.data]);
}

export function resolve(overrides: Record<string, string | null>) {
  const keys = new Map<CommandId, Stroke | null>();
  for (const command of COMMANDS) {
    const key = command.id in overrides ? overrides[command.id] : command.key;
    keys.set(command.id, key ? parse(key) : null);
  }
  return keys;
}

/**
 * `secondary-shift-]` as a stroke: secondary is cmd on macOS and ctrl elsewhere, cmd (or super, win) is the platform
 * key. A key that does not parse is reported and left unbound.
 */
export function parse(text: string): Stroke | null {
  // shortcut: a sequence of strokes (`ctrl-k ctrl-s`) is left unbound; none of the page's commands has one by default.
  if (text.trim().includes(" ")) {
    console.error(`ade: keybindings.json: "${text}" is a sequence of keys, which this window does not run yet`);
    return null;
  }
  const parts = text.trim().split("-");
  // `cmd--` ends in an empty part: the key is the minus itself.
  const key = parts.at(-1) === "" ? "-" : parts.pop()!.toLowerCase();
  if (key === "-") parts.splice(-2);
  const stroke = { key, ctrl: false, alt: false, shift: false, meta: false };
  for (const part of parts) {
    const modifier = part.toLowerCase();
    if (modifier === "ctrl" || modifier === "control") stroke.ctrl = true;
    else if (modifier === "alt" || modifier === "option") stroke.alt = true;
    else if (modifier === "shift") stroke.shift = true;
    else if (modifier === "cmd" || modifier === "super" || modifier === "win") stroke.meta = true;
    else if (modifier === "secondary") stroke[mac ? "meta" : "ctrl"] = true;
    else {
      console.error(`ade: keybindings.json: "${text}" has an unknown modifier ${part}`);
      return null;
    }
  }
  return stroke;
}

type KeyEvent = Pick<KeyboardEvent, "code" | "key" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey">;

export function matches(event: KeyEvent, stroke: Stroke) {
  const others = event.ctrlKey === stroke.ctrl && event.altKey === stroke.alt && event.metaKey === stroke.meta;
  if (!others) return false;
  if (event.shiftKey === stroke.shift && keyOf(event) === stroke.key) return true;
  // A shifted symbol such as `~` names its own shift.
  return stroke.key.length === 1 && !stroke.shift && event.key === stroke.key && event.key !== keyOf(event);
}

/** A key pressed in the shortcut recorder as `keybindings.json` writes it, such as `cmd-shift-u`; null for a lone modifier. */
export function recorded(event: KeyEvent) {
  if (["Meta", "Control", "Alt", "Shift"].includes(event.key)) return null;
  // gpui's own order and names (Keystroke::unparse), so a recorded key reads as one the gpui ADE wrote.
  const platform = mac ? "cmd" : navigator.userAgent.includes("Windows") ? "win" : "super";
  const modifiers = [
    event.ctrlKey && "ctrl",
    event.altKey && "alt",
    event.metaKey && platform,
    event.shiftKey && "shift",
  ];
  return [...modifiers.filter(Boolean), keyOf(event)].join("-");
}

export function sameStroke(a: Stroke | null, b: Stroke | null) {
  return JSON.stringify(a) === JSON.stringify(b);
}

/** The stroke as a hint writes it: `⌘⇧K` on macOS, `Ctrl+Shift+K` elsewhere. */
export function label(stroke: Stroke) {
  const key = stroke.key.length === 1 ? stroke.key.toUpperCase() : stroke.key[0]!.toUpperCase() + stroke.key.slice(1);
  if (mac)
    return `${stroke.ctrl ? "⌃" : ""}${stroke.alt ? "⌥" : ""}${stroke.shift ? "⇧" : ""}${stroke.meta ? "⌘" : ""}${key}`;
  const modifiers = [stroke.ctrl && "Ctrl", stroke.alt && "Alt", stroke.shift && "Shift", stroke.meta && "Win"];
  return [...modifiers.filter(Boolean), key].join("+");
}

const CODES: Record<string, string> = {
  Backquote: "`",
  Minus: "-",
  Equal: "=",
  BracketLeft: "[",
  BracketRight: "]",
  Backslash: "\\",
  Semicolon: ";",
  Quote: "'",
  Comma: ",",
  Period: ".",
  Slash: "/",
  Space: "space",
  ArrowUp: "up",
  ArrowDown: "down",
  ArrowLeft: "left",
  ArrowRight: "right",
};

/** The key under the finger in gpui's names, from its place on a US layout so that shift and option do not change it. */
function keyOf(event: KeyEvent) {
  const { code } = event;
  if (code.startsWith("Key")) return code.slice(3).toLowerCase();
  if (code.startsWith("Digit")) return code.slice(5);
  return CODES[code] ?? code.toLowerCase();
}
