import { expect, test } from "vitest";
import { frontAt, GLOW, passed } from "./quit-overlay";

const COLUMNS = 40;
const cells = Array.from(
  { length: COLUMNS * 60 },
  (_, index) => [index % COLUMNS, Math.floor(index / COLUMNS)] as const,
);
const depths = (progress: number, seconds: number) =>
  cells.map(([x, y]) => passed(x, y, frontAt(progress, COLUMNS), seconds));

test("the quit front leaves the whole window alone at 0 and has erased all of it, glow included, at 1", () => {
  for (const seconds of [0, 0.7, 1.9, 3.3]) {
    expect(Math.max(...depths(0, seconds))).toBeLessThanOrEqual(0);
    expect(Math.min(...depths(1, seconds))).toBeGreaterThan(GLOW);
    const erased = depths(0.5, seconds).filter((depth) => depth > 0).length / cells.length;
    expect(erased).toBeGreaterThan(0.3);
    expect(erased).toBeLessThan(0.9);
  }
});
