import { expect, test, vi } from "vitest";
import { findCount, occurrences, paintMatches, stepMatch } from "./file-preview-find";

test("matching ignores case and treats any run of whitespace in the query as whitespace", () => {
  expect(occurrences("Alpha beta ALPHA", "alpha")).toEqual([
    [0, 5],
    [11, 16],
  ]);
  expect(occurrences("one  two\nthree", "one two")).toEqual([[0, 8]]);
  expect(occurrences("aaaa", "aa")).toEqual([
    [0, 2],
    [2, 4],
  ]);
  expect(occurrences("x", "")).toEqual([]);
  expect(occurrences("a.b", ".")).toEqual([[1, 2]]);
});

test("stepping wraps around both ends", () => {
  expect(stepMatch(null, 1, 3)).toBe(0);
  expect(stepMatch(2, 1, 3)).toBe(0);
  expect(stepMatch(0, -1, 3)).toBe(2);
  expect(stepMatch(null, -1, 3)).toBe(2);
  expect(stepMatch(1, 1, 0)).toBeNull();
});

test("the count reads like T3's find field", () => {
  expect(findCount("", 0, null)).toBe("");
  expect(findCount("x", 0, null)).toBe("No results");
  expect(findCount("x", 4, 1)).toBe("2 of 4");
  expect(findCount("x", 4, null)).toBe("4 results");
});

test("repainting a virtual match leaves scrolling to the row index while static documents reveal a match", () => {
  const scrollIntoView = vi.fn();
  const range = { startContainer: { parentElement: { scrollIntoView } } } as unknown as Range;
  paintMatches([range], 0, { reveal: false });
  paintMatches([range], 0, { reveal: false });
  expect(scrollIntoView).not.toHaveBeenCalled();
  paintMatches([range], 0);
  expect(scrollIntoView).toHaveBeenCalledExactlyOnceWith({ block: "center", inline: "nearest" });
});
