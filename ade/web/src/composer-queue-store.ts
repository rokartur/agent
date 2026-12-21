// The window's queues, one per session, kept outside the composer: a session's thread unmounts when another session
// is opened, and the messages that wait for its agent must still be there when it is shown again. They go on being
// sent only while the session is shown, and none of this outlives the window.
import { useSyncExternalStore } from "react";
import { emptyQueue, queueReducer, type QueueAction, type QueueState } from "./composer-queue";

const queues = new Map<string, QueueState<unknown>>();
const listeners = new Set<() => void>();
const EMPTY: QueueState<unknown> = Object.freeze({ entries: [], paused: false, editing: null }) as QueueState<unknown>;

/** The queue of session `id`. The same object until the queue changes, as a store's snapshot must be. */
export function queueOf<F>(id: string): QueueState<F> {
  return (queues.get(id) ?? EMPTY) as QueueState<F>;
}

export function dispatchQueue<F>(id: string, action: QueueAction<F>) {
  const before = queues.get(id) ?? emptyQueue<unknown>();
  const after = queueReducer(before as QueueState<F>, action) as QueueState<unknown>;
  if (after === before) return;
  // A queue with nothing in it and nothing held is no queue: the map keeps only sessions with messages waiting.
  if (!after.entries.length && !after.editing) queues.delete(id);
  else queues.set(id, after);
  for (const listener of listeners) listener();
}

export function subscribeQueues(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** Every session with messages waiting, for a caller that must not lose them, such as a detach. */
export function queuedSessions() {
  return [...queues].flatMap(([id, state]) => (state.entries.length ? [id] : []));
}

let serial = 0;
/** An id for a new entry, unique in the window. */
export function nextQueueId() {
  serial += 1;
  return `queued-${serial}`;
}

export function useQueue<F>(id: string) {
  const state = useSyncExternalStore(
    subscribeQueues,
    () => queueOf<F>(id),
    () => EMPTY as QueueState<F>,
  );
  return [state, (action: QueueAction<F>) => dispatchQueue(id, action)] as const;
}
