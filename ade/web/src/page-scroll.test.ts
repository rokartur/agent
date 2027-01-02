import { expect, test } from "vitest";
import { createThreadScroll } from "./page-scroll";

/** A thread of `scrollHeight` in a view of 536: a page is 500. `frame` draws one, 10 ms after the last. */
function thread({ scrollTop = 0, scrollHeight = 100_000, jumps = false } = {}) {
  let top = scrollTop;
  let now = 0;
  let asked: ((now: number) => void) | undefined;
  const view = {
    clientHeight: 536,
    scrollHeight,
    get scrollTop() {
      return top;
    },
    set scrollTop(to: number) {
      top = Math.max(0, Math.min(to, this.scrollHeight - this.clientHeight));
    },
  };
  const scroll = createThreadScroll(
    () => view,
    { ask: (step) => ((asked = step), 1), drop: () => (asked = undefined) },
    () => jumps,
  );
  const draw = (frames: number) => {
    for (let i = 0; i < frames; i++) {
      const step = asked;
      asked = undefined;
      step?.((now += 10));
    }
    return asked !== undefined;
  };
  return { view, scroll, draw };
}

test("a page keeps 36 px of the last one, and a short press ends after it", () => {
  const { view, scroll, draw } = thread({ scrollTop: 5000 });
  scroll.page(1);
  scroll.release();
  expect(draw(8)).toBe(true);
  expect(view.scrollTop).toBeGreaterThan(5000);
  expect(view.scrollTop).toBeLessThan(5500);
  expect(draw(20)).toBe(false);
  expect(view.scrollTop).toBe(5500);
  scroll.page(-1);
  scroll.release();
  draw(20);
  expect(view.scrollTop).toBe(5000);
});

test("a held key goes on, faster, until it is up", () => {
  const { view, scroll, draw } = thread();
  scroll.page(1);
  draw(16);
  expect(view.scrollTop).toBe(500);
  // The system repeats the keydown while the key is held.
  scroll.page(1);
  draw(1);
  const slow = view.scrollTop;
  draw(1);
  const step = view.scrollTop - slow;
  draw(60);
  const fast = view.scrollTop;
  draw(1);
  expect(view.scrollTop - fast).toBeGreaterThan(step * 1.7);
  expect(view.scrollTop - fast).toBeLessThanOrEqual(Math.round((500 * 2 * 10) / 150));
  scroll.release();
  draw(1);
  const at = view.scrollTop;
  expect(draw(5)).toBe(false);
  expect(view.scrollTop).toBe(at);
});

test("a page goes on from where the list has moved the view", () => {
  const { view, scroll, draw } = thread({ scrollTop: 5000 });
  scroll.page(-1);
  scroll.release();
  draw(8);
  view.scrollTop += 200;
  draw(20);
  expect(view.scrollTop).toBe(4700);
});

test("the way to the end is two screens at most and follows an end that moves", () => {
  const { view, scroll, draw } = thread({ scrollTop: 100 });
  scroll.end();
  // The room under a held prompt goes with the press.
  view.scrollHeight -= 400;
  draw(1);
  expect(view.scrollTop).toBe(99_600 - 536 - 2 * 536);
  draw(5);
  expect(scroll.goesToEnd()).toBe(true);
  view.scrollHeight += 300;
  draw(30);
  expect(view.scrollTop).toBe(99_900 - 536);
  expect(scroll.goesToEnd()).toBe(false);
});

test("a stopped way to the end leaves the view where it is", () => {
  const { view, scroll, draw } = thread();
  scroll.end();
  draw(5);
  const at = view.scrollTop;
  expect(scroll.stop()).toBe(true);
  expect(draw(30)).toBe(false);
  expect(view.scrollTop).toBe(at);
  expect(scroll.stop()).toBe(false);
});

test("reduced motion is there at once", () => {
  const { view, scroll, draw } = thread({ jumps: true });
  scroll.page(1);
  expect(view.scrollTop).toBe(500);
  scroll.page(1);
  expect(view.scrollTop).toBe(1000);
  scroll.end();
  expect(view.scrollTop).toBe(100_000 - 536);
  expect(draw(1)).toBe(false);
});
