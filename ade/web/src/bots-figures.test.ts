import { expect, test } from "vitest";
import { avatarOf, COLOR_NAMES, DRAWING_NAMES, drawingRows, figureOf, GRID, pixels } from "./bots-figures";

test("every figure fills the grid with its three marks and has eyes", () => {
  for (const name of DRAWING_NAMES) {
    const rows = drawingRows(name);
    expect(rows, name).toHaveLength(GRID);
    for (const row of rows) expect(row, name).toMatch(new RegExp(`^[.#o]{${GRID}}$`));
    expect(pixels(name, "o"), name).not.toBe("");
  }
});

test("a number names one drawing and color, and any stored number shows something", () => {
  const seen = new Set<number>();
  for (const drawing of DRAWING_NAMES)
    for (const color of COLOR_NAMES) {
      const number = avatarOf(drawing, color);
      expect(number, "0 lets Rust pick one").toBeGreaterThan(0);
      expect(figureOf(number)).toEqual({ drawing, color });
      seen.add(number);
    }
  expect(seen.size).toBe(DRAWING_NAMES.length * COLOR_NAMES.length);
  for (const odd of [-7, 4_294_967_295, Number.NaN, 2.5]) expect(DRAWING_NAMES).toContain(figureOf(odd).drawing);
});
