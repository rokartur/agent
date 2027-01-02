import { expect, test } from "vitest";
import { fitBox, resizeBox, startBox } from "./floating-frame-box";

const host = { width: 800, height: 600 };

test("a preview starts in the upper right corner, or under the thread's details", () => {
  expect(startBox(host)).toEqual({ x: 468, y: 24, width: 320, height: 320 });
  expect(startBox(host, { right: 780, bottom: 200 })).toEqual({ x: 460, y: 224, width: 320, height: 320 });
  expect(startBox(host, { right: 780, bottom: 500 }).y).toBe(268);
});

test("a preview stays inside the chat, and shrinks when the chat is smaller", () => {
  expect(fitBox({ x: 900, y: -50, width: 320, height: 320 }, host)).toEqual({ x: 468, y: 24, width: 320, height: 320 });
  expect(fitBox({ x: 0, y: 0, width: 900, height: 900 }, host)).toEqual({ x: 12, y: 24, width: 776, height: 564 });
});

test("an edge moves alone, down to the smallest size and up to the chat's edge", () => {
  const start = { x: 100, y: 100, width: 320, height: 320 };
  expect(resizeBox(start, "west", { x: 30, y: 90 }, host)).toEqual({ x: 130, y: 100, width: 290, height: 320 });
  expect(resizeBox(start, "northwest", { x: 500, y: 500 }, host)).toEqual({ x: 180, y: 270, width: 240, height: 150 });
  expect(resizeBox(start, "southeast", { x: 900, y: 900 }, host)).toEqual({ x: 100, y: 100, width: 688, height: 488 });
});
