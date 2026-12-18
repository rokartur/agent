type Listener = (files: File[]) => void;

const listeners = new Map<string, Set<Listener>>();

/** Delivers files (such as design mode element picks) to the mounted composer for `sessionId`. */
export function attachToComposer(sessionId: string, files: File[]) {
  const targets = listeners.get(sessionId);
  if (!targets || targets.size === 0) return false;
  for (const listener of targets) listener(files);
  return true;
}

/** Subscribes a composer to external file attachments for `sessionId`. */
export function onComposerAttach(sessionId: string, listener: Listener) {
  let set = listeners.get(sessionId);
  if (!set) {
    set = new Set();
    listeners.set(sessionId, set);
  }
  set.add(listener);
  return () => {
    set.delete(listener);
    if (set.size === 0) listeners.delete(sessionId);
  };
}
