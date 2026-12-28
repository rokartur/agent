// Where everything on an app icon is, on Icon Composer's canvas of 1024 pixels. `scripts/app-icons.ts` renders the bodies
// in Liquid Glass. The app puts the eyes on them (`eyesPicture`), so a mood costs no picture of its own.
import { ICON_TONES, type IconDistance, type IconMood, type IconParts, type IconTone } from "./app-icons";
import { eyesOf, MIDDLE, type Drawing } from "./bots-figures";

type Point = [x: number, y: number];
/** The outlines an eye is made of. */
type Eye = Point[][];
const RADIANS = Math.PI / 180;

// ---- where a figure stands --------------------------------------------------------------------------------

/** The degrees a figure leans and its face looks right, and the ball its eyes sit on, in pixels of the canvas. */
type Look = { lean: number; turn: number; ball: number };
const LOOKS: Record<IconDistance, Look> = {
  close: { lean: -10, turn: 14, ball: 520 },
  medium: { lean: -14, turn: 20, ball: 390 },
  far: { lean: -14, turn: 20, ball: 285 },
};
/**
 * How a plain ball looks and leans on Grok Bot's icon. Shown whole, it would have its eyes on its edge, and the others
 * are drawn from the front, so they all turn less.
 */
const GROK = { lean: -35.5, turn: 34.75 };
/**
 * Where the middle of a figure's drawing lands on the canvas, and the pixels to a unit of it. Set by eye, so what one
 * knows the figure by shows at every distance: an ear, the ghost's hem, the arms of the star.
 */
type Frame = { at: Point; scale: number } & Partial<Look>;
const FRAMES: Record<IconDistance, Record<Drawing, Frame>> = {
  close: {
    pebble: { at: [400, 770], scale: 64, ...GROK, ball: 590 },
    ghost: { at: [370, 455], scale: 50 },
    cat: { at: [425, 680], scale: 54 },
    bear: { at: [420, 680], scale: 54 },
    bunny: { at: [410, 610], scale: 58 },
    bull: { at: [524, 655], scale: 45 },
    sprout: { at: [480, 600], scale: 56 },
    drop: { at: [455, 665], scale: 55 },
    gem: { at: [350, 650], scale: 56 },
    cloud: { at: [330, 620], scale: 55 },
    star: { at: [365, 625], scale: 59, ball: 450 },
    flower: { at: [340, 690], scale: 60 },
  },
  medium: {
    pebble: { at: [410, 644], scale: 49.4, ...GROK, ball: 470 },
    ghost: { at: [486, 497], scale: 41.5 },
    cat: { at: [520, 642], scale: 40.4 },
    bear: { at: [542, 653], scale: 39.5 },
    bunny: { at: [470, 618], scale: 43.2 },
    bull: { at: [557, 655], scale: 38.9 },
    sprout: { at: [485, 669], scale: 42.8 },
    drop: { at: [475, 629], scale: 47.8 },
    // Shown whole in the middle, so these are smaller, with room around them.
    gem: { at: [512, 512], scale: 34.9, ball: 340 },
    cloud: { at: [494, 479], scale: 36.5, lean: -9, ball: 340 },
    star: { at: [537, 519], scale: 37.2, ball: 305 },
    flower: { at: [512, 512], scale: 35.6, ball: 340 },
  },
  far: {
    pebble: { at: [512, 512], scale: 26.9 },
    ghost: { at: [492, 490], scale: 28.4 },
    cat: { at: [525, 530], scale: 27.2 },
    bear: { at: [540, 537], scale: 26.7 },
    bunny: { at: [494, 541], scale: 28.3 },
    bull: { at: [550, 536], scale: 26.8 },
    sprout: { at: [506, 554], scale: 26.8 },
    drop: { at: [497, 525], scale: 28.5 },
    gem: { at: [512, 512], scale: 27.2 },
    cloud: { at: [497, 485], scale: 29.6, lean: -9 },
    star: { at: [532, 518], scale: 29.5, ball: 250 },
    flower: { at: [512, 512], scale: 27.9 },
  },
};
const frameOf = (drawing: Drawing, distance: IconDistance) => ({ ...LOOKS[distance], ...FRAMES[distance][drawing] });
/** The same for Agent's mark, from the middle of its head. */
const MARKS: Record<IconDistance, { at: Point; scale: number; lean: number }> = {
  close: { at: [500, 508], scale: 2.9, lean: -16 },
  medium: { at: [602, 498], scale: 2.2, lean: -16 },
  far: { at: [571, 495], scale: 1.4, lean: -16 },
};
const HEAD: Point = [622, 506];

type Place = { at: Point; scale: number; lean: number };
/** The transform that has `x`, `y` of a drawing land on its place. */
const put = ([x, y]: Point, { at, scale, lean }: Place) =>
  `translate(${at.join(" ")}) rotate(${lean}) scale(${scale}) translate(${-x} ${-y})`;
