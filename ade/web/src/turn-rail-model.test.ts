import { expect, test } from "vitest";
import type { Row } from "./thread";
import { lastReply, markCount, markOf, turnUnder } from "./turn-rail-model";

test("turns share strips once the rail is too short for one each", () => {
  expect(markCount(10, 0)).toBe(10);
  expect(markCount(10, 72)).toBe(10);
  expect(markCount(100, 64)).toBe(13);
  expect(markCount(100, 1)).toBe(2);
  expect([0, 1, 50, 99].map((ix) => markOf(ix, 100, 13))).toEqual([0, 0, 6, 12]);
  expect(markOf(4, 5, 5)).toBe(4);
});

test("the pointer finds the nearest turn, also past the ends of the rail", () => {
  expect([-5, 0, 24, 26, 90, 200].map((y) => turnUnder(y, 100, 3))).toEqual([0, 0, 0, 1, 2, 2]);
});

test("a turn is previewed with its last reply that has words", () => {
  const text = (id: number, text: string) => ({ id, kind: "text", text }) as Row;
  const rows = [text(0, "prompt"), text(1, "first"), text(2, "last"), text(3, " \n"), text(4, "next turn")];
  expect(lastReply(rows, 0, 4)).toBe("last");
  expect(lastReply(rows, 3, 4)).toBe("");
});
