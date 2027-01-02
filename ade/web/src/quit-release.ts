/** Silent for this long, a held key counts as let go: macOS sends no keyup for a letter while Command is down. */
const QUIET_MS = 600;

/**
 * Follows the held quit key, after T3 Code's QuitHold.ts. `gone` resolves once it is let go, so none of its repeats
 * reaches the app that comes to the front next.
 */
export function followHeldKey() {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let resolve: (() => void) | undefined;
  let last = 0;
  let cadence = 0;
  const release = () => {
    clearTimeout(timer);
    resolve?.();
    resolve = undefined;
  };
  const listen = () => {
    clearTimeout(timer);
    // A slow key repeat may be longer than the quiet time.
    if (resolve) timer = setTimeout(release, Math.max(QUIET_MS, cadence * 2));
  };
  return {
    press() {
      last = performance.now();
      cadence = 0;
    },
    repeat() {
      const now = performance.now();
      cadence = now - last;
      last = now;
      listen();
    },
    release,
    gone: () =>
      new Promise<void>((done) => {
        resolve = done;
        listen();
      }),
  };
}