export const placeOf = ({ shape, distance }: IconParts) =>
  shape === "agent" ? put(HEAD, MARKS[distance]) : put([MIDDLE, MIDDLE], frameOf(shape, distance));

// ---- the eyes ---------------------------------------------------------------------------------------------

/** Points to a curve. */
const STEPS = 24;
const along = (count: number) => Array.from({ length: count + 1 }, (_, index) => index / count);

/** A line with round ends, `half` as wide to each side. `rise` bends it into an arc whose middle is that much higher. */
function line([ax, ay]: Point, [bx, by]: Point, half: number, rise = 0): Point[] {
  const [chord, lies] = [Math.hypot(bx - ax, by - ay) / 2, Math.atan2(by - ay, bx - ax)];
  // Half of the arc's angle, and its radius. A straight line is an arc that hardly bends.
  const wide = 2 * Math.atan((rise || 1e-4) / chord);
  const radius = chord / Math.sin(wide);
  /** The edge at `t` of the way, on the side that is `turn` from where the line goes. */
  const edge = (t: number, turn: number): Point => {
    const angle = wide * (2 * t - 1);
    const [x, y] = [radius * Math.sin(angle), radius * (Math.cos(angle) - Math.cos(wide))];
    const out = lies - angle + turn;
    return [
      (ax + bx) / 2 + x * Math.cos(lies) - y * Math.sin(lies) + half * Math.cos(out),
      (ay + by) / 2 + x * Math.sin(lies) + y * Math.cos(lies) + half * Math.sin(out),
    ];
  };
  const quarter = Math.PI / 2;
  return [
    ...along(STEPS).map((t) => edge(t, quarter)),
    ...along(STEPS).map((t) => edge(1, quarter - t * Math.PI)),
    ...along(STEPS).map((t) => edge(1 - t, -quarter)),
    ...along(STEPS).map((t) => edge(0, -quarter - t * Math.PI)),
  ];
}

/** Straight sides, and in each corner a circle of its own size. */
function rounded(corners: [x: number, y: number, round: number][]): Point[] {
  return corners.flatMap(([x, y, round], index) => {
    const [before, after] = [corners.at(index - 1)!, corners[(index + 1) % corners.length]!].map(([cx, cy]) =>
      Math.atan2(cy - y, cx - x),
    ) as Point;
    // Half of the angle between the sides, and the way to the middle of the circle.
    const half = Math.atan2(Math.sin(before - after), Math.cos(before - after)) / 2;
    const middle = after + half;
    const far = round / Math.abs(Math.sin(half));
    const [mx, my] = [x + far * Math.cos(middle), y + far * Math.sin(middle)];
    const sweep = Math.sign(half) * Math.PI - 2 * half;
    return along(STEPS).map((t): Point => {
      const angle = middle + Math.PI + sweep * (t - 0.5);
      return [mx + round * Math.cos(angle), my + round * Math.sin(angle)];
    });
  });
}

/** An eye under a lid that is `outer` high at the temple and `inner` high at the nose. */
const lidded = (outer: number, inner: number) =>
  rounded([
    [-17, outer, 4],
    [17, inner, 4],
    [17, -26, 16.9],
    [-17, -26, 16.9],
  ]);

/** The usual curve of a heart, its tip and its notch made rounder. */
function heart(t: number): Point {
  const angle = 2 * Math.PI * t;
  const high = 13 * Math.cos(angle) - 5 * Math.cos(2 * angle) - 2 * Math.cos(3 * angle) - Math.cos(4 * angle);
  return [17 * Math.sin(angle) ** 3 + 8 * Math.sin(angle), 1.5 * high + 3];
}

const OPEN: Eye = [line([0, -14.2], [0, 14.2], 13.9)];
const ARCH: Eye = [line([-16, -8], [16, -8], 8, 13)];
/**
 * The left eye of each mood, and the right one where it is not the left one mirrored. In hundredths of a radian on the
 * ball, from the eye's middle up and towards the nose. The open eye has the size measured on Grok Bot's icon.
 */
const EYES: Record<IconMood, [left: Eye, right?: Eye]> = {
  calm: [OPEN],
  happy: [ARCH],
  laughing: [[line([-15, 16], [12, 0], 7), line([12, 0], [-15, -16], 7)]],
  winking: [OPEN, ARCH],
  loving: [[along(4 * STEPS).map(heart)]],
  starry: [
    [
      rounded(
        Array.from({ length: 10 }, (_, index) => {
          const [angle, far] = [(index * Math.PI) / 5, index % 2 ? 15 : 30];
          return [far * Math.sin(angle), far * Math.cos(angle), index % 2 ? 2 : 4];
        }),
      ),
    ],
  ],
  surprised: [[line([0, -2], [0, 2], 22)]],
  bored: [[lidded(9, 9)]],
  sleepy: [[line([-17, 3], [17, 3], 6.5, -9)]],
  sad: [[lidded(2, 22)]],
  angry: [[lidded(22, 2)]],
  dizzy: [[line([-15, 15], [15, -15], 7), line([-15, -15], [15, 15], 7)]],
};

