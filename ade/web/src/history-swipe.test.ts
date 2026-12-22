import { afterEach, expect, it, vi } from "vitest";
import { bindHistorySwipe } from "./history-swipe";

const phases = vi.hoisted(() => new Map<string, (event: { payload: boolean }) => void>());
vi.mock("@tauri-apps/api/event", () => ({
  listen: async (name: string, handler: (event: { payload: boolean }) => void) => {
    phases.set(name, handler);
    return () => phases.delete(name);
  },
}));

afterEach(() => {
  vi.unstubAllGlobals();
  vi.useRealTimers();
  phases.clear();
});

function app() {
  vi.useFakeTimers();
  const target = new EventTarget();
  vi.stubGlobal("window", Object.assign(target, { setTimeout }));
  vi.stubGlobal("document", {
    querySelector: (selector: string) =>
      selector === ".window-content" ? { getBoundingClientRect: () => ({}) } : null,
  });
  vi.stubGlobal("WheelEvent", { DOM_DELTA_PIXEL: 0 });
  vi.stubGlobal("Element", class {});
  const back = vi.fn(),
    forward = vi.fn();
  const dispose = bindHistorySwipe((direction) => (direction === "back" ? back : forward), vi.fn());
  const wheel = (deltaX: number, deltaY = 0) =>
    target.dispatchEvent(Object.assign(new Event("wheel"), { deltaX, deltaY, deltaMode: 0 }));
  const begin = () => phases.get("trackpad-scroll-begin")!({ payload: false });
  const end = (cancelled = false) => phases.get("trackpad-scroll-end")!({ payload: cancelled });
  return { wheel, begin, end, back, forward, dispose };
}

it("waits for physical release even after a pause, fences inertia and lets a fresh gesture reverse direction", async () => {
  const { wheel, begin, end, back, forward, dispose } = app();
  begin();
  wheel(-140);
  vi.advanceTimersByTime(900);
  expect(back).not.toHaveBeenCalled();
  end();
  wheel(-170);
  end();
  expect(back).toHaveBeenCalledTimes(1);
  begin();
  wheel(120);
  end();
  expect(forward).toHaveBeenCalledTimes(1);
  dispose();
  await Promise.resolve();
  expect(phases.size).toBe(0);
});

it("respects cancellation, a late begin, and a change of dominant axis", () => {
  const { wheel, begin, end, back, dispose } = app();
  wheel(-160);
  begin();
  end(true);
  begin();
  wheel(-145);
  wheel(-12, 100);
  end();
  expect(back).not.toHaveBeenCalled();
  begin();
  wheel(-120);
  end();
  expect(back).toHaveBeenCalledTimes(1);
  dispose();
});

it("does not count the momentum tail toward the threshold", () => {
  const { wheel, begin, end, back, dispose } = app();
  begin();
  wheel(-88);
  for (const delta of [10, 9, 8, 7, 6, 5]) wheel(-delta);
  end();
  expect(back).toHaveBeenCalledTimes(1);
  begin();
  wheel(-85);
  for (const delta of [10, 9, 8, 7, 6, 5]) wheel(-delta);
  end();
  expect(back).toHaveBeenCalledTimes(1);
  dispose();
});
