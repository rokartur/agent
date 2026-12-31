import { expect, test } from "vitest";
import { noticeShift, overlap } from "./browser-overlap";

const view = { width: 1400, height: 900 };
const page = { x: 900, y: 80, width: 500, height: 820 };

test("a menu hides the page it lies over, not one beside it", () => {
  expect(overlap({ x: 850, y: 100, width: 200, height: 300 }, page)).toBe(true);
  expect(overlap({ x: 100, y: 100, width: 800, height: 300 }, page)).toBe(false);
});

test("notices stand beside a page in their corner, unless it leaves them no room", () => {
  expect(noticeShift([page], view)).toBe(500);
  expect(noticeShift([{ ...page, height: 200 }], view)).toBe(0);
  expect(noticeShift([{ x: 0, y: 80, width: 1400, height: 820 }], view)).toBe(0);
});