/** More points on long sides, as the ball bends them too. */
const divided = (shape: Point[]) =>
  shape.flatMap(([x, y], index) => {
    const [nx, ny] = shape[(index + 1) % shape.length]!;
    const count = Math.ceil(Math.hypot(nx - x, ny - y) / 3);
    return Array.from({ length: count }, (_, step): Point => [
      x + ((nx - x) * step) / count,
      y + ((ny - y) * step) / count,
    ]);
  });

/** Both eyes as one path. `lay` puts an eye on its `side` of the drawing, -1 or 1, where the nose is on the other. */
function pathOf(mood: IconMood, lay: (eye: Eye, side: number) => Eye): string {
  const [left, right = left] = EYES[mood];
  return [...lay(left, -1), ...lay(right, 1)]
    .map((shape) => `M${shape.map(([x, y]) => `${x.toFixed(3)} ${y.toFixed(3)}`).join("L")}Z`)
    .join("");
}

/** Degrees between the eyes and up from the middle of the ball, as measured on Grok Bot's icon. */
const [APART, UP] = [34.5, 12.5];
/** Eyes on a ball that looks `turn` degrees right, the point between them at `x` and `y`. */
function onBall(mood: IconMood, ball: number, turn: number, x: number, y: number): string {
  const [sin, cos] = [Math.sin(UP * RADIANS), Math.cos(UP * RADIANS)];
  const right = (side: number) => (turn + (side * APART) / 2) * RADIANS;
  const middle = (-sin * (Math.cos(right(-1)) + Math.cos(right(1)))) / 2;
  return pathOf(mood, (eye, side) =>
    eye.map((shape) =>
      divided(shape).map(([across, high]) => {
        const [a, h] = [right(side) - (side * across) / 100, high / 100];
        const down = -(Math.sin(h) * cos + Math.cos(a) * Math.cos(h) * sin);
        return [x + Math.sin(a) * Math.cos(h) * ball, y + (down - middle) * ball];
      }),
    ),
  );
}

/** Eyes on the head of the mark, which is flat, so they are too, the far one narrower. */
const onHead = (mood: IconMood) =>
  pathOf(mood, (eye, side) => {
    const [middle, wide, tall] = side < 0 ? [575, 1.87, 2.06] : [669, 1.55, 1.94];
    if (eye !== OPEN) return eye.map((shape) => shape.map(([x, y]) => [middle - side * wide * x, HEAD[1] - tall * y]));
    // Made longer, not stretched, an open eye keeps its round ends.
    const reach = 28.1 * tall - 13.9 * wide;
    return [line([middle, HEAD[1] - reach], [middle, HEAD[1] + reach], 13.9 * wide)];
  });

/** The eyes of an icon, and the transform that puts them on the canvas. */
export function drawEyes(parts: IconParts): { path: string; place: string } {
  const { shape, distance, mood } = parts;
  if (shape === "agent") return { path: onHead(mood), place: placeOf(parts) };
  const frame = frameOf(shape, distance);
  // The pebble leans too far to read a mood on it. As a ball it has nothing that its eyes must stay in line with.
  const { lean, turn } = shape === "pebble" && mood !== "calm" ? LOOKS[distance] : frame;
  return {
    path: onBall(mood, frame.ball / frame.scale, turn, MIDDLE, eyesOf(shape)),
    place: put([MIDDLE, MIDDLE], { ...frame, lean }),
  };
}

/** A mood from the front, around 0, on a ball of 100. */
export const facePath = (mood: IconMood) => onBall(mood, 100, 0, 0, 0);

export const eyeColor = (tone: IconTone) => (tone === "white" ? "#0b0b0d" : "#fff");

/** The eyes for the rendered body, as measured on Icon Composer's glass: a dark rim at the sides and a soft shadow. */
export function eyesPicture(parts: IconParts): string {
  const { path, place } = drawEyes(parts);
  const rim = `color-mix(in srgb, ${ICON_TONES[parts.tone][1]} 75%, #000)`;
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">
<defs><path id="eyes" transform="${place}" d="${path}"/>
<filter id="soft" x="-1" y="-1" width="3" height="3"><feGaussianBlur stdDeviation="22.5"/></filter></defs>
<g opacity=".11" filter="url(#soft)"><use href="#eyes" y="34"/></g>
<g style="fill:${rim}"><use href="#eyes" x="-4"/><use href="#eyes" x="4"/></g>
<use href="#eyes" fill="${eyeColor(parts.tone)}"/></svg>`;
  return `data:image/svg+xml,${encodeURIComponent(svg)}`;
}
