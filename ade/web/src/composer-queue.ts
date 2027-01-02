// The window's queue of messages sent while the agent works, after T3 Code's `QueuedRunsControl.tsx` and
// `docs/user/composer.md` at 3f4e5a2: they go one at a time when the agent is idle, Stop holds them until Resume, and
// one can be opened in the composer without losing the draft that was there.
//
// A session served by `agent serve` queues on its server instead (`session_action`); this queue is for every other
// adapter, and for messages with attachments, whose files live in this window.
import { interpolate, type Translate } from "./internationalization";

export type QueuedEntry<F = unknown> = {
  id: string;
  text: string;
  files: F[];
  /** Explicitly submitted in the local composer. Never set by prompt retries. */
  shell?: true;
  /** Why the last try to send it failed. */
  error?: string;
};

/** The draft an edit displaced: it comes back when the edit ends. */
export type HeldDraft<F = unknown> = { text: string; files: F[] };

export type QueueState<F = unknown> = {
  entries: QueuedEntry<F>[];
  /** Held by Stop, or by a message that could not be sent. */
  paused: boolean;
  editing: { id: string; held: HeldDraft<F> } | null;
};

export type QueueAction<F = unknown> =
  | { type: "enqueue"; entry: QueuedEntry<F> }
  | { type: "remove"; id: string }
  | { type: "move"; id: string; by: -1 | 1 }
  | { type: "front"; id: string }
  | { type: "pause" }
  | { type: "resume" }
  /** The entry leaves the queue to be sent. */
  | { type: "take"; id: string }
  /** A private command refused before execution because the server started another turn. */
  | { type: "defer"; entry: QueuedEntry<F> }
  /** It could not be sent: back to the front, with the reason. */
  | { type: "restore"; entry: QueuedEntry<F>; error: string }
  | { type: "edit"; id: string; held: HeldDraft<F> }
  | { type: "save"; text: string; files: F[] }
  | { type: "cancel" };

export function emptyQueue<F = unknown>(): QueueState<F> {
  return { entries: [], paused: false, editing: null };
}

export function queueReducer<F>(state: QueueState<F>, action: QueueAction<F>): QueueState<F> {
  const without = (id: string) => {
    const entries = state.entries.filter((entry) => entry.id !== id);
    if (entries.length === state.entries.length) return state;
    return {
      entries,
      // Nothing left to hold.
      paused: state.paused && entries.length > 0,
      editing: state.editing?.id === id ? null : state.editing,
    };
  };
  switch (action.type) {
    case "enqueue":
      // Sending a new message continues a held queue, behind the messages already waiting.
      return { ...state, entries: [...state.entries, action.entry], paused: false };
    case "remove":
    case "take":
      return without(action.id);
    case "move": {
      const from = state.entries.findIndex((entry) => entry.id === action.id);
      const to = from + action.by;
      if (from < 0 || to < 0 || to >= state.entries.length) return state;
      const entries = [...state.entries];
      [entries[from], entries[to]] = [entries[to]!, entries[from]!];
      return { ...state, entries };
    }
    case "front": {
      const entry = state.entries.find((item) => item.id === action.id);
      if (!entry || state.entries[0] === entry) return state;
      return { ...state, entries: [entry, ...state.entries.filter((item) => item !== entry)] };
    }
    case "pause":
      return state.entries.length && !state.paused ? { ...state, paused: true } : state;
    case "resume":
      return {
        ...state,
        paused: false,
        entries: state.entries.map((entry) => (entry.error === undefined ? entry : { ...entry, error: undefined })),
      };
    case "defer":
      return { ...state, entries: [action.entry, ...state.entries] };
    case "restore":
      return { ...state, entries: [{ ...action.entry, error: action.error }, ...state.entries], paused: true };
    case "edit":
      if (state.editing || !state.entries.some((entry) => entry.id === action.id)) return state;
      return { ...state, editing: { id: action.id, held: action.held } };
    case "save": {
      const id = state.editing?.id;
      if (id === undefined) return state;
      if (!action.text.trim() && !action.files.length) return without(id);
      return {
        ...state,
        editing: null,
        entries: state.entries.map((entry) =>
          entry.id === id
            ? {
                id,
                text: action.text,
                files: action.files,
                ...(entry.shell && action.text.startsWith("!") ? { shell: true as const } : {}),
              }
            : entry,
        ),
      };
    }
    case "cancel":
      return state.editing ? { ...state, editing: null } : state;
  }
}

/**
 * The message to send now: the oldest, when the agent is idle and nothing holds the queue. The one open in the
 * composer waits for its edit, and the ones behind it wait for it.
 */
export function nextToSend<F>(state: QueueState<F>, idle: boolean): QueuedEntry<F> | null {
  const first = state.entries[0];
  if (!idle || state.paused || !first || state.editing?.id === first.id) return null;
  return first;
}

export const queueHeader = (count: number, t: Translate = interpolate) => t("{count} queued", { count });
export const queueRegionLabel = (count: number, t: Translate = interpolate) =>
  count === 1 ? t("1 queued message") : t("{count} queued messages", { count });
export const entryLabel = (position: number, total: number, t: Translate = interpolate) =>
  t("Queued message {position} of {total}, not sent", { position, total });

/** A queue longer than this folds: it shows its first messages and a button that shows the rest. */
export const QUEUE_VISIBLE_ROWS = 3;

/** Whether the queue has a fold at all. */
export const foldsQueue = (count: number) => count > QUEUE_VISIBLE_ROWS;

/** The entries a queue shows: all of a short or unfolded one, else the first ones, the row left over being the button's. */
export function visibleEntries<T>(entries: readonly T[], expanded: boolean) {
  return expanded || !foldsQueue(entries.length) ? [...entries] : entries.slice(0, QUEUE_VISIBLE_ROWS - 1);
}

export const foldLabel = (count: number, expanded: boolean, t: Translate = interpolate) =>
  expanded ? t("Show fewer") : t("Show all {count} queued", { count });
