// Drawing on an image attachment: the shapes, their geometry, the eraser's hit test, undo, and the paint calls that
// flatten them onto the picture. Tools, colours and proportions follow T3 Code's ImageAnnotationOverlay; all
// coordinates are pixels of the picture itself, so what is drawn at any zoom lands where it was put.
import { msg } from "./internationalization";

export type Point = { x: number; y: number };
export type Size = { width: number; height: number };
export type Tool = "rectangle" | "draw" | "arrow" | "text" | "erase";

export type Shape =
  | { kind: "stroke"; color: string; width: number; points: Point[] }
  | { kind: "rectangle"; color: string; width: number; from: Point; to: Point }
  | { kind: "arrow"; color: string; width: number; from: Point; to: Point }
  | { kind: "text"; color: string; size: number; at: Point; text: string };

export const TOOLS: { tool: Tool; label: string; key: string }[] = [
  { tool: "draw", label: msg("Draw"), key: "D" },
  { tool: "arrow", label: msg("Arrow"), key: "A" },
  { tool: "rectangle", label: msg("Rectangle"), key: "R" },
  { tool: "text", label: msg("Text"), key: "T" },
  { tool: "erase", label: msg("Erase"), key: "E" },
];

/** The first colour is the app's accent; the canvas gets it resolved to a real colour. */
export const ANNOTATION_COLORS = ["var(--system-accent)", "#ef4444", "#f59e0b", "#22c55e", "#ffffff", "#000000"];

/** A stroke's width and a label's height in CSS pixels at the size the picture is shown. */
export const STROKE_CSS_PX = 4;
export const LABEL_CSS_PX = 20;
/** An arrow shorter than this many stroke widths was a slip of the hand. */
const MIN_ARROW_WIDTHS = 1;
const HEAD_ANGLE = Math.PI / 7;
const LINE_HEIGHT = 1.2;

export function toolForKey(key: string): Tool | null {
  return TOOLS.find((entry) => entry.key === key.toUpperCase())?.tool ?? null;
}

export function clampPoint(point: Point, size: Size): Point {
  return { x: Math.min(Math.max(0, point.x), size.width), y: Math.min(Math.max(0, point.y), size.height) };
}

/** `points` with `point` added, unless it is closer than `spacing` to the last one. Points stay inside the picture. */
export function addStrokePoint(points: Point[], point: Point, size: Size, spacing: number): Point[] {
  const next = clampPoint(point, size);
  const last = points.at(-1);
  if (last && Math.hypot(next.x - last.x, next.y - last.y) < spacing) return points;
  return [...points, next];
}

export type PathCommand = ["M", number, number] | ["L", number, number] | ["Q", number, number, number, number];

/** A freehand stroke as a path: a curve through the midpoints of its points, so the hand's corners come out round. */
export function strokeCommands(points: Point[]): PathCommand[] {
  if (!points.length) return [];
  const [first] = points;
  const path: PathCommand[] = [["M", first.x, first.y]];
  // A single point still paints: round caps turn a hair of a line into a dot.
  if (points.length === 1) return [...path, ["L", first.x + 0.01, first.y]];
  for (let ix = 1; ix < points.length - 1; ix++) {
    const point = points[ix];
    const next = points[ix + 1];
    path.push(["Q", point.x, point.y, (point.x + next.x) / 2, (point.y + next.y) / 2]);
  }
  const last = points[points.length - 1];
  return [...path, ["L", last.x, last.y]];
}

/** The two back corners of an arrow's head and its length; null for an arrow too short to be one. */
export function arrowHead(from: Point, to: Point, width: number) {
  const reach = Math.hypot(to.x - from.x, to.y - from.y);
  if (reach < Math.max(4, width * MIN_ARROW_WIDTHS)) return null;
  const length = Math.min(width * 4.5, reach * 0.65);
  const angle = Math.atan2(to.y - from.y, to.x - from.x);
  const corner = (turn: number): Point => ({
    x: to.x - length * Math.cos(angle + turn),
    y: to.y - length * Math.sin(angle + turn),
  });
  // The shaft stops where the head begins, so its round end does not show beside the tip.
  const depth = length * Math.cos(HEAD_ANGLE);
  const base: Point = { x: to.x - depth * Math.cos(angle), y: to.y - depth * Math.sin(angle) };
  return { length, left: corner(HEAD_ANGLE), right: corner(-HEAD_ANGLE), base };
}

function distanceToSegment(point: Point, a: Point, b: Point) {
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  const span = dx * dx + dy * dy;
  const along = span ? Math.min(1, Math.max(0, ((point.x - a.x) * dx + (point.y - a.y) * dy) / span)) : 0;
  return Math.hypot(point.x - (a.x + along * dx), point.y - (a.y + along * dy));
}

/** The width of `text` at `size` pixels; the canvas measures it in the app. */
export type Measure = (text: string, size: number) => number;

/** Whether `point` touches `shape`, within `tolerance` pixels of its ink. */
export function hitShape(shape: Shape, point: Point, tolerance: number, measure: Measure) {
  if (shape.kind === "text") {
    const width = measure(shape.text, shape.size);
    return (
      point.x >= shape.at.x - tolerance &&
      point.x <= shape.at.x + width + tolerance &&
      point.y >= shape.at.y - tolerance &&
      point.y <= shape.at.y + shape.size * LINE_HEIGHT + tolerance
    );
  }
  const reach = tolerance + shape.width / 2;
  if (shape.kind === "arrow") return distanceToSegment(point, shape.from, shape.to) <= reach;
  if (shape.kind === "rectangle") {
    const { from, to } = shape;
    const a = { x: to.x, y: from.y };
    const b = { x: from.x, y: to.y };
    return (
      distanceToSegment(point, from, a) <= reach ||
      distanceToSegment(point, a, to) <= reach ||
      distanceToSegment(point, to, b) <= reach ||
      distanceToSegment(point, b, from) <= reach
    );
  }
  const { points } = shape;
  if (points.length === 1) return Math.hypot(point.x - points[0].x, point.y - points[0].y) <= reach;
  return points.some((start, ix) => ix + 1 < points.length && distanceToSegment(point, start, points[ix + 1]) <= reach);
}

