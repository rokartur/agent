import { expect, test } from "vitest";
import { LineIndex } from "./file-preview-lines";

const bytes = (text: string) => new TextEncoder().encode(text);

test("line starts are found across chunk boundaries, CRLF counted once", () => {
  const index = new LineIndex();
  index.push(bytes("one\r"));
  index.push(bytes("\ntwo\nthr"));
  index.push(bytes("ee"));
  index.finish();
  expect(index.count).toBe(3);
  expect(index.range(0)).toEqual([0, 3]);
  expect(index.range(1)).toEqual([5, 8]);
  expect(index.range(2)).toEqual([9, 14]);
});

test("a trailing line break does not add an empty last line", () => {
  const index = new LineIndex();
  index.push(bytes("a\nb\n"));
  index.finish();
  expect(index.count).toBe(2);
});

test("an empty file has one empty line", () => {
  const index = new LineIndex();
  index.finish();
  expect(index.count).toBe(1);
  expect(index.range(0)).toEqual([0, 0]);
});

test("lines past the limit are dropped and reported", () => {
  const index = new LineIndex(3);
  index.push(bytes("1\n2\n3\n4\n5\n"));
  index.finish();
  expect(index.count).toBe(3);
  expect(index.truncated).toBe(true);
});

test.each(["\n", "\r", "\r\n"])("an exact line limit ending with %j is complete until more data arrives", (eol) => {
  const index = new LineIndex(2);
  for (const byte of bytes("a" + eol + "b" + eol)) index.push(Uint8Array.of(byte));
  index.finish();
  expect(index.count).toBe(2);
  expect(index.truncated).toBe(false);
  expect(index.range(1)).toEqual([1 + eol.length, 2 + eol.length]);
  const longer = new LineIndex(2);
  longer.push(bytes("a" + eol + "b" + eol));
  longer.push(bytes("c"));
  longer.finish();
  expect(longer.count).toBe(2);
  expect(longer.truncated).toBe(true);
});
