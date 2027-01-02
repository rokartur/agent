import { expect, test } from "vitest";
import { selectCode } from "./transcript-markdown";

test("a double click takes the whole snippet, past the spaces and dots a word ends at", () => {
  const taken: unknown[] = [];
  const code = { ownerDocument: { getSelection: () => ({ selectAllChildren: (node: unknown) => taken.push(node) }) } };
  selectCode({ currentTarget: code } as never);
  expect(taken).toEqual([code]);
});
