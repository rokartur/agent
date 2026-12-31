import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { pageStill } from "./browser-still";

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["setTimeout"] });
  vi.stubGlobal("requestAnimationFrame", (run: () => void) => queueMicrotask(run));
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

test("the page waits for its picture", async () => {
  const show = vi.fn();
  await pageStill(show, async () => "blob:page").take("tab");
  expect(show.mock.calls).toEqual([[null], ["blob:page"]]);
});

test("a slow picture holds the page for a moment only, and shows when it comes", async () => {
  const show = vi.fn();
  const picture = Promise.withResolvers<string>();
  const taken = pageStill(show, () => picture.promise).take("tab");
  await vi.advanceTimersByTimeAsync(100);
  await taken;
  expect(show.mock.calls).toEqual([[null]]);
  picture.resolve("blob:late");
  await vi.advanceTimersByTimeAsync(0);
  expect(show).toHaveBeenLastCalledWith("blob:late");
});

test("a picture that comes after the page is back is freed unseen", async () => {
  const revoke = vi.spyOn(URL, "revokeObjectURL").mockReturnValue();
  const show = vi.fn();
  const picture = Promise.withResolvers<string>();
  const still = pageStill(show, () => picture.promise);
  const taken = still.take("tab");
  still.drop();
  picture.resolve("blob:old");
  await taken;
  expect(show).not.toHaveBeenCalledWith("blob:old");
  expect(revoke).toHaveBeenCalledExactlyOnceWith("blob:old");
});
