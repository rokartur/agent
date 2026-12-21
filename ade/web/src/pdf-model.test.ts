import { expect, test } from "vitest";
import { canvasScale, changeZoom, pageWidth, pdfText, searchablePages, validLink } from "./pdf-model";

test("fit width leaves a gutter on both sides, zoom stays inside the same range as T3", () => {
  expect(pageWidth(480, 612, null)).toBe(448);
  expect(pageWidth(480, 612, 1.5)).toBe(918);
  expect(pageWidth(1, 612, null)).toBe(1);
  expect(changeZoom(1, -1)).toBe(0.75);
  expect(changeZoom(0.26, -1)).toBe(0.25);
  expect(changeZoom(2.99, 1)).toBe(3);
});

test("a high-DPI canvas stays inside pixel and edge budgets and invalid sizes fail", () => {
  expect(canvasScale(300, 400, 4)).toBe(2);
  const scale = canvasScale(5000, 9000, 2);
  expect(Math.ceil(5000 * scale) * Math.ceil(9000 * scale)).toBeLessThanOrEqual(8 * 1024 * 1024);
  expect(canvasScale(10, 10_000, 2) * 10_000).toBeLessThanOrEqual(8192);
  for (const width of [0, -1, Infinity, NaN]) expect(() => canvasScale(width, 10, 1)).toThrow();
});

test("PDF search matches across text spans and line endings once per page", () => {
  const page = pdfText([{ str: "one " }, { str: "fi" }, { str: "le", hasEOL: true }, {}, { str: "here" }]);
  expect(page).toBe("one file\nhere");
  expect(searchablePages([page, "file here file here", "other"], "FILE   HERE")).toEqual([0, 1]);
  expect(searchablePages([page], "")).toEqual([]);
  expect(searchablePages([page], ".+")).toEqual([]);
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
