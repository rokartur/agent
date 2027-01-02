// The frames of everything that moves by a script: drawn only while something needs the next one. What waits for a
// time further off, as a look that is held for a second, sleeps under one timer that all share.

export type Mover = {
  /** Moves on by `ms` and says in how many it needs its next frame: 0 for the next one there is, Infinity for none. */
  step: (ms: number) => number;
  /** `ms` went by in which it slept. */
  pass: (ms: number) => void;
};

/** A wait up to this long is spent in frames: a timer is no more exact than that. */
const NAP = 50;

export function makeLoop() {
  const movers = new Map<Mover, { last: number; due: number; sleeps: boolean }>();
  let frame = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;

  const plan = () => {
    clearTimeout(timer);
    if (frame || !movers.size) return;
    const next = Math.min(...[...movers.values()].map(({ due }) => due)) - performance.now();
    if (next <= NAP) frame = requestAnimationFrame(draw);
    else timer = setTimeout(() => (frame = requestAnimationFrame(draw)), next);
  };
  const draw = (now: number) => {
    frame = 0;
    for (const [mover, at] of movers) {
      if (at.due > now) continue;
      const gone = Math.max(0, now - at.last);
      if (at.sleeps) mover.pass(gone);
      // A frame that came late does not throw what moves across the screen.
      const next = mover.step(at.sleeps ? 0 : Math.min(NAP, gone));
      if (next === Infinity) movers.delete(mover);
      else movers.set(mover, { last: now, due: next && now + next, sleeps: next > NAP });
    }
    plan();
  };

  return {
    /** Has it drawn from the next frame on. */
    wake: (mover: Mover) => {
      const now = performance.now();
      const at = movers.get(mover);
      if (at?.sleeps) mover.pass(now - at.last);
      movers.set(mover, { last: at && !at.sleeps ? at.last : now, due: 0, sleeps: false });
      plan();
    },
    drop: (mover: Mover) => {
      movers.delete(mover);
      if (movers.size) return;
      clearTimeout(timer);
      cancelAnimationFrame(frame);
      frame = 0;
    },
  };
}
