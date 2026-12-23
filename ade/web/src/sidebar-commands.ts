// The thread actions the window's keys run through the sidebar: T3 Code 0.1.18's `thread.undo` (mod+z),
// `thread.settle` (mod+shift+s), `thread.pin` (mod+shift+p) and `thread.toggleRead`, and `thread.next` and
// `thread.previous` (mod+shift+] and mod+shift+[, with ctrl+tab and ctrl+shift+tab on the desktop), which open the
// thread after or before the open one in the list's order. The keymap lives with the window (`keys.ts`); it calls
// `runSidebarCommand`, and the mounted sidebar answers for the open thread.
export type SidebarCommand =
  | "thread.undo"
  | "thread.settle"
  | "thread.pin"
  | "thread.regenerateTitle"
  | "thread.toggleRead"
  | "thread.next"
  | "thread.previous";

// Sending changes the activity sort order. Capture the next visible row before the prompt is accepted.
let jump: ((index: number) => void) | undefined;
export function registerThreadJump(handler: (index: number) => void) {
  jump = handler;
  return () => {
    if (jump === handler) jump = undefined;
  };
}
export function jumpThread(index: number) {
  jump?.(index);
}

let readOrder: (() => readonly string[]) | undefined;
export function registerThreadOrder(read: () => readonly string[]) {
  readOrder = read;
  return () => {
    if (readOrder === read) readOrder = undefined;
  };
}

export function nextThreadAfter(id: string) {
  const order = readOrder?.();
  const index = order?.indexOf(id) ?? -1;
  return index < 0 ? undefined : order?.[index + 1];
}

const handlers = new Map<SidebarCommand, () => boolean>();

/** Answers `command` while mounted; returns the unregister. */
export function registerSidebarCommand(command: SidebarCommand, handler: () => boolean) {
  handlers.set(command, handler);
  return () => {
    if (handlers.get(command) === handler) handlers.delete(command);
  };
}

/** Runs `command`; false when no sidebar is mounted or it had nothing to act on, so the key can fall through. */
export function runSidebarCommand(command: SidebarCommand) {
  return handlers.get(command)?.() ?? false;
}

// T3 Code's mod+z. A new notice owns it even inside a text field, until another key press or an edit hands the key
// back to the field's own undo. A held key undoes once.
let offered = false;
let claimed = false;
let held: string | null = null;

/** Says whether the sidebar offers an undo now; each new offer claims the key again. */
export function offerThreadUndo(on: boolean) {
  offered = on;
  claimed = on;
}

/** Whether the undo key works inside a text field too: under a fresh offer, and while the press that undid lasts. */
export const undoClaimsFields = () => (offered && claimed) || held !== null;

/** Text changed without a key press, by a paste from a menu or dictation: the field's undo is its own again. */
export function releaseThreadUndo() {
  claimed = false;
}

const MODIFIERS = new Set(["Alt", "Control", "Meta", "Shift"]);

/** Hears each key press before any command does; `undoes` says the press is the undo key's. */
export function hearUndoKey(event: Pick<KeyboardEvent, "key" | "repeat">, undoes: boolean) {
  if (event.repeat || MODIFIERS.has(event.key)) return;
  held = null;
  if (!undoes) claimed = false;
}

/** Whether the undo key does something: an undo is offered, or the key that undid is still down. */
export function undoTakes(event?: Pick<KeyboardEvent, "code" | "repeat">) {
  return event?.repeat ? event.code === held : offered;
}

/** The press `code` undid: its repeats must not reach the field below. */
export function holdUndoKey(code: string) {
  held = code;
}
