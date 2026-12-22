// How this device shows the bots' panel: folded groups and filters. The bots, their
// work and the sessions are Rust's, so nothing here can lose them.
import { useSyncExternalStore } from "react";
import { ALL_WORK, NO_FILTER, type PanelFilter, type WorkFilter } from "./bots-model";

export type BotPrefs = {
  collapsed: string[];
  filter: PanelFilter;
  work: WorkFilter;
  /** The zone the calendar shows; empty for this computer's. */
  zone: string;
};

const KEY = "ade.bots.panel.v1";
const DEFAULTS: BotPrefs = { collapsed: [], filter: NO_FILTER, work: ALL_WORK, zone: "" };

export function parseBotPrefs(text: string | null): BotPrefs {
  try {
    const stored = JSON.parse(text ?? "null") as Partial<BotPrefs> | null;
    if (!stored || typeof stored !== "object") return DEFAULTS;
    return {
      collapsed: Array.isArray(stored.collapsed) ? stored.collapsed.filter((name) => typeof name === "string") : [],
      filter: { ...NO_FILTER, ...stored.filter },
      work: { ...ALL_WORK, ...stored.work },
      zone: typeof stored.zone === "string" ? stored.zone : "",
    };
  } catch {
    return DEFAULTS;
  }
}

const listeners = new Set<() => void>();
let current: BotPrefs | undefined;

const read = () => (current ??= parseBotPrefs(typeof localStorage === "undefined" ? null : localStorage.getItem(KEY)));

export function setBotPrefs(patch: Partial<BotPrefs>) {
  current = { ...read(), ...patch };
  try {
    localStorage.setItem(KEY, JSON.stringify(current));
  } catch {
    // Kept for this window only.
  }
  for (const listener of listeners) listener();
}

export function useBotPrefs(): BotPrefs {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
    read,
    () => DEFAULTS,
  );
}
