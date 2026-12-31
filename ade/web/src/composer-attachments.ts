// The way files reach a session's composer from outside it: a capture dialog, the review, the files tab. The composer
// of the session listens; files sent before it mounts wait for it.

type Listener = (files: File[], folders: string[]) => void;

/** T3 Code's limit of files in one message: more than that never fits, so more than that does not wait either. */
const WAITING_LIMIT = 100;

const listeners = new Map<string, Listener[]>();
const waiting = new Map<string, File[]>();

/**
 * Adds `files` to the draft of session `sessionId`, now or when its composer mounts. The paths of `folders` are only
 * written into the message, so they need a composer that is mounted.
 */
export function attachToComposer(sessionId: string, files: File[], folders: string[] = []) {
  if (!files.length && !folders.length) return;
  // A session shown twice has two composers on one draft: the one mounted last takes the files.
  const listener = listeners.get(sessionId)?.at(-1);
  if (listener) return listener(files, folders);
  if (files.length) waiting.set(sessionId, [...(waiting.get(sessionId) ?? []), ...files].slice(-WAITING_LIMIT));
}

/** Listens for files sent to session `sessionId`; the result stops listening. */
export function onComposerAttach(sessionId: string, listener: Listener) {
  listeners.set(sessionId, [...(listeners.get(sessionId) ?? []), listener]);
  const early = waiting.get(sessionId);
  if (early) {
    waiting.delete(sessionId);
    listener(early, []);
  }
  return () => {
    const rest = (listeners.get(sessionId) ?? []).filter((other) => other !== listener);
    if (rest.length) listeners.set(sessionId, rest);
    else listeners.delete(sessionId);
  };
}
