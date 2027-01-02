import { expect, test } from "vitest";
import { newestOf } from "./transcript-motion";

const rows = (...ids: number[]) => ids.map((id) => ({ id }));

test("the newest row is the greatest id, wherever it stands", () => {
  expect(newestOf(rows(3, 9, 7), 0)).toBe(9);
});

test("a row the replay is yet to bring is not new", () => {
  expect(newestOf(rows(1, 2), 40)).toBe(39);
  expect(newestOf([], Number.POSITIVE_INFINITY)).toBe(Number.POSITIVE_INFINITY);
});
