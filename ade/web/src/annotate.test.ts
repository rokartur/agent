import { describe, expect, test } from "vitest";
import {
  ANNOTATION_COLORS,
  addStrokePoint,
  annotatedFile,
  arrowHead,
  clampPoint,
  commit,
  drawShapes,
  eraseAt,
  hitShape,
  newHistory,
  scaleFor,
  strokeCommands,
  toolForKey,
  undo,
  type Canvas,
  type Shape,
} from "./annotate";

const size = { width: 200, height: 100 };
const stroke = (points: [number, number][], width = 4): Shape => ({
  kind: "stroke",
  color: "#ef4444",
  width,
  points: points.map(([x, y]) => ({ x, y })),
});
const arrow = (from: [number, number], to: [number, number], width = 4): Shape => ({
  kind: "arrow",
  color: "#22c55e",
  width,
  from: { x: from[0], y: from[1] },
  to: { x: to[0], y: to[1] },
});
const label = (at: [number, number], text: string, fontSize = 20): Shape => ({
  kind: "text",
  color: "#ffffff",
  size: fontSize,
  at: { x: at[0], y: at[1] },
  text,
});

test("the tools, their keys and the colours of T3's overlay (AN-01)", () => {
  expect(ANNOTATION_COLORS).toEqual(["var(--system-accent)", "#ef4444", "#f59e0b", "#22c55e", "#ffffff", "#000000"]);
  expect(["d", "A", "t", "e", "x", "Enter"].map((key) => toolForKey(key))).toEqual([
    "draw",
    "arrow",
    "text",
    "erase",
    null,
    null,
  ]);
});

describe("freehand strokes (AN-02)", () => {
  test("a click is a dot, two points a line, more a chain of curves through the midpoints", () => {
    expect(strokeCommands([{ x: 5, y: 5 }])).toEqual([
      ["M", 5, 5],
      ["L", 5.01, 5],
    ]);
    expect(
      strokeCommands([
        { x: 0, y: 0 },
        { x: 10, y: 0 },
      ]),
    ).toEqual([
      ["M", 0, 0],
      ["L", 10, 0],
    ]);
    expect(
      strokeCommands([
        { x: 0, y: 0 },
        { x: 10, y: 0 },
        { x: 10, y: 10 },
        { x: 20, y: 10 },
      ]),
    ).toEqual([
      ["M", 0, 0],
      ["Q", 10, 0, 10, 5],
      ["Q", 10, 10, 15, 10],
      ["L", 20, 10],
    ]);
    expect(strokeCommands([])).toEqual([]);
  });

  test("points closer than the spacing are dropped and points outside the picture are pulled to its edge", () => {
    let points = addStrokePoint([], { x: 10, y: 10 }, size, 2);
    points = addStrokePoint(points, { x: 11, y: 10 }, size, 2);
    expect(points).toHaveLength(1);
    points = addStrokePoint(points, { x: 500, y: -40 }, size, 2);
    expect(points).toEqual([
      { x: 10, y: 10 },
      { x: 200, y: 0 },
    ]);
    expect(clampPoint({ x: -1, y: 101 }, size)).toEqual({ x: 0, y: 100 });
  });
});

describe("arrows (AN-03)", () => {
  test("the head is 4.5 widths long, at a seventh of a half turn to each side", () => {
    const head = arrowHead({ x: 0, y: 0 }, { x: 100, y: 0 }, 4)!;
    expect(head.length).toBe(18);
    expect(head.left.x).toBeCloseTo(100 - 18 * Math.cos(Math.PI / 7), 6);
    expect(head.left.y).toBeCloseTo(-18 * Math.sin(Math.PI / 7), 6);
    expect(head.right.y).toBeCloseTo(18 * Math.sin(Math.PI / 7), 6);
  });

  test("a short arrow gets a shorter head, a tiny one is no arrow", () => {
    expect(arrowHead({ x: 0, y: 0 }, { x: 10, y: 0 }, 4)!.length).toBeCloseTo(6.5, 6);
    expect(arrowHead({ x: 0, y: 0 }, { x: 3, y: 0 }, 4)).toBeNull();
    expect(arrowHead({ x: 0, y: 0 }, { x: 0, y: 0 }, 4)).toBeNull();
  });
});

describe("the eraser (AN-05)", () => {
  const measure = (text: string, fontSize: number) => text.length * fontSize * 0.5;

  test("a stroke is hit near any of its segments, counting its width", () => {
    const shape = stroke([
      [0, 0],
      [100, 0],
    ]);
    expect(hitShape(shape, { x: 50, y: 5 }, 4, measure)).toBe(true);
    expect(hitShape(shape, { x: 50, y: 7 }, 4, measure)).toBe(false);
    expect(hitShape(shape, { x: 104, y: 0 }, 4, measure)).toBe(true);
    expect(hitShape(stroke([[20, 20]]), { x: 22, y: 21 }, 4, measure)).toBe(true);
  });

  test("an arrow is hit along its shaft, a label inside its box", () => {
    expect(hitShape(arrow([0, 0], [0, 80]), { x: 3, y: 40 }, 4, measure)).toBe(true);
    expect(hitShape(arrow([0, 0], [0, 80]), { x: 30, y: 40 }, 4, measure)).toBe(false);
    const text = label([10, 10], "note");
    expect(hitShape(text, { x: 45, y: 20 }, 0, measure)).toBe(true);
    expect(hitShape(text, { x: 55, y: 20 }, 0, measure)).toBe(false);
    expect(hitShape(text, { x: 20, y: 40 }, 0, measure)).toBe(false);
  });

  test("only the topmost shape under the pointer goes", () => {
    const below = stroke([
      [0, 50],
      [200, 50],
    ]);
    const above = arrow([100, 0], [100, 100]);
    const far = label([150, 80], "x");
    expect(eraseAt([below, above, far], { x: 100, y: 50 }, 4, measure)).toEqual([below, far]);
    expect(eraseAt([below, above, far], { x: 5, y: 5 }, 4, measure)).toBeNull();
  });
});

