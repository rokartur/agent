import { expect, test } from "vitest";
import { indexDelimited, parseDelimited } from "./file-preview-csv";

test("quoted fields keep their delimiters, quotes and line breaks", () => {
  const rows = parseDelimited('name,note\r\n"Smith, J","said ""hi""\nthen left"\nx,\n', ",");
  expect(rows.rows).toEqual([
    ["name", "note"],
    ["Smith, J", 'said "hi"\nthen left'],
    ["x", ""],
  ]);
  expect(rows.columns).toBe(2);
  expect(rows.truncated).toBe(false);
});

test("a TSV splits on tabs, and ragged rows count the widest", () => {
  const rows = parseDelimited("a\tb\n1\t2\t3\n", "\t");
  expect(rows.rows).toEqual([
    ["a", "b"],
    ["1", "2", "3"],
  ]);
  expect(rows.columns).toBe(3);
});

test("a huge table stops at the row and column limits and says so", () => {
  const text = Array.from({ length: 50 }, (_, i) => `${i},x`).join("\n");
  const rows = parseDelimited(text, ",", { maxRows: 10, maxColumns: 1 });
  expect(rows.rows).toHaveLength(10);
  expect(rows.rows[0]).toEqual(["0"]);
  expect(rows.truncated).toBe(true);
  expect(rows.columnsTruncated).toBe(true);
});

test("a quoted empty last line is a valid record even without a line break", () => {
  expect(parseDelimited('note\r\n""', ",").rows).toEqual([["note"], [""]]);
});

test("the worker indexes pages without splitting escaped quotes and multi-line cells", () => {
  const text = 'name,notes\r\n"A,B","one\r\nline"\r\nC,"say ""hi"""\rD,\n""';
  const table = indexDelimited(text, ",", 2);
  expect(table.count).toBe(5);
  expect(table.columns).toBe(2);
  expect(table.page(0)).toEqual([
    ["name", "notes"],
    ["A,B", "one\r\nline"],
  ]);
  expect(table.page(1)).toEqual([
    ["C", 'say "hi"'],
    ["D", ""],
  ]);
  expect(table.page(2)).toEqual([[""]]);
  expect(table.page(3)).toEqual([]);
  expect(table.text).toBe(text);
});

test("row and column limits remain explicit and a distant page is accessible directly", () => {
  const text = "a\tb\tc\n".repeat(1_000_000) + "last\tx\ty\n";
  const index = indexDelimited(text, "\t", 200);
  expect(index.count).toBe(1_000_001);
  expect(index.page(5_000)).toEqual([["last", "x", "y"]]);
  const short = indexDelimited(text, "\t", 200, { maxRows: 4, maxColumns: 2 });
  expect(short).toMatchObject({ count: 4, columns: 2, truncated: true, columnsTruncated: true });
  expect(short.page(0)).toEqual(Array(4).fill(["a", "b"]));
  expect(short.text).toBe(text);
});
