import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { makeLoop, type Mover } from "./bots-loop";

let frames = 0;
beforeEach(() => {
  frames = 0;
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "performance"] });
  // 60 a second, on the clock the page has.
  vi.stubGlobal("requestAnimationFrame", (run: (now: number) => void) => {
    frames++;
    return setTimeout(() => run(performance.now()), 16) as unknown as number;
  });
  vi.stubGlobal("cancelAnimationFrame", (id: number) => clearTimeout(id));
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

/** Answers each step with the next of `waits`, then is done. */
function mover(...waits: number[]) {
  const steps: number[] = [];
  const passed: number[] = [];
  const made: Mover = {
    step: (ms) => {
      steps.push(ms);
      return waits.shift() ?? Infinity;
    },
    pass: (ms) => passed.push(ms),
  };
  return { made, steps, passed };
}

test("frames are asked for while something moves, and none after", () => {
  const one = mover(0, 0, 0);
  makeLoop().wake(one.made);
  vi.advanceTimersByTime(1000);
  expect(one.steps).toEqual([16, 16, 16, 16]);
  expect(frames).toBe(4);
});

test("a wait for a later time is slept through and told as passed", () => {
  const one = mover(1400, 0);
  makeLoop().wake(one.made);
  vi.advanceTimersByTime(1300);
  expect(frames).toBe(1);
  vi.advanceTimersByTime(1000);
  expect(one.passed).toEqual([1416]);
  expect(one.steps).toEqual([16, 0, 16]);
  expect(frames).toBe(3);
});

test("a short wait skips frames without a timer", () => {
  const one = mover(30, 30);
  makeLoop().wake(one.made);
  vi.advanceTimersByTime(1000);
  expect(one.steps).toEqual([16, 32, 32]);
  expect(one.passed).toEqual([]);
});

test("waking a sleeper tells it how long it slept, and it goes on at once", () => {
  const one = mover(1400);
  const loop = makeLoop();
  loop.wake(one.made);
  vi.advanceTimersByTime(500);
  loop.wake(one.made);
  expect(one.passed).toEqual([484]);
  vi.advanceTimersByTime(2000);
  expect(one.steps).toEqual([16, 16]);
});

test("one that moves does not have the others drawn with it", () => {
  const busy = mover(...Array.from({ length: 20 }, () => 0));
  const slow = mover(500);
  const loop = makeLoop();
  loop.wake(busy.made);
  loop.wake(slow.made);
  vi.advanceTimersByTime(300);
  expect(busy.steps.length).toBeGreaterThan(15);
  expect(slow.steps.length).toBe(1);
});

test("the last one that is dropped takes the frame and the timer with it", () => {
  const one = mover(1400, 0, 0);
  const loop = makeLoop();
  loop.wake(one.made);
  vi.advanceTimersByTime(100);
  loop.drop(one.made);
  vi.advanceTimersByTime(3000);
  expect(one.steps).toEqual([16]);
  expect(vi.getTimerCount()).toBe(0);
});
