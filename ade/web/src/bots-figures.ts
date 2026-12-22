// The bots' figures: ADE's own drawings. A bot is one soft body in one color with two eyes, so it reads at 14 px. A
// body is kept as its distance from the middle in every direction, which lets any body flow into any other: a bot
// that works becomes Agent's mark, one that asks a speech bubble, one that failed a puddle (`bots-motion.ts`). A
// bot's `avatar` number picks the body it has at rest and the color.

/** The drawing's box. A move may leave it for a moment. */
export const VIEW = "0 0 24 24";
/** Where the distances are measured from. */
export const MIDDLE = 12;
/** One distance every 3 degrees, clockwise from the top. */
const RAYS = 120;

type Point = readonly [x: number, y: number];
/** Distances from the middle to the edge. */
export type Body = readonly number[];

const turn = (index: number, of: number) => (index / of) * 2 * Math.PI;

/** An ellipse; above 2, `square` flattens its sides towards a box with round corners. */
function oval(x: number, y: number, width: number, height = width, square = 2): Point[] {
  const bend = (value: number) => Math.sign(value) * Math.abs(value) ** (2 / square);
  return Array.from({ length: 72 }, (_, index) => {
    const at = turn(index, 72);
    return [x + width * bend(Math.sin(at)), y - height * bend(Math.cos(at))];
  });
}

/** How far the ray at `angle` goes until it leaves the outline for good; 0 when it never meets it. */
function reach(outline: readonly Point[], angle: number): number {
  const [dx, dy] = [Math.sin(angle), -Math.cos(angle)];
  let far = 0;
  for (const [index, [ax, ay]] of outline.entries()) {
    const [bx, by] = outline[(index + 1) % outline.length]!;
    const [ex, ey] = [bx - ax, by - ay];
    const cross = dx * ey - dy * ex;
    if (Math.abs(cross) < 1e-9) continue;
    const [px, py] = [ax - MIDDLE, ay - MIDDLE];
    const along = (px * ey - py * ex) / cross;
    const between = (px * dy - py * dx) / cross;
    if (between >= -1e-9 && between <= 1 + 1e-9) far = Math.max(far, along);
  }
  return far;
}

/** The parts as one body, its corners rounded `soft` times. */
function body(soft: number, ...parts: Point[][]): Body {
  let rays = Array.from({ length: RAYS }, (_, index) =>
    Math.max(...parts.map((outline) => reach(outline, turn(index, RAYS)))),
  );
  for (let round = 0; round < soft; round++)
    rays = rays.map((ray, index) => (rays[(index + RAYS - 1) % RAYS]! + 2 * ray + rays[(index + 1) % RAYS]!) / 4);
  return rays;
}

/** A body with `count` round bumps. */
const bumps = (count: number, deep: number, wide: number): Point[] =>
  Array.from({ length: 180 }, (_, index) => {
    const at = turn(index, 180);
    const far = wide - deep + deep * Math.cos(at * count);
    return [MIDDLE + far * Math.sin(at), MIDDLE - far * Math.cos(at)];
  });

const BODIES = {
  pebble: body(0, oval(12, 12, 10.2, 9.8, 2.5)),
  ghost: body(
    1,
    oval(12, 11.2, 9, 9.4),
    oval(12, 14, 9, 6, 6),
    oval(5.9, 19.6, 2.9),
    oval(12, 19.6, 2.9),
    oval(18.1, 19.6, 2.9),
  ),
  cat: body(
    2,
    oval(12, 13.4, 10, 8.6, 2.6),
    [
      [2.4, 14],
      [2.4, 1.2],
      [12, 7.5],
    ],
    [
      [21.6, 14],
      [21.6, 1.2],
      [12, 7.5],
    ],
  ),
  bear: body(2, oval(12, 13.3, 9.8, 8.7, 2.3), oval(4.7, 5, 3.6), oval(19.3, 5, 3.6)),
  bunny: body(1, oval(12, 15, 9.6, 7.2, 2.4), oval(7.2, 6.2, 2.7, 6), oval(16.8, 6.2, 2.7, 6)),
  bull: body(
    2,
    oval(12, 13.8, 9, 8.2, 2.7),
    [
      [4, 13],
      [0.4, 2.2],
      [8.5, 7],
    ],
    [
      [20, 13],
      [23.6, 2.2],
      [15.5, 7],
    ],
  ),
  sprout: body(1, oval(12, 14.4, 9.6, 7.7, 2.3), oval(16, 3.9, 4, 2.3), [
    [10.9, 2.6],
    [13.2, 2.6],
    [13.6, 9],
    [10.4, 9],
  ]),
  drop: body(3, oval(12, 14.4, 8.8, 7.9), [
    [3.7, 12],
    [12, -0.6],
    [20.3, 12],
  ]),
  gem: body(
    2,
    Array.from({ length: 6 }, (_, index): Point => [
      12 + 11.2 * Math.sin(turn(index, 6)),
      12 - 11.2 * Math.cos(turn(index, 6)),
    ]),
  ),
  cloud: body(1, oval(12, 15.2, 10.8, 5.8, 3), oval(9, 9.4, 5.6), oval(16, 10.8, 4.8)),
  star: body(2, bumps(5, 2.1, 11.4)),
  flower: body(
    1,
    ...Array.from({ length: 6 }, (_, index) =>
      oval(12 + 6.4 * Math.sin(turn(index, 6)), 12 - 6.4 * Math.cos(turn(index, 6)), 4.4),
    ),
  ),
} as const satisfies Record<string, Body>;

