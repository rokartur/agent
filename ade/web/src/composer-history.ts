// Sent prompts recalled with the arrows, after T3 Code's `composerPromptHistory.ts` and `composerCommandKey.ts` at
// 3f4e5a2: ArrowUp in an empty composer brings back the last prompt of the thread, again the one before it; ArrowDown
// goes forward and ends at an empty composer. A recalled prompt that is edited is a draft like any other.

export type HistoryEntry = { id: string; text: string };

/** The thread's sent prompts, oldest first, and how to read a page of older ones when the thread has more. */
export type PromptHistory = {
  entries: readonly HistoryEntry[];
  /** Reads older prompts, after which the history is read again; null when every prompt is already here. */
  earlier: (() => Promise<void>) | null;
};

/** The entry the composer shows, with the text it was given: an edit of that text ends the recall. */
export type HistoryPosition = { id: string; recalled: string };

/** The prompts worth recalling: none that is empty, and a prompt sent twice in a row once. */
export function historyEntries(messages: readonly HistoryEntry[]): HistoryEntry[] {
  const entries: HistoryEntry[] = [];
  for (const message of messages) {
    const text = message.text.trim();
    if (!text) continue;
    const entry = { id: message.id, text };
    if (entries.at(-1)?.text === text) entries[entries.length - 1] = entry;
    else entries.push(entry);
  }
  return entries;
}

function activeIndex(entries: readonly HistoryEntry[], position: HistoryPosition) {
  const byId = entries.findIndex((entry) => entry.id === position.id);
  // The thread was read again and the rows have new ids: the same text is the same prompt.
  return byId >= 0 ? byId : entries.findLastIndex((entry) => entry.text === position.recalled);
}

/**
 * The prompt one step back or forward, or null when the key is not for the history: a draft that was typed, or the
 * oldest prompt already shown. Forward from the newest returns an empty prompt and no position.
 */
export function stepHistory(input: {
  direction: "backward" | "forward";
  entries: readonly HistoryEntry[];
  position: HistoryPosition | null;
  current: string;
}): { position: HistoryPosition | null; text: string } | null {
  const { entries, position, current } = input;
  const active = position && position.recalled === current ? activeIndex(entries, position) : -1;
  const recall = (entry: HistoryEntry) => ({ position: { id: entry.id, recalled: entry.text }, text: entry.text });
  if (input.direction === "backward") {
    if (active < 0 && current.length > 0) return null;
    const entry = entries[active < 0 ? entries.length - 1 : active - 1];
    return entry ? recall(entry) : null;
  }
  if (active < 0) return null;
  const entry = entries[active + 1];
  return entry ? recall(entry) : { position: null, text: "" };
}

type Key = {
  key: string;
  code?: string;
  shiftKey: boolean;
  altKey: boolean;
  metaKey: boolean;
  ctrlKey: boolean;
  isComposing?: boolean;
  keyCode?: number;
  repeat?: boolean;
};

/**
 * The way an arrow, or the CLI's Ctrl+P and Ctrl+N, steps through the history; null with any other modifier and under
 * an input method.
 */
export function historyDirection(key: Key): "backward" | "forward" | null {
  if (key.shiftKey || key.altKey || key.metaKey || key.isComposing || key.keyCode === 229) return null;
  if (key.ctrlKey) {
    const letter = /^[a-z]$/iu.test(key.key) ? key.key.toLowerCase() : key.code?.replace("Key", "").toLowerCase();
    return letter === "p" ? "backward" : letter === "n" ? "forward" : null;
  }
  return key.key === "ArrowUp" ? "backward" : key.key === "ArrowDown" ? "forward" : null;
}

/**
 * Ctrl+R, the CLI's key for `/history`: `run` on the press, `swallow` while it is held, so a held key neither opens
 * the search twice nor reaches the window's Reload, which has the same key off macOS. Null for any other key, with
 * another modifier, and while an input method composes.
 */
export function historySearchKey(key: Key): "run" | "swallow" | null {
  if (key.isComposing || key.keyCode === 229) return null;
  if (!key.ctrlKey || key.metaKey || key.altKey || key.shiftKey) return null;
  const letter = /^[a-z]$/iu.test(key.key) ? key.key.toLowerCase() === "r" : key.code === "KeyR";
  if (!letter) return null;
  return key.repeat ? "swallow" : "run";
}

/**
 * What Ctrl+R does in the message field of a served session. Null leaves the key to the window: the server offers no
 * `history` command, or the key is another. `run` opens the search now; `wait` puts it behind the running turn, when
 * the server says the command waits for one; `swallow` takes the key and does nothing: it is held, or a command is
 * already in flight.
 */
export function historySearch(
  key: Key,
  session: {
    /** The server lists a `history` command. */
    offered: boolean;
    /** A turn runs, or a message is on its way. */
    occupied: boolean;
    /** The server's policy for the command: it waits for the turn to end. */
    waits: boolean;
    /** A command is in flight, or the field takes no input. */
    blocked: boolean;
  },
): "run" | "wait" | "swallow" | null {
  if (!session.offered) return null;
  const press = historySearchKey(key);
  if (press !== "run") return press;
  if (session.blocked) return "swallow";
  return session.occupied && session.waits ? "wait" : "run";
}
