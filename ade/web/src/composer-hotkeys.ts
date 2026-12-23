// The composer's keys that work with the focus outside its field, through TanStack Hotkeys, after T3 Code's
// `thread.stop` (Escape) and `thread.steerQueuedMessage` at 3f4e5a2. Inside the field the field's own handler has
// them (`composer-field.tsx`); here they are for a focus on the thread, on a button, or nowhere.
import { useHotkey } from "@tanstack/react-hotkeys";
import type { RefObject } from "react";

/** What has Escape before a turn does: an open menu, list or dialog. The panes of the window are no dialog. */
const OVERLAY = '[role="menu"],[role="listbox"],[role="dialog"]:not([data-panels]),[aria-modal="true"]';
/** Where a key is typed, not a command: fields, the terminal, the file editor, a search bar. */
const EDITABLE = 'input,textarea,select,[contenteditable]:not([contenteditable="false"]),.xterm,.cm-editor';

/** Where a composer is looked for: its middle and towards each edge, so a panel floating over a part hides nothing. */
const SEEN_AT = [
  [0.5, 0.5],
  [0.1, 0.5],
  [0.9, 0.5],
  [0.5, 0.15],
  [0.5, 0.85],
] as const;

/**
 * Whether `root` is there to be used: laid out, outside every inert part of the window, and with at least one of its
 * points on top. A page the window draws over its panes (Settings, Projects, Activity) leaves the thread mounted under
 * it, so being in the document says nothing.
 */
function shown(root: Element) {
  if (root.closest("[inert]")) return false;
  const box = root.getBoundingClientRect();
  if (box.width <= 0 || box.height <= 0) return false;
  const page = root.ownerDocument;
  return SEEN_AT.some(([x, y]) => {
    // Null outside the window; the element of the page over the panes where one covers the composer.
    const top = page.elementFromPoint(box.left + box.width * x, box.top + box.height * y);
    return top !== null && root.contains(top);
  });
}

/**
 * Whether a key pressed with the focus on `active` is for the composer `root`, though the focus is not in its field:
 * the focus is on something of the composer's thread that takes no typing, or nowhere while this is the only composer
 * shown. Never while a menu, a list or a dialog is open: Escape closes that first. And never for a composer that
 * cannot be seen: with Settings over a running turn, Escape closes Settings and the turn goes on.
 */
export function composerOwnsKey(root: Element | null, active: Element | null): boolean {
  if (!root) return false;
  const page = root.ownerDocument;
  if (page.querySelector(OVERLAY)) return false;
  if (!shown(root)) return false;
  if (!active || active === page.body) return page.querySelectorAll(".composer-wrap").length === 1;
  if (active.closest(EDITABLE)) return false;
  return (root.closest(".chat-body") ?? root).contains(active);
}

export function useComposerHotkeys({
  root,
  working,
  queued,
  mac,
  onStop,
  onSteerQueued,
  onSendNow,
}: {
  root: RefObject<HTMLElement | null>;
  /** A turn runs: Escape stops it. */
  working: boolean;
  /** Messages waiting in the window's queue: the steer key sends the oldest. */
  queued: number;
  mac: boolean;
  onStop: () => void;
  onSteerQueued: () => void;
  /** Sends the draft and everything waiting into the running turn; only for a session that can take them. */
  onSendNow?: () => void;
}) {
  const mine = (event: KeyboardEvent) =>
    !event.repeat &&
    !event.defaultPrevented &&
    composerOwnsKey(root.current, root.current?.ownerDocument.activeElement ?? null);
  // Neither key is taken from the page unless it is this composer's: other listeners see it as they would.
  const passive = { conflictBehavior: "allow", preventDefault: false, stopPropagation: false } as const;
  useHotkey(
    "Escape",
    (event) => {
      if (!mine(event)) return;
      event.preventDefault();
      onStop();
    },
    { ...passive, enabled: working, ignoreInputs: false },
  );
  const steer = (event: KeyboardEvent) => {
    if (!mine(event)) return;
    event.preventDefault();
    onSteerQueued();
  };
  useHotkey("Mod+Shift+Enter", steer, { ...passive, enabled: queued > 0, ignoreInputs: false });
  // On macOS ctrl+Enter is the key of its own T3 Code gives this; elsewhere it is mod+Enter, which sends.
  useHotkey(
    "Control+Enter",
    (event) => {
      if (!mine(event)) return;
      event.preventDefault();
      (onSendNow ?? onSteerQueued)();
    },
    { ...passive, enabled: mac && (queued > 0 || !!onSendNow), ignoreInputs: false },
  );
}
