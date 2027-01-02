import { expect, test } from "vitest";
import { glyphIcon, monogramIcon, parseProjectIcon } from "./project-icon";

test("a stored icon reads back as it was picked", () => {
  expect(parseProjectIcon(glyphIcon("rocket", "teal"))).toEqual({ kind: "glyph", name: "rocket", color: "teal" });
  expect(parseProjectIcon(monogramIcon("ab", "red"))).toEqual({ kind: "monogram", text: "AB", color: "red" });
  expect(parseProjectIcon("🦀")).toEqual({ kind: "emoji", emoji: "🦀" });
  expect(parseProjectIcon("data:image/png;base64,AA==")).toEqual({ kind: "image", src: "data:image/png;base64,AA==" });
});

test("icons saved before colors keep working", () => {
  expect(parseProjectIcon("iconly:folder")).toEqual({ kind: "glyph", name: "folder", color: null });
  expect(parseProjectIcon("iconly:pencil")).toMatchObject({ kind: "glyph", name: "pencil" });
});

test("an icon this build does not know falls back to the project's own monogram", () => {
  expect(parseProjectIcon("iconly:no-such-glyph")).toBeNull();
  expect(parseProjectIcon("monogram:ABC:red")).toBeNull();
  expect(parseProjectIcon("monogram:AB:beige")).toBeNull();
  expect(parseProjectIcon(null)).toBeNull();
});

test("only one or two letters or digits make a monogram", () => {
  expect(monogramIcon(" x1 ", "blue")).toBe("monogram:X1:blue");
  expect(monogramIcon("", "blue")).toBeNull();
  expect(monogramIcon("abc", "blue")).toBeNull();
  expect(monogramIcon("a:", "blue")).toBeNull();
});
