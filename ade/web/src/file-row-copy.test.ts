import { expect, test } from "vitest";
import { copiedLines } from "./diff-large";
import { previewRows } from "./file-preview-scroll";
import { withPinned } from "./file-row-copy";
import { spanText } from "./file-row-text";

test("a span takes every row between its ends and cuts only the first and the last", () => {
  const line = (row: number) => `line ${row}`;
  expect(spanText({ from: { row: 1, column: 3 }, to: { row: 4, column: 2 } }, line)).toBe("e 1\nline 2\nline 3\nli");
  expect(spanText({ from: { row: 0, column: 0 }, to: { row: 1, column: Infinity } }, line)).toBe("line 0\nline 1");
});

test("the rows a selection ends in stay mounted, in order and once", () => {
  const range = { startIndex: 10, endIndex: 12, overscan: 0, count: 50 };
  expect(withPinned(range, [40, 2, 11, 60])).toEqual([2, 10, 11, 12, 40]);
  const { items, size } = previewRows(1_000_000, 29, 4_000_000, 290, [999_999, 3]);
  const rows = items.map(({ index }) => index);
  expect([rows[0], rows.at(-1)]).toEqual([3, 999_999]);
  expect(new Set(rows).size).toBe(rows.length);
  expect(items.at(-1)!.start + 29).toBeLessThanOrEqual(size);
});

test("a diff copies its lines as they are shown", () => {
  const rows = [
    { kind: "context", text: "a" },
    { kind: "remove", text: "b" },
    { kind: "remove", text: "c" },
    { kind: "add", text: "d" },
    { kind: "context", text: "e" },
    { kind: "remove", text: "f" },
    { kind: "add", text: "  f" },
  ] as Parameters<typeof copiedLines>[0];
  expect(copiedLines(rows, "unified", false)).toEqual(["a", "b", "c", "d", "e", "f", "  f"]);
  expect(copiedLines(rows, "unified", true)).toEqual(["a", "b", "c", "d", "e", "  f"]);
  expect(copiedLines(rows, "split", false)).toEqual(["a\ta", "b\td", "c", "e\te", "f\t  f"]);
});
