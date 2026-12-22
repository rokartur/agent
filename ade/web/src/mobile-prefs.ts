// What this device remembers for itself, never sent to the computer: how Return behaves on a hardware keyboard
// (MOB-05), the project a new session starts in (MOB-06) and the widgets placed on Home (MOB-08). Appearance has its
// own store (appearance.ts), shared with the desktop app and also kept on the device.
import { useSyncExternalStore } from "react";

/** As T3's Settings → Keyboard: "Send message" sends on Return, "Insert new line" sends on Cmd/Ctrl-Return. */
export type ReturnKey = "send" | "newline";

export type Prefs = {
  returnKey: ReturnKey;
  nextComputer: string;
  /** The project path each computer's last new session used, by the computer's id. */
  lastProject: Record<string, string>;
  /** The widgets placed on Home, in order, by the computer's id; `usage` is the Subscription usage widget. */
  placed: Record<string, string[]>;
  /** Read aloud goes on while the app is in the background, as long as the browser allows. */
  readAloudBackground: boolean;
};

export const DEFAULT_PREFS: Prefs = {
  nextComputer: "",
  returnKey: "send",
  lastProject: {},
  placed: {},
  readAloudBackground: true,
};
export const USAGE_WIDGET = "usage";
const KEY = "agent-mobile:prefs";

type Storage = Pick<globalThis.Storage, "getItem" | "setItem">;

function parse(text: string | null | undefined): Prefs {
  if (!text) return DEFAULT_PREFS;
  try {
    const value = JSON.parse(text) as Partial<Prefs>;
    const record = (field: unknown) =>
      field && typeof field === "object" && !Array.isArray(field) ? (field as Record<string, never>) : {};
    return {
      nextComputer: typeof value.nextComputer === "string" ? value.nextComputer : "",
      returnKey: value.returnKey === "newline" ? "newline" : "send",
      lastProject: record(value.lastProject),
      placed: record(value.placed),
      readAloudBackground: value.readAloudBackground !== false,
    };
  } catch {
    return DEFAULT_PREFS;
  }
}

export type PrefsStore = ReturnType<typeof createPrefs>;

export function createPrefs(storage: Storage | null) {
  let state = parse(safeGet(storage));
  const watchers = new Set<() => void>();
  return {
    getState: () => state,
    subscribe(watcher: () => void) {
      watchers.add(watcher);
      return () => void watchers.delete(watcher);
    },
    update(change: Partial<Prefs> | ((current: Prefs) => Partial<Prefs>)) {
      state = { ...state, ...(typeof change === "function" ? change(state) : change) };
      try {
        storage?.setItem(KEY, JSON.stringify(state));
      } catch {
        // A browser that keeps nothing for the site still applies it until the page closes.
      }
      for (const watcher of watchers) watcher();
    },
    /** Takes what another tab of this app saved. */
    reload() {
      state = parse(safeGet(storage));
      for (const watcher of watchers) watcher();
    },
  };
}

function safeGet(storage: Storage | null) {
  try {
    return storage?.getItem(KEY);
  } catch {
    return null;
  }
}

function deviceStorage(): Storage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

export const prefs = createPrefs(deviceStorage());
export const PREFS_KEY = KEY;

export function usePrefs(): Prefs {
  return useSyncExternalStore(prefs.subscribe, prefs.getState, prefs.getState);
}

/** Return sends on a hardware keyboard when the device's setting says so. */
export const enterSends = () => prefs.getState().returnKey === "send";

/** The widgets placed for `host`: Subscription usage first on a device that never chose. */
export function placedFor(state: Prefs, host: string) {
  return state.placed[host] ?? [USAGE_WIDGET];
}

export function place(state: Prefs, host: string, id: string): Partial<Prefs> {
  const current = placedFor(state, host);
  if (current.includes(id)) return {};
  return { placed: { ...state.placed, [host]: [...current, id] } };
}

export function unplace(state: Prefs, host: string, id: string): Partial<Prefs> {
  return { placed: { ...state.placed, [host]: placedFor(state, host).filter((placed) => placed !== id) } };
}

/** Moves a placed widget one step up (-1) or down (1). */
export function move(state: Prefs, host: string, id: string, step: -1 | 1): Partial<Prefs> {
  const list = [...placedFor(state, host)];
  const from = list.indexOf(id);
  const to = from + step;
  if (from < 0 || to < 0 || to >= list.length) return {};
  [list[from], list[to]] = [list[to]!, list[from]!];
  return { placed: { ...state.placed, [host]: list } };
}
