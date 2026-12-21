import { subscribe, type SessionRecord, type Update } from "./ipc";

type Listener = (records: SessionRecord[]) => void;

const listeners = new Map<string, Set<Listener>>();
const everyListeners = new Set<Listener>();
let subscribed: Promise<unknown> | null = null;

/** Complete the channel registration before reading a snapshot so a concurrent turn cannot fall in a gap. */
export function connected() {
  subscribed ??= subscribe(dispatch).catch((error: unknown) => {
    subscribed = null;
    throw error;
  });
  return subscribed;
}

/** Calls `listener` with each batch of session `id`'s new records; returns the call that stops it. */
export function onRecords(id: string, listener: Listener) {
  void connected().catch((error: unknown) => console.error("Session updates unavailable", error));
  const own = listeners.get(id) ?? new Set();
  own.add(listener);
  listeners.set(id, own);
  return () => {
    own.delete(listener);
    if (!own.size) listeners.delete(id);
  };
}

/** Calls `listener` with each batch of any session's new records; returns the call that stops it. */
export function onEveryRecord(listener: Listener) {
  void connected().catch((error: unknown) => console.error("Session updates unavailable", error));
  everyListeners.add(listener);
  return () => void everyListeners.delete(listener);
}

function dispatch(updates: Update[]) {
  for (const listener of everyListeners) listener(updates.map((update) => update.record));
  const bySession = new Map<string, SessionRecord[]>();
  for (const { session, record } of updates) {
    const records = bySession.get(session) ?? [];
    records.push(record);
    bySession.set(session, records);
  }
  for (const [session, records] of bySession) {
    for (const listener of listeners.get(session) ?? []) listener(records);
  }
}
