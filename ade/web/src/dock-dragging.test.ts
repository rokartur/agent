import { afterEach, expect, test, vi } from "vitest";
import { followPress } from "./dock-dragging";

afterEach(() => vi.unstubAllGlobals());

function press() {
  const window = new EventTarget();
  vi.stubGlobal("addEventListener", window.addEventListener.bind(window));
  const moved = vi.fn();
  const ended = vi.fn();
  followPress(moved, ended);
  return { moved, ended, send: (type: string) => window.dispatchEvent(new Event(type)) };
}

test("a release ends the press once", () => {
  const { moved, ended, send } = press();
  for (const type of ["pointermove", "pointerup", "pointermove", "pointerup", "blur"]) send(type);
  expect(moved).toHaveBeenCalledOnce();
  expect(ended.mock.calls).toEqual([[true]]);
});

test.each(["blur", "pointercancel"])("%s cancels the press, and a later release does nothing", (type) => {
  const { moved, ended, send } = press();
  for (const event of [type, "pointermove", "pointerup"]) send(event);
  expect(moved).not.toHaveBeenCalled();
  expect(ended.mock.calls).toEqual([[false]]);
});