/** `shapes` without the topmost one under `point`; null when the eraser touched nothing. */
export function eraseAt(shapes: Shape[], point: Point, tolerance: number, measure: Measure) {
  for (let ix = shapes.length - 1; ix >= 0; ix--) {
    if (hitShape(shapes[ix], point, tolerance, measure)) return shapes.filter((_, other) => other !== ix);
  }
  return null;
}

export type History = { shapes: Shape[]; past: Shape[][] };

export const newHistory = (): History => ({ shapes: [], past: [] });

/** The history after a change; the same shapes again are not a step. */
export function commit(history: History, shapes: Shape[]): History {
  const same = shapes.length === history.shapes.length && shapes.every((shape, ix) => shape === history.shapes[ix]);
  return same ? history : { shapes, past: [...history.past.slice(-99), history.shapes] };
}

export function undo(history: History): History {
  const previous = history.past.at(-1);
  return previous ? { shapes: previous, past: history.past.slice(0, -1) } : history;
}

/** Picture pixels per CSS pixel at the size the picture is shown. */
export function scaleFor(natural: Size, shown: Size) {
  if (!shown.width || !shown.height) return 1;
  return Math.max(natural.width / shown.width, natural.height / shown.height);
}

/** Always flatten the drawing losslessly, including when the original was a JPEG. */
export async function annotatedFile(name: string, blob: Blob | null): Promise<File> {
  const magic = [137, 80, 78, 71, 13, 10, 26, 10];
  if (!blob || blob.type !== "image/png") throw new Error("Expected a PNG");
  const header = new Uint8Array(await blob.slice(0, magic.length).arrayBuffer());
  if (!magic.every((byte, i) => byte === header[i])) throw new Error("Invalid PNG header");
  const dot = name.lastIndexOf(".");
  const stem = dot > 0 ? name.slice(0, dot) : name;
  return new File([blob], stem + ".png", { type: "image/png" });
}

/** The part of a 2D canvas the shapes are painted with. */
export type Canvas = {
  strokeStyle: string | CanvasGradient | CanvasPattern;
  fillStyle: string | CanvasGradient | CanvasPattern;
  lineWidth: number;
  lineCap: CanvasLineCap;
  lineJoin: CanvasLineJoin;
  font: string;
  textBaseline: CanvasTextBaseline;
  beginPath(): void;
  moveTo(x: number, y: number): void;
  lineTo(x: number, y: number): void;
  quadraticCurveTo(cx: number, cy: number, x: number, y: number): void;
  closePath(): void;
  stroke(): void;
  fill(): void;
  strokeText(text: string, x: number, y: number): void;
  fillText(text: string, x: number, y: number): void;
};

export const labelFont = (size: number) => `600 ${size}px system-ui, sans-serif`;

/** Paints `shapes` in order. `resolve` turns a CSS variable into the colour it stands for. */
export function drawShapes(canvas: Canvas, shapes: Shape[], resolve: (color: string) => string) {
  canvas.lineCap = "round";
  canvas.lineJoin = "round";
  for (const shape of shapes) {
    const color = resolve(shape.color);
    if (shape.kind === "text") {
      canvas.font = labelFont(shape.size);
      canvas.textBaseline = "top";
      // An outline in the opposite tone keeps the label readable on any picture.
      canvas.lineWidth = shape.size / 7;
      canvas.strokeStyle = color.toLowerCase() === "#ffffff" ? "#000000" : "#ffffff";
      canvas.strokeText(shape.text, shape.at.x, shape.at.y);
      canvas.fillStyle = color;
      canvas.fillText(shape.text, shape.at.x, shape.at.y);
      continue;
    }
    canvas.strokeStyle = color;
    canvas.lineWidth = shape.width;
    canvas.beginPath();
    if (shape.kind === "stroke") {
      for (const command of strokeCommands(shape.points)) {
        if (command[0] === "M") canvas.moveTo(command[1], command[2]);
        else if (command[0] === "L") canvas.lineTo(command[1], command[2]);
        else canvas.quadraticCurveTo(command[1], command[2], command[3], command[4]);
      }
      canvas.stroke();
      continue;
    }
    if (shape.kind === "rectangle") {
      const { from, to } = shape;
      canvas.moveTo(from.x, from.y);
      canvas.lineTo(to.x, from.y);
      canvas.lineTo(to.x, to.y);
      canvas.lineTo(from.x, to.y);
      canvas.closePath();
      canvas.stroke();
      continue;
    }
    const head = arrowHead(shape.from, shape.to, shape.width);
    if (!head) continue;
    canvas.moveTo(shape.from.x, shape.from.y);
    canvas.lineTo(head.base.x, head.base.y);
    canvas.stroke();
    canvas.beginPath();
    canvas.moveTo(shape.to.x, shape.to.y);
    canvas.lineTo(head.left.x, head.left.y);
    canvas.lineTo(head.right.x, head.right.y);
    canvas.closePath();
    canvas.fillStyle = color;
    canvas.fill();
  }
}
