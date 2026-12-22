// Like sidebar commands, the palette routes a restart through a mounted view.
// Only the composer can show the server's private /reload confirmation.
const handlers = new Map<string, () => void>();

export function registerRestart(session: string, review: () => void) {
  handlers.set(session, review);
  return () => {
    if (handlers.get(session) === review) handlers.delete(session);
  };
}

export function restartFor(session: string | undefined) {
  return session ? handlers.get(session) : undefined;
}
