import { expect, test } from "vitest";
import { linesBefore } from "./diff-large-model";

test("the bar over a hunk counts the lines between it and the one before", () => {
  const hunk = (newStart: number, newLines: number) => ({ newStart, newLines }) as Parameters<typeof linesBefore>[0][0];
  const hunks = [hunk(5, 3), hunk(20, 2), hunk(22, 1)];
  expect(hunks.map((_, at) => linesBefore(hunks, at))).toEqual([4, 12, 0]);
});
