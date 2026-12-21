// Where subagents, side chats and forks open, kept on this device as T3 Code's ClientSettings keeps
// `sideThreadOpenTarget`. A versioned document of its own in localStorage, read tolerantly and shared by every
// window, as `settings-store.ts` does for the device's other preferences. The preference is read when something
// opens: a change moves nothing that is open.
import { useSyncExternalStore } from "react";
import {
  DEFAULT_SIDE_THREAD_OPEN_TARGET,
  SIDE_THREAD_OPEN_TARGETS,
  type SideThreadOpenTarget,
} from "./side-chat-model";

export const SIDE_CHAT_PREFS_KEY = "agent.settings.side-chat.v1";
export const SIDE_CHAT_PREFS_VERSION = 1;

type Stored = Record<string, unknown>;

const isRecord = (value: unknown): value is Stored =>
  typeof value === "object" && value !== null && !Array.isArray(value);

/** The stored document's target. A value this build does not know is the default; other fields stay in `rest`. */
export function parseSideChatPrefs(text: string | null | undefined): { target: SideThreadOpenTarget; rest: Stored } {
  let stored: unknown;
  try {
    stored = text ? JSON.parse(text) : undefined;
  } catch {
    stored = undefined;
  }
  if (!isRecord(stored)) return { target: DEFAULT_SIDE_THREAD_OPEN_TARGET, rest: {} };
  const { sideThreadOpenTarget, version, ...rest } = stored;
  void version;
  return {
    target: SIDE_THREAD_OPEN_TARGETS.includes(sideThreadOpenTarget as SideThreadOpenTarget)
      ? (sideThreadOpenTarget as SideThreadOpenTarget)
      : DEFAULT_SIDE_THREAD_OPEN_TARGET,
    rest,
  };
}

export function serializeSideChatPrefs(target: SideThreadOpenTarget, rest: Stored = {}): string {
  return JSON.stringify({ ...rest, version: SIDE_CHAT_PREFS_VERSION, sideThreadOpenTarget: target });
}

type KeyValueStorage = Pick<Storage, "getItem" | "setItem">;

export interface SideChatPrefsStore {
  get(): SideThreadOpenTarget;
  /** Writes the choice; other windows hear it through the `storage` event. */
  set(target: SideThreadOpenTarget): void;
  reset(): void;
  subscribe(listener: () => void): () => void;
  /** Reads storage again, after another window wrote it. */
  refresh(): void;
}

export function createSideChatPrefsStore(storage: KeyValueStorage | null): SideChatPrefsStore {
  const read = () => {
    try {
      return parseSideChatPrefs(storage?.getItem(SIDE_CHAT_PREFS_KEY));
    } catch {
      // Storage can refuse access; the window then keeps its choice for this run only.
      return { target: DEFAULT_SIDE_THREAD_OPEN_TARGET, rest: {} };
    }
  };
  let target = read().target;
  const listeners = new Set<() => void>();
  const publish = (next: SideThreadOpenTarget) => {
    if (next === target) return;
    target = next;
    for (const listener of listeners) listener();
  };
  const set = (next: SideThreadOpenTarget) => {
    if (next === target) return;
    try {
      // Another window may have written since this one read: its unknown fields are kept.
      storage?.setItem(SIDE_CHAT_PREFS_KEY, serializeSideChatPrefs(next, read().rest));
    } catch {
      // A full or refused storage keeps the choice for this run.
    }
    publish(next);
  };
  return {
    get: () => target,
    set,
    reset: () => set(DEFAULT_SIDE_THREAD_OPEN_TARGET),
    subscribe(listener) {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
    refresh: () => publish(read().target),
  };
}

function browserStorage(): KeyValueStorage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

/** This window's choice. */
export const sideChatPrefs = createSideChatPrefsStore(browserStorage());

if (typeof window !== "undefined") {
  window.addEventListener("storage", (event) => {
    if (event.key === null || event.key === SIDE_CHAT_PREFS_KEY) sideChatPrefs.refresh();
  });
}

/** The device's choice and its setters, for the settings row. Opening reads `sideChatPrefs.get()` at that moment. */
export function useSideThreadOpenTarget(store: SideChatPrefsStore = sideChatPrefs) {
  const target = useSyncExternalStore(store.subscribe, store.get, store.get);
  return [target, store.set, store.reset] as const;
}
