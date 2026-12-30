import { expect, test } from "vitest";
import { reviewAnchor, ReviewDrafts, type ReviewMessage } from "./file-comments";

const first = reviewAnchor("notes.md", 1, 2, "A\nB");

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
