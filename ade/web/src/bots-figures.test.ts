import { expect, test } from "vitest";
import {
  avatarOf,
  bodyOf,
  COLOR_NAMES,
  DRAWING_NAMES,
  eyesOf,
  FIGURE_COLORS,
  figureOf,
  MIDDLE,
  outline,
  POSES,
} from "./bots-figures";

test("every body is one of its own, fills its box and can flow into any other", () => {
  expect(new Set(DRAWING_NAMES.map((name) => outline(bodyOf(name)))).size).toBe(DRAWING_NAMES.length);
  const bodies = [...DRAWING_NAMES.map((name) => [name, bodyOf(name)] as const), ...Object.entries(POSES)];
  for (const [name, rays] of bodies) {
    expect(rays.length, name).toBe(120);
    expect(Math.min(...rays), `${name} has its middle inside`).toBeGreaterThan(0.5);
    const sides = rays.map((ray, index) => {
      const at = (index / rays.length) * 2 * Math.PI;
      return Math.max(Math.abs(ray * Math.sin(at)), Math.abs(ray * Math.cos(at)));
    });
    expect(Math.max(...sides), `${name} stays in the box`).toBeLessThan(12);
    expect(Math.max(...sides), `${name} fills it`).toBeGreaterThan(9);
    expect(outline(rays), name).toMatch(/^M[\d. ]+(?:Q[-\d. ]+)+Z$/);
  }
});

test("both eyes at rest stand on the body", () => {
  for (const name of DRAWING_NAMES)
    for (const [x, y] of [
      [10, eyesOf(name) - 3],
      [18, eyesOf(name) - 1],
      [10, eyesOf(name) + 3],
      [17.5, eyesOf(name) + 2],
    ] as const) {
      const [dx, dy] = [x - MIDDLE, y - MIDDLE];
      const angle = (Math.atan2(dx, -dy) + 2 * Math.PI) % (2 * Math.PI);
      const ray = bodyOf(name)[Math.round((angle / (2 * Math.PI)) * 120) % 120]!;
      expect(Math.hypot(dx, dy), `${name} at ${x} ${y}`).toBeLessThan(ray);
    }
});

test("white eyes stand out on every color", () => {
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
