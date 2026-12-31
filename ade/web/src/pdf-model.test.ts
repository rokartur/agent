import { expect, test } from "vitest";
import { pdfSelection, validLink } from "./pdf-model";

test("a selection over pages copies the text of those between, with the line breaks the text layer lacks", () => {
  const pages = ["ab\ncd", "middle", "ef\ngh"];
  const all = { from: { row: 0, column: 0 }, to: { row: 2, column: Infinity } };
  expect(pdfSelection(pages, all)).toBe("ab\ncd\nmiddle\nef\ngh");
  expect(pdfSelection(pages, { from: { row: 0, column: 3 }, to: { row: 2, column: 3 } })).toBe("d\nmiddle\nef\ng");
});

test("a PDF link needs a literal external web destination, no user information or local paths", () => {
  expect(validLink("https://example.invalid/path#title")).toBe("https://example.invalid/path#title");
  for (const target of [
    undefined,
    "/path",
    "#fragment",
    "mailto:test@example.invalid",
    "file:///sample",
    "https://name@example.invalid/",
  ])
    expect(validLink(target)).toBeNull();
});
