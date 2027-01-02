import { expect, test } from "vitest";
import { changedLines } from "./changed-lines";

test.each([
  ["a\nb\nc\nd\n", "a\nB\nc\nD\n", 2, 2],
  ["", "one\ntwo\n", 2, 0],
  ["same\n", "same\n", 0, 0],
  ["a\nb\nc\n", "c\n", 0, 2],
  ["x\nx\n", "x\nx\nx\n", 1, 0],
])("%j to %j adds %i and removes %i", (old, next, additions, deletions) => {
  expect(changedLines(old, next)).toEqual({ additions, deletions });
});
