import { normalizeFile } from "@rokartur/ui/diff-review";
import { expect, it } from "vitest";
import {
  fits,
  hiddenLines,
  linesAfter,
  reveal,
  textLines,
  widenPatch,
  type Context,
  type Reveal,
} from "./diff-context";

const before = Array.from({ length: 400 }, (_, index) => `line ${index + 1}`);
const after = before.slice();
after.splice(299, 1, "changed 300");
after.splice(19, 1, "changed 20", "added 21");
const patch = [
  "@@ -17,7 +17,8 @@ first",
  " line 17\n line 18\n line 19\n-line 20\n+changed 20\n+added 21\n line 21\n line 22\n line 23",
  "@@ -297,7 +298,7 @@ second",
  " line 297\n line 298\n line 299\n-line 300\n+changed 300\n line 301\n line 302\n line 303",
  "",
].join("\n");
const file = (patch: string) => normalizeFile({ path: "a.txt", patch });
const start: Context = { lines: after, gaps: new Map() };
const press = (context: Context, index: number, how: Reveal) =>
  reveal(context, file(widenPatch(patch, context)).hunks, index, how);

it("counts the lines of every gap", () => {
  const { hunks } = file(patch);
  expect([0, 1, 2].map((index) => hiddenLines(hunks, index, after.length))).toEqual([16, 273, 97]);
});

it("offers what may follow the last change before the file was read", () => {
  expect(linesAfter(file(patch), undefined)).toBeUndefined();
  expect(linesAfter(file(patch), after.length)).toBe(97);
  const atEnd = patch.replace(" line 302\n line 303\n", "");
  expect(linesAfter(file(atEnd), undefined)).toBe(0);
});

it("reveals a hundred lines at each end of a gap with the numbers of both sides", () => {
  const { hunks } = file(widenPatch(patch, press(press(start, 1, "down"), 1, "up")));
  expect(hiddenLines(hunks, 1, after.length)).toBe(73);
  expect(hunks[0]!.rows.at(-1)).toEqual({ kind: "context", text: "line 123", old: 123, new: 124 });
  expect(hunks[1]!.rows[0]).toEqual({ kind: "context", text: "line 197", old: 197, new: 198 });
  expect(fits(hunks, after)).toBe(true);
});

it("leaves no gap once all of it is shown", () => {
  let context = press(start, 0, "up");
  context = press(context, 1, "all");
  context = press(context, 2, "down");
  const { hunks } = file(widenPatch(patch, context));
  expect([0, 1, 2].map((index) => hiddenLines(hunks, index, after.length))).toEqual([0, 0, 0]);
  expect(hunks.flatMap(({ rows }) => rows.filter((row) => row.new !== undefined).map((row) => row.text))).toEqual(
    after,
  );
  expect(hunks.flatMap(({ rows }) => rows.filter((row) => row.old !== undefined).map((row) => row.text))).toEqual(
    before,
  );
});

it("sees a file that is no longer the one of the diff", () => {
  const { hunks } = file(patch);
  expect(fits(hunks, textLines(after.join("\r\n") + "\r\n"))).toBe(true);
  expect(fits(hunks, ["new first line", ...after])).toBe(false);
});
