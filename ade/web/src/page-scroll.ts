import { ms, still } from "./motion";

/** A page of the thread by a key, as T3 Code's components/chat/pageScrollController.ts moves it: 150 ms a page, and on
 * while the key is held, up to twice as fast. Copyright (c) 2026 T3 Tools Inc. MIT license in
 * public/licenses/t3-code-MIT.txt. */
const PAGE_MS = 150;
const FASTER_MS = 400;
/** What of the last page stays in sight. */
const OVERLAP = 36;
/** The way to the end is seen for this many screens at most. */
const END_SCREENS = 2;

type View = { scrollTop: number; readonly scrollHeight: number; readonly clientHeight: number };
type Frames = { ask: (step: (now: number) => void) => number; drop: (frame: number) => void };

const drawn: Frames = { ask: (step) => requestAnimationFrame(step), drop: (frame) => cancelAnimationFrame(frame) };

export type ThreadScroll = ReturnType<typeof createThreadScroll>;

/** Moves the thread by itself, one way at a time. */
export function createThreadScroll(view: () => View | null, frames = drawn, jumps = still) {
  let frame = 0;
  let held: 1 | -1 | 0 = 0;
  let toEnd = false;

  const stop = () => {
    if (frame) frames.drop(frame);
    frame = 0;
    held = 0;
    toEnd = false;
  };
  /** Asks `step` at each frame how the motion goes on, until it says that it is over. */
  const run = (step: (elapsed: number, since: number) => boolean) => {
    let started = -1;
    let last = 0;
    const next = (now: number) => {
      if (started < 0) started = last = now;
      const goesOn = step(now - started, now - last);
      last = now;
      if (goesOn) frame = frames.ask(next);
      else stop();
    };
    frame = frames.ask(next);
  };

  return {
    /** At each keydown of the key, the repeated ones too. */
    page(direction: 1 | -1) {
      const element = view();
      if (!element || held === direction) return;
      stop();
      const page = Math.max(0, element.clientHeight - OVERLAP) * direction;
      if (jumps()) {
        element.scrollTop += page;
        return;
      }
      held = direction;
      let gone = 0;
      run((elapsed, since) => {
        if (elapsed < PAGE_MS || gone !== page) {
          // By steps, not to a place: the list moves the scroll position itself as it measures the rows above.
          const now = Math.round(page * inAndOut(Math.min(1, elapsed / PAGE_MS)));
          element.scrollTop += now - gone;
          gone = now;
          return elapsed < PAGE_MS || held !== 0;
        }
        const before = element.scrollTop;
        element.scrollTop += Math.round(heldSpeed(elapsed - PAGE_MS, page) * since);
        return held !== 0 && element.scrollTop !== before;
      });
    },
    /** The key is up: a page under way is finished, a run stops. */
    release() {
      held = 0;
    },
    /** To the end, which may move away meanwhile. What is far is passed over at once. */
    end() {
      const element = view()!;
      stop();
      if (jumps()) {
        element.scrollTop = element.scrollHeight;
        return;
      }
      toEnd = true;
      let way = 0;
      run((elapsed) => {
        const end = element.scrollHeight - element.clientHeight;
        // Known at the first frame only: the press may take away the room kept under the last rows.
        if (elapsed === 0) way = Math.min(end - element.scrollTop, END_SCREENS * element.clientHeight);
        const part = Math.min(1, elapsed / ms.considered);
        element.scrollTop = end - Math.round(way * (1 - part) ** 4);
        return part < 1 && way > 0;
      });
    },
    /** True when it was on its way to the end. */
    stop() {
      const was = toEnd;
      stop();
      return was;
    },
    goesToEnd: () => toEnd,
  };
}

/** Pixels a millisecond, `held` milliseconds after the first page. */
export const heldSpeed = (held: number, page: number) => (page * (1 + Math.min(1, held / FASTER_MS))) / PAGE_MS;

const inAndOut = (part: number) => (part < 0.5 ? 2 * part * part : 1 - 2 * (1 - part) ** 2);
