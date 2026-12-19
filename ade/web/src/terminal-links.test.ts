import { expect, test } from "vitest";
import { linksIn, linksInBuffer } from "./terminal-links";

test("a line's links are its URLs and paths, without :line:col and punctuation", () => {
  const line = "see https://example.com/a?b=1, then src/main.rs:12:5 and (docs/x.md).";
  expect(linksIn(line).map(({ url }) => url)).toEqual(["https://example.com/a?b=1", "src/main.rs", "docs/x.md"]);
  const [url] = linksIn(line);
  expect(line.slice(url!.start, url!.end)).toBe("https://example.com/a?b=1");
  expect(linksIn("no links here")).toEqual([]);
});

test("a terminal path occupies its screen columns after wide and combining glyphs", () => {
  const chars = ["界", "", "e\u0301", " ", "界", "", ".", "c"];
  const links = linksInBuffer({
    length: chars.length,
    getCell(x) {
      const glyph = chars[x]!;
      return { getChars: () => glyph, getWidth: () => (glyph === "界" ? 2 : glyph ? 1 : 0) };
    },
  });
  expect(links).toEqual([{ start: 4, end: 8, url: "界.c" }]);
});
