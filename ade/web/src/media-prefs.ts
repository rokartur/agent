// The few choices voice input and read-aloud remember on this device. They sit in the webview's storage until the
// settings page takes them over: `loadPrefs` and `savePrefs` are the only two places that know where they are kept.
import { useSyncExternalStore } from "react";

export type MediaPrefs = {
  /** A dictation engine of `voiceStatus`, or "auto" for the app's choice. */
  voiceEngine: string;
  /** One of T3 Code's read-aloud speeds: 0.75, 1, 1.25, 1.5. */
  readAloudRate: number;
  skipCodeBlocks: boolean;
};

export type PrefsStorage = Pick<Storage, "getItem" | "setItem">;

export const PREFS_KEY = "agent.media.prefs.v1";
export const DEFAULT_PREFS: MediaPrefs = { voiceEngine: "auto", readAloudRate: 1, skipCodeBlocks: true };

const RATES = [0.75, 1, 1.25, 1.5];
const listeners = new Set<() => void>();
let cached: MediaPrefs | null = null;

function deviceStorage(): PrefsStorage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

/** The saved choices; anything missing, damaged or of the wrong type is its default. */
export function loadPrefs(storage: PrefsStorage | null = deviceStorage()): MediaPrefs {
  let saved: unknown = null;
  try {
    saved = JSON.parse(storage?.getItem(PREFS_KEY) ?? "null");
  } catch {
    saved = null;
  }
  const own = saved && typeof saved === "object" && !Array.isArray(saved) ? (saved as Record<string, unknown>) : {};
  return {
    voiceEngine: typeof own.voiceEngine === "string" && own.voiceEngine ? own.voiceEngine : DEFAULT_PREFS.voiceEngine,
    readAloudRate:
      typeof own.readAloudRate === "number" && RATES.includes(own.readAloudRate)
        ? own.readAloudRate
        : DEFAULT_PREFS.readAloudRate,
    skipCodeBlocks: typeof own.skipCodeBlocks === "boolean" ? own.skipCodeBlocks : DEFAULT_PREFS.skipCodeBlocks,
  };
}

/** Saves a change and returns all choices as they now stand, also when the storage refuses the write. */
export function savePrefs(change: Partial<MediaPrefs>, storage: PrefsStorage | null = deviceStorage()): MediaPrefs {
  const next = { ...loadPrefs(storage), ...change };
  try {
    storage?.setItem(PREFS_KEY, JSON.stringify(next));
  } catch {
    // A full or forbidden storage keeps the choice for this page only.
  }
  cached = next;
  for (const listener of listeners) listener();
  return next;
}

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => void listeners.delete(listener);
};
const snapshot = () => (cached ??= loadPrefs());

/** The choices, re-rendered when one changes. */
export function useMediaPrefs() {
  return useSyncExternalStore(subscribe, snapshot, snapshot);
}
