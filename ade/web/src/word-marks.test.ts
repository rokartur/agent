import { expect, test } from "vitest";
import { wordMarks } from "./word-marks";

type Line = [string, string];
const marked = (lines: Line[]) =>
  Object.fromEntries(
    [...wordMarks(lines)].map(([ix, marks]) => [ix, marks.map(([start, end]) => lines[ix]![1].slice(start, end))]),
  );

test("the changed word of a pair of lines is marked in both", () => {
  expect(
    marked([
      [" ", "// limits"],
      ["-", "const limit = 4000;"],
      ["+", "const limit = 4100;"],
    ]),
  ).toEqual({ 1: ["4000"], 2: ["4100"] });
});

test("words beside each other are one mark, and an added word marks only its line", () => {
  expect(
    marked([
      ["-", "the quick brown fox jumps over"],
      ["+", "the slow red fox jumps over it"],
    ]),
  ).toEqual({ 0: ["quick brown"], 1: ["slow red", " it"] });
});

test("lines pair in order within one change, and lines that share little have no marks", () => {
  expect(
    marked([
      ["-", "app.listen(3000)"],
      ["-", "return cache.get(key)"],
      ["+", "app.listen(4000)"],
      ["+", "for (const user of users) greet(user)"],
      [" ", "}"],
      ["+", "app.listen(5000)"],
    ]),
  ).toEqual({ 0: ["3000"], 2: ["4000"] });
});

test("a line pairs with the likest one when others were added before it", () => {
  expect(
    marked([
      ["-", "const port = Number(process.env.PORT ?? 4000);"],
      ["+", "const take = createRateLimiter({ limit: 100, windowMs: 60_000 });"],
      ["+", ""],
      ["+", "const port = Number(process.env.PORT ?? 4100);"],
    ]),
  ).toEqual({ 0: ["4000"], 3: ["4100"] });
});

test("a long line is compared by what is not the same at its ends", () => {
  const long = "a b ".repeat(2000);
  expect(
    marked([
      ["-", `${long}one ${long}`],
      ["+", `${long}two ${long}`],
      [" ", ""],
      ["-", long],
      ["+", "c d ".repeat(2000)],
    ]),
  ).toEqual({ 0: ["one"], 1: ["two"] });
});
