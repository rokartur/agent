import type { Terminal } from "@xterm/xterm";

type Core = { coreService: { kittyKeyboard: { flags: number } } };
/** The kitty keyboard flags the program asked for, 0 without the protocol. xterm has no public way to read them. */
export const kittyFlags = (term: Terminal) =>
  (term as unknown as { _core: Core })._core.coreService.kittyKeyboard.flags;

/**
 * Whether the app or the browser keeps a key from a program that asked for the kitty protocol, which has a code for
 * every chord: a paste, a copy or a page of scrollback would reach the program instead. Without the protocol xterm
 * leaves these keys alone by itself.
 */
export function keyForApp(term: Terminal, event: KeyboardEvent) {
  if (!kittyFlags(term)) return false;
  // Command on macOS, the system's key elsewhere.
  if (event.metaKey || event.key === "Meta") return true;
  // The release of a key that an input method took would come without its press.
  if (event.type === "keyup" && event.isComposing) return true;
  if (event.key === "Insert") return !!(event.shiftKey || event.ctrlKey);
  if (event.key.toLowerCase() === "v") return event.ctrlKey && event.shiftKey && !navigator.userAgent.includes("Mac");
  if (!event.shiftKey || (event.key !== "PageUp" && event.key !== "PageDown")) return false;
  if (event.type === "keydown") {
    term.scrollLines((term.rows - 1) * (event.key === "PageUp" ? -1 : 1));
    event.preventDefault();
  }
  return true;
}
