import { expect, test } from "vitest";
import { flightAt, glyphAt, moundHeight } from "./voice-mound";

test("the mound is highest in its middle, flat at its edges, and rises with the voice", () => {
  expect(moundHeight(0, 1, 0)).toBe(0);
  expect(moundHeight(1, 1, 0)).toBe(0);
  expect(moundHeight(0.5, 1, 0)).toBeGreaterThan(moundHeight(0.3, 1, 0));
  expect(moundHeight(0.5, 1, 0)).toBeGreaterThan(moundHeight(0.5, 0.2, 0));
  expect(moundHeight(0.5, 0, 0)).toBeGreaterThan(0);
  for (let seconds = 0; seconds < 10; seconds += 0.1) expect(moundHeight(0.5, 1, seconds)).toBeLessThanOrEqual(1);
});

test("a cell has a thin character at the edge, a dense one inside, and one at any depth", () => {
  expect(glyphAt(0, 0)).toBe("/");
  expect(glyphAt(1, 1)).toBe("@");
  expect(glyphAt(-3, 0)).toBe("/");
  expect(glyphAt(9, 0.99)).toBe("@");
});

test("a dot leaves the mound, rises above the straight line and lands in its word", () => {
  const flight = { from: { x: 300, y: 80 }, to: { x: 40, y: 20 } };
  expect(flightAt(flight, 0)).toEqual(flight.from);
  expect(flightAt(flight, 1)).toEqual(flight.to);
  expect(flightAt(flight, 0.5).y).toBeLessThan(50);
});
