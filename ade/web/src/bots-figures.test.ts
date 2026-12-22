import { expect, test } from "vitest";
import { avatarOf, BARS, COLOR_NAMES, DRAWING_NAMES, faceOf, FIGURE_COLORS, figureOf, headOf } from "./bots-figures";

test("every head is a drawing of its own that stands on the bars and has a face", () => {
  expect(new Set(DRAWING_NAMES.map(headOf)).size).toBe(DRAWING_NAMES.length);
  for (const name of DRAWING_NAMES) {
    // Down to the first bar at the right edge, along it, and closed: no gap shows between head and body.
    expect(headOf(name), name).toMatch(/(?:V15h-15(?:z|V)|v12h-15z|v11h-15z|v4h-15z)/);
    expect(faceOf(name), name).toMatch(/^M.*z$/);
  }
  expect(BARS.map((bar) => bar.opacity)).toEqual([0.75, 0.5, 0.25]);
});

test("a white face stands out on every color", () => {
  const channel = (value: number) => (value <= 0.03928 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4);
  for (const color of COLOR_NAMES) {
    const [red, green, blue] = [1, 3, 5].map((at) =>
      channel(Number.parseInt(FIGURE_COLORS[color].slice(at, at + 2), 16) / 255),
    ) as [number, number, number];
    const light = 0.2126 * red + 0.7152 * green + 0.0722 * blue;
    expect(1.05 / (light + 0.05), color).toBeGreaterThan(3);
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