/** What a figure turns into for what its bot does. */
export const POSES = {
  /** The head of Agent's mark, pointing up until the pose turns it right; the mark's bars stream from behind it. */
  mark: body(1, [
    [2.6, 9.6],
    [12, 1],
    [21.4, 9.6],
    [21.4, 15.6],
    [2.6, 15.6],
  ]),
  bubble: body(1, oval(12, 11, 10.8, 8.6, 3.4), [
    [3.4, 13],
    [4.2, 23.4],
    [13, 18],
  ]),
  puddle: body(1, oval(12, 16.6, 11.4, 5.4, 2.7), oval(12, 14, 6.5, 5)),
} as const satisfies Record<string, Body>;

export type Drawing = keyof typeof BODIES;
export const DRAWING_NAMES = Object.keys(BODIES) as Drawing[];
/** By name, in both themes: enough contrast for the white eyes, and with a white and a near-black panel. */
export const FIGURE_COLORS = {
  violet: "#7257e8",
  pink: "#db3f86",
  orange: "#d2602a",
  purple: "#9547cc",
  teal: "#0f8577",
  red: "#cc3b3b",
  magenta: "#b8409f",
  blue: "#2f6fe0",
  amber: "#a86f0b",
  green: "#33803f",
} as const;
export type FigureColor = keyof typeof FIGURE_COLORS;
export const COLOR_NAMES = Object.keys(FIGURE_COLORS) as FigureColor[];

/** The drawing and color of a bot's number. */
export function figureOf(avatar: number): { drawing: Drawing; color: FigureColor } {
  const number = Math.abs(Math.trunc(avatar)) || 0;
  return {
    drawing: DRAWING_NAMES[number % DRAWING_NAMES.length]!,
    color: COLOR_NAMES[Math.floor(number / DRAWING_NAMES.length) % COLOR_NAMES.length]!,
  };
}

/** The number of a chosen drawing and color; never 0, which lets Rust pick one. */
export function avatarOf(drawing: Drawing, color: FigureColor): number {
  const number = DRAWING_NAMES.indexOf(drawing) + DRAWING_NAMES.length * COLOR_NAMES.indexOf(color);
  return number || DRAWING_NAMES.length * COLOR_NAMES.length;
}

export const bodyOf = (drawing: Drawing): Body => BODIES[drawing];
/** The height of the eyes, lower where something stands on the head. */
export const eyesOf = (drawing: Drawing): number =>
  (
    { cat: 13, bear: 12.6, bunny: 14.4, bull: 13.4, sprout: 13.8, drop: 13.6, cloud: 12.6 } as Partial<
      Record<Drawing, number>
    >
  )[drawing] ?? 11.2;

/** The outline as a path, its points joined by curves. */
export function outline(rays: Body): string {
  const points = rays.map((ray, index): Point => {
    const at = turn(index, rays.length);
    return [MIDDLE + ray * Math.sin(at), MIDDLE - ray * Math.cos(at)];
  });
  const half = ([ax, ay]: Point, [bx, by]: Point) => `${((ax + bx) / 2).toFixed(2)} ${((ay + by) / 2).toFixed(2)}`;
  const curves = points.map(
    (point, index) =>
      `Q${point[0].toFixed(2)} ${point[1].toFixed(2)} ${half(point, points[(index + 1) % points.length]!)}`,
  );
  return `M${half(points.at(-1)!, points[0]!)}${curves.join("")}Z`;
}
