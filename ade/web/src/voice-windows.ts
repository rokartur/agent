// One recording at a time over the app's windows: each window has a page, and so a voice controller, of its own. The
// lock is held while a window records, and the web view frees it when that window closes.

export type RecordingTurn = ReturnType<typeof recordingTurn>;

export function recordingTurn(name: string) {
  const channel = new BroadcastChannel(name);
  const listeners = new Set<() => void>();
  let elsewhere = false;
  /** Counts the recordings other windows told of, so one that starts as the last ends is not missed. */
  let told = 0;
  let taking = Promise.resolve(false);
  let free = () => {};
  const set = (next: boolean) => {
    elsewhere = next;
    for (const listener of listeners) listener();
  };
  const follow = async () => {
    told++;
    if (elsewhere) return;
    set(true);
    for (let seen = 0; seen !== told;) {
      seen = told;
      // A shared hold is given once the recording window lets go.
      await navigator.locks.request(name, { mode: "shared" }, () => {});
    }
    set(false);
  };
  channel.onmessage = () => void follow();
  // A window that opens during a recording has not heard of it.
  void navigator.locks.query().then(({ held }) => {
    if (held?.some((lock) => lock.name === name && lock.mode === "exclusive")) void follow();
  });
  return {
    elsewhere: () => elsewhere,
    subscribe: (listener: () => void) => {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
    /** Resolves to false while another window records. */
    take: () =>
      (taking = new Promise<boolean>((answer, fail) => {
        navigator.locks
          .request(name, { ifAvailable: true }, (lock) => {
            answer(!!lock);
            if (!lock) return;
            channel.postMessage("recording");
            return new Promise<void>((done) => (free = done));
          })
          .catch(fail);
      })),
    /** Runs `run` once the turn that was asked for is this window's; without it the recording is another window's. */
    whenTaken: async (run: () => Promise<void>) => {
      if (await taking) await run();
    },
    release: () =>
      void taking.then(
        () => free(),
        () => {},
      ),
    close: () => channel.close(),
  };
}
