import { expect, test } from "vitest";
import { reviewAnchor, sourceReview, markdownReviews, ReviewDrafts, type ReviewMessage } from "./file-comments";

const first = reviewAnchor("notes.md", 1, 2, "A\nB");

test("review anchors include the first and last selected lines, excluding the next unselected line", () => {
  expect(sourceReview("notes.md", "A\nB\nC", 0, 4)).toEqual(first);
  expect(sourceReview("notes.md", "A\nB\nC", 4, 0)).toEqual(first);
  expect(sourceReview("notes.md", "A\nB\nC", 2, 2)).toEqual(reviewAnchor("notes.md", 2, 2, "B"));
  expect(sourceReview("notes.md", "A\nB\nC", 4, 5)).toEqual(reviewAnchor("notes.md", 3, 3, "C"));
});

test("Markdown review anchors preserve source lines through YAML, emphasis and blank lines inside fences", () => {
  const text =
    "---\r\ntitle: Page\r\n---\r\n# Heading\r\n\r\nOne *word*\r\nand two\r\n\r\n~~~text\r\nA\r\n\r\nB\r\n~~~\r\n";
  const anchors = markdownReviews("notes.md", text);
  expect(anchors.map(({ lines }) => lines)).toEqual([
    { start: 1, end: 3 },
    { start: 4, end: 4 },
    { start: 6, end: 7 },
    { start: 9, end: 13 },
  ]);
  expect(anchors[2]?.excerpt).toBe("One *word*\nand two");
  expect(anchors[3]?.excerpt).toBe("~~~text\nA\n\nB\n~~~");
});

test("concurrent drafts from detached views and late completions never erase newer comments", () => {
  const pending: ReviewMessage[] = [];
  const main = new ReviewDrafts((message) => pending.push(message));
  const other = new ReviewDrafts((message) => main.receive(message));
  const address = "one";
  const original = main.add(address, first, "Keep the line");
  while (pending.length) other.receive(pending.shift()!);
  const added = other.add(address, first, "Later");
  expect(main.read(address)).toEqual([original, added]);
  main.remove(address, [original]);
  while (pending.length) other.receive(pending.shift()!);
  expect(main.read(address)).toEqual([added]);
  expect(other.read(address)).toEqual([added]);
  expect(other.read("another session")).toEqual([]);
  const changed = { ...added, text: "Edited during send" };
  other.replace(address, [added], [changed]);
  main.remove(address, [added]);
  expect(main.read(address)).toEqual([changed]);
  main.remove(address, [changed]);
  expect(main.read(address)).toEqual([]);
});
