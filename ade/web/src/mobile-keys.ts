// A hardware keyboard on a phone or tablet (MOB-05), as T3's key commands: Cmd+1–9 opens the nth session of the list,
// Cmd+K the palette (">" there lists actions only), Cmd+N a new session, Cmd+[ back, Cmd+\ the list beside a session,
// Cmd+Shift+T the terminal, Cmd+Shift+R pull requests, Cmd+Shift+C copies the session's reference, Cmd+Shift+H the
// next computer, Cmd+Z takes back the last settle, archive or unpin while its notice shows. Cmd is Ctrl off Apple devices. Return follows Settings → Keyboard while no on-screen keyboard shows;
// the on-screen keyboard's Return always starts a new line, as the shared composer does on touch screens.

export type KeyCommand =
  | { type: "jump"; index: number }
  | { type: "palette" }
  | { type: "newTask" }
  | { type: "find" }
  | { type: "back" }
  | { type: "toggleSidebar" }
  | { type: "terminal" }
  | { type: "review" }
  | { type: "copyReference" }
  | { type: "cycleHost" }
  | { type: "undo" };

type Keys = Pick<KeyboardEvent, "key" | "code" | "metaKey" | "ctrlKey" | "shiftKey" | "altKey" | "isComposing">;

export function isApple(platform: string, userAgent: string) {
  return /Mac|iPhone|iPad|iPod/.test(platform) || /iPhone|iPad|iPod|Macintosh/.test(userAgent);
}

/** The command a key press names, or null. */
export function keyCommand(event: Keys, apple: boolean): KeyCommand | null {
  if (event.isComposing || event.altKey) return null;
  const mod = apple
    ? event.metaKey && !event.ctrlKey
    : (event.ctrlKey || event.metaKey) && !(event.ctrlKey && event.metaKey);
  if (!mod) return null;
  const digit = /^Digit([1-9])$/.exec(event.code)?.[1] ?? /^[1-9]$/.exec(event.key)?.[0];
  const key = event.key.length === 1 ? event.key.toLowerCase() : event.key;
  const code = event.code;
  if (!event.shiftKey) {
    if (digit) return { type: "jump", index: Number(digit) - 1 };
    if (key === "k" || code === "KeyK") return { type: "palette" };
    if (key === "n" || code === "KeyN") return { type: "newTask" };
    if (key === "f" || code === "KeyF") return { type: "find" };
    if (key === "[" || code === "BracketLeft") return { type: "back" };
    if (key === "\\" || code === "Backslash") return { type: "toggleSidebar" };
    if (key === "z") return { type: "undo" };
    return null;
  }
  if (code === "KeyT" || key === "t") return { type: "terminal" };
  if (code === "KeyR" || key === "r") return { type: "review" };
  if (code === "KeyC" || key === "c") return { type: "copyReference" };
  if (code === "KeyH" || key === "h") return { type: "cycleHost" };
  return null;
}

/** The shortcut as the device writes it, for menus and the palette. */
export function shortcutLabel(command: KeyCommand["type"], apple: boolean, index = 0) {
  const mod = apple ? "⌘" : "Ctrl+";
  const shift = apple ? "⇧" : "Shift+";
  switch (command) {
    case "jump":
      return `${mod}${index + 1}`;
    case "palette":
      return `${mod}K`;
    case "newTask":
      return `${mod}N`;
    case "find":
      return `${mod}F`;
    case "back":
      return `${mod}[`;
    case "toggleSidebar":
      return `${mod}\\`;
    case "terminal":
      return `${mod}${shift}T`;
    case "review":
      return `${mod}${shift}R`;
    case "copyReference":
      return `${mod}${shift}C`;
    case "cycleHost":
      return `${mod}${shift}H`;
    case "undo":
      return `${mod}Z`;
  }
}

/**
 * Whether an on-screen keyboard covers part of the page: the visible viewport is shorter than the tallest the page
 * had in this orientation. A hardware keyboard shows at most a bar of shortcuts, under the threshold.
 */
export function createKeyboardWatch(
  win: Pick<Window, "innerWidth" | "innerHeight"> & { visualViewport: VisualViewport | null },
) {
  const tallest = { portrait: 0, landscape: 0 };
  const orientation = () => (win.innerWidth > win.innerHeight ? "landscape" : "portrait");
  const visible = () => {
    const viewport = win.visualViewport;
    return viewport ? viewport.height * viewport.scale : win.innerHeight;
  };
  const measure = () => {
    const side = orientation();
    tallest[side] = Math.max(tallest[side], win.innerHeight, visible());
  };
  measure();
  return {
    measure,
    shown() {
      measure();
      return tallest[orientation()] - visible() > 120;
    },
  };
}

export type ReturnKey = "send" | "newline";

/** What Return does in the composer, as T3's Settings → Keyboard says it. */
export function returnAction(event: Keys, setting: ReturnKey, softKeyboard: boolean): "send" | "newline" | null {
  if (event.key !== "Enter" || event.isComposing) return null;
  const mod = event.metaKey || event.ctrlKey;
  if (mod) return "send";
  if (softKeyboard || event.shiftKey || event.altKey) return "newline";
  return setting === "send" ? "send" : "newline";
}

const COMPOSER = 'textarea[data-slot="prompt-input-textarea"]';

/**
 * On a touch screen the shared composer leaves plain Return to the text: right for the on-screen keyboard, wrong for
 * a hardware one set to send. This sends from there, before the composer sees the key, and leaves everything else
 * (menus, the input method, a fine pointer, which the composer handles itself) alone.
 */
export function installReturnKey(
  win: Window,
  setting: () => ReturnKey,
  softKeyboard: () => boolean,
  coarse: () => boolean = () => win.matchMedia("(pointer: coarse)").matches,
) {
  const onKey = (event: KeyboardEvent) => {
    if (event.defaultPrevented || event.keyCode === 229) return;
    const target = event.target;
    if (!(target instanceof HTMLTextAreaElement) || !target.matches(COMPOSER)) return;
    // An open @, / or $ menu takes Return to pick its row.
    if (target.getAttribute("aria-activedescendant") || target.getAttribute("aria-controls")) return;
    if (!coarse() || event.metaKey || event.ctrlKey) return;
    if (returnAction(event, setting(), softKeyboard()) !== "send") return;
    event.preventDefault();
    event.stopPropagation();
    target.form?.requestSubmit();
  };
  win.addEventListener("keydown", onKey, { capture: true });
  return () => win.removeEventListener("keydown", onKey, { capture: true });
}

/** Calls `run` with each command a key press names; a command `run` takes has its key kept from the browser. */
export function installKeyCommands(win: Window, apple: boolean, run: (command: KeyCommand) => boolean) {
  const onKey = (event: KeyboardEvent) => {
    if (event.defaultPrevented || event.repeat) return;
    const command = keyCommand(event, apple);
    if (command && run(command)) {
      event.preventDefault();
      event.stopPropagation();
    }
  };
  win.addEventListener("keydown", onKey, { capture: true });
  return () => win.removeEventListener("keydown", onKey, { capture: true });
}
