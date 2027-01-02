import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { followHeldKey } from "./quit-release";

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

function follow() {
  const key = followHeldKey();
  const gone = vi.fn();
  key.press();
  return { key, gone, wait: () => void key.gone().then(gone) };
}

test("a key that still repeats is not let go until it falls silent", async () => {
  const { key, gone, wait } = follow();
  await vi.advanceTimersByTimeAsync(1200);
  wait();
  for (let count = 0; count < 20; count += 1) {
    key.repeat();
    await vi.advanceTimersByTimeAsync(100);
  }
  expect(gone).not.toHaveBeenCalled();
  await vi.advanceTimersByTimeAsync(600);
  expect(gone).toHaveBeenCalledOnce();
});

test("a slow repeat keeps the key held", async () => {
  const { key, gone, wait } = follow();
  wait();
  for (let count = 0; count < 3; count += 1) {
    await vi.advanceTimersByTimeAsync(count === 0 ? 500 : 900);
    key.repeat();
  }
  await vi.advanceTimersByTimeAsync(900);
  expect(gone).not.toHaveBeenCalled();
});

test("its keyup ends the wait at once", async () => {
  const { key, gone, wait } = follow();
  wait();
  key.release();
  await vi.advanceTimersByTimeAsync(0);
  expect(gone).toHaveBeenCalledOnce();
});
