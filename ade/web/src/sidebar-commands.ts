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