describe("undo (AN-06)", () => {
  test("every change, an erasure included, can be taken back in order", () => {
    const first = stroke([[1, 1]]);
    const second = arrow([0, 0], [50, 50]);
    let history = newHistory();
    expect(undo(history)).toBe(history);
    history = commit(history, [first]);
    history = commit(history, [first, second]);
    history = commit(history, [second]);
    expect(history.shapes).toEqual([second]);
    history = undo(history);
    expect(history.shapes).toEqual([first, second]);
    history = undo(undo(history));
    expect(history.shapes).toEqual([]);
    expect(history.past).toEqual([]);
  });

  test("the same shapes again are not a new step", () => {
    const history = commit(newHistory(), []);
    expect(history.past).toEqual([]);
  });
});

describe("flattening onto the picture (AN-06, AN-07)", () => {
  test("CSS pixels become picture pixels by the larger of the two ratios", () => {
    expect(scaleFor({ width: 2000, height: 1000 }, { width: 500, height: 250 })).toBe(4);
    expect(scaleFor({ width: 100, height: 100 }, { width: 400, height: 400 })).toBe(0.25);
    expect(scaleFor({ width: 100, height: 100 }, { width: 0, height: 0 })).toBe(1);
  });

  test("marked copies require PNG bytes and keep the original stem", async () => {
    const header = Uint8Array.of(137, 80, 78, 71, 13, 10, 26, 10);
    const png = new Blob([header], { type: "image/png" });
    for (const [source, name] of [
      ["photo.final.jpg", "photo.final.png"],
      ["shot.webp", "shot.png"],
      ["pasted", "pasted.png"],
    ] as const) {
      expect(await annotatedFile(source, png)).toMatchObject({ name, type: "image/png" });
    }
    await expect(annotatedFile("a.png", null)).rejects.toThrow();
    await expect(annotatedFile("a.png", new Blob([header], { type: "image/jpeg" }))).rejects.toThrow();
    await expect(annotatedFile("a.png", new Blob(["wrong"], { type: "image/png" }))).rejects.toThrow();
  });

  test("shapes are painted in order with round joins, the label outlined before it is filled", () => {
    const calls: string[] = [];
    const canvas: Canvas = {
      strokeStyle: "",
      fillStyle: "",
      lineWidth: 0,
      lineCap: "butt",
      lineJoin: "miter",
      font: "",
      textBaseline: "alphabetic",
      beginPath: () => void calls.push("begin"),
      moveTo: (x, y) => void calls.push(`M ${x} ${y}`),
      lineTo: (x, y) => void calls.push(`L ${Math.round(x)} ${Math.round(y)}`),
      quadraticCurveTo: (cx, cy, x, y) => void calls.push(`Q ${cx} ${cy} ${x} ${y}`),
      closePath: () => void calls.push("close"),
      stroke: () => void calls.push(`stroke ${canvas.strokeStyle} ${canvas.lineWidth} ${canvas.lineCap}`),
      fill: () => void calls.push(`fill ${canvas.fillStyle}`),
      strokeText: (text, x, y) => void calls.push(`strokeText ${text} ${x} ${y} ${canvas.strokeStyle}`),
      fillText: (text, x, y) => void calls.push(`fillText ${text} ${x} ${y} ${canvas.fillStyle} ${canvas.font}`),
    };
    drawShapes(
      canvas,
      [
        stroke(
          [
            [0, 0],
            [10, 0],
          ],
          8,
        ),
        arrow([0, 0], [100, 0], 4),
        { kind: "text", color: "var(--system-accent)", size: 28, at: { x: 5, y: 6 }, text: "here" },
      ],
      (color) => (color.startsWith("var(") ? "#0a84ff" : color),
    );
    expect(calls).toEqual([
      "begin",
      "M 0 0",
      "L 10 0",
      "stroke #ef4444 8 round",
      "begin",
      "M 0 0",
      "L 84 0",
      "stroke #22c55e 4 round",
      "begin",
      "M 100 0",
      "L 84 -8",
      "L 84 8",
      "close",
      "fill #22c55e",
      "strokeText here 5 6 #ffffff",
      "fillText here 5 6 #0a84ff 600 28px system-ui, sans-serif",
    ]);
    expect(canvas.lineWidth).toBe(4);
    expect(canvas.textBaseline).toBe("top");
  });
});
