import { expect, test } from "vitest";
import { quoteBlocks, withComment } from "./composer-citations";

test("a comment is the paragraph under its quote", () => {
  const write = (draft: string, comment: string, replaces: boolean) =>
    withComment(draft, quoteBlocks(draft)[0]!, comment, replaces).text;
  expect(write("> a\n\n", "Why?", false)).toBe("> a\n\nWhy?");
  expect(write("> a\n\nOld", "New", true)).toBe("> a\n\nNew");
  expect(write("> a\n\nTyped before", "Why?", false)).toBe("> a\n\nWhy?\n\nTyped before");
  expect(write("> a\n\nOld\n\nRest", "New", true)).toBe("> a\n\nNew\n\nRest");
  expect(write("> a\n\n> b", "Why?", true)).toBe("> a\n\nWhy?\n\n> b");
  expect(write("> a\n\nOld\n\nRest", "", true)).toBe("> a\n\nRest");
  expect(write("> a\n\n", "One\n\n \nTwo\n", false)).toBe("> a\n\nOne\nTwo");
});
