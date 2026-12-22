// The pictures behind an empty session as cells: what is lit of each, at the sizes a pane can have.
import { describe, expect, test } from "vitest";
import { drawScene } from "./backdrop-scenes";
import { BACKDROPS, SCENE_IDS } from "./backdrops";

const lit = (cells: Uint8Array) => cells.reduce((count, cell) => count + (cell ? 1 : 0), 0) / cells.length;
/** How much light the picture has between two parts of its width, from 0 to 1. */
const light = (cells: Uint8Array, columns: number, from: number, to: number) => {
  let sum = 0;
  let count = 0;
  for (let at = 0; at < cells.length; at++) {
    const x = (at % columns) / columns;
    if (x < from || x >= to) continue;
    sum += cells[at]! / 255;
    count++;
  }
  return sum / count;
};

describe("the pictures behind an empty session", () => {
  test.each(SCENE_IDS)("%s is mostly dark, at every shape a pane has", (id) => {
    // A preview, a window, a narrow side pane, and a wide and low one.
    for (const [columns, rows] of [
      [146, 88],
      [560, 340],
      [180, 420],
      [900, 200],
    ] as const) {
      const cells = drawScene(id, columns, rows);
      expect(cells).toHaveLength(columns * rows);
      expect(lit(cells)).toBeGreaterThan(0.01);
      expect(lit(cells)).toBeLessThan(0.45);
    }
  });

  test("the same picture comes out every time, and each is a picture of its own", () => {
    const pictures = SCENE_IDS.map((id) => drawScene(id, 200, 120));
    expect(drawScene("horizon", 200, 120)).toEqual(pictures[0]);
    expect(new Set(pictures.map((cells) => cells.join())).size).toBe(SCENE_IDS.length);
  });

  test("a cell is either not painted or strong enough to be seen", () => {
    for (const id of SCENE_IDS) {
      const faint = drawScene(id, 200, 120).filter((cell) => cell > 0 && cell < 118);
      expect([id, faint.length]).toEqual([id, 0]);
    }
  });

  test("the sun over the horizon stands to the right of the composer", () => {
    const cells = drawScene("horizon", 560, 340);
    expect(light(cells, 560, 0.72, 1)).toBeGreaterThan(2 * light(cells, 560, 0, 0.28));
  });

  test("a narrow pane has the picture of a wide one at its foot, not one as tall as itself", () => {
    // A column of 240 cells: the sun would be as wide as the pane if it grew with the height.
    const cells = drawScene("horizon", 240, 520);
    const solid = Array.from({ length: 520 }, (_, row) =>
      cells.subarray(row * 240, (row + 1) * 240).reduce((count, cell) => count + (cell === 255 ? 1 : 0), 0),
    );
    expect(Math.max(...solid)).toBeGreaterThan(5);
    expect(Math.max(...solid)).toBeLessThan(80);
    // All of what is solid is in the lowest part, and the rest is sky.
    expect(solid.findIndex((count) => count > 0)).toBeGreaterThan(520 - 240 / 1.3);
  });

  test("no star shines through the disc of the eclipse", () => {
    const columns = 560;
    const rows = 340;
    const cells = drawScene("eclipse", columns, rows);
    // The middle of the disc, by the scene's own numbers, and a square that lies inside it.
    const middle = columns / 2 + 0.62 * (columns / 2);
    const reach = Math.floor(0.12 * rows);
    for (let y = rows / 2 - reach; y < rows / 2 + reach; y++)
      for (let x = Math.round(middle) - reach; x < middle + reach; x++) expect(cells[y * columns + x]).toBe(0);
  });

  test("a pane without a size has a picture without cells", () => {
    expect(drawScene("moon", 0, 0)).toHaveLength(0);
    expect(drawScene("moon", 40, 0)).toHaveLength(0);
  });

  test("every picture has a name of its own", () => {
    expect(new Set(Object.values(BACKDROPS)).size).toBe(SCENE_IDS.length);
  });
});
