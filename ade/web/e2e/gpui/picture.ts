// A picture of the window, read pixel by pixel: what a page answered with computed colors, the app answers with paint.
import { inflateSync } from "node:zlib";

export type Color = [red: number, green: number, blue: number];

/** The share of light of a color, as WCAG 2 counts it. */
const luminance = (color: Color) => {
  const [r, g, b] = color.map((part) => {
    const share = part / 255;
    return share <= 0.04045 ? share / 12.92 : ((share + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r! + 0.7152 * g! + 0.0722 * b!;
};

export const contrast = (one: Color, other: Color) => {
  const [a, b] = [luminance(one), luminance(other)].sort((x, y) => y - x);
  return (a! + 0.05) / (b! + 0.05);
};

export class Picture {
  readonly width: number;
  readonly height: number;
  /** How many pixels of it a pixel of the window is wide. */
  readonly scale: number;
  private readonly channels: number;
  private readonly bytes: Buffer;

  /** Reads a PNG of eight bits a channel, which is what the driver writes. */
  constructor(png: Buffer, across: number) {
    this.width = png.readUInt32BE(16);
    this.height = png.readUInt32BE(20);
    this.scale = this.width / across;
    const [depth, kind, , , interlaced] = png.subarray(24, 29);
    this.channels = { 2: 3, 6: 4 }[kind!] ?? 0;
    if (depth !== 8 || !this.channels || interlaced) throw new Error("the picture is no plain PNG");
    const parts: Buffer[] = [];
    for (let at = 8; at < png.length;) {
      const length = png.readUInt32BE(at);
      if (png.toString("latin1", at + 4, at + 8) === "IDAT") parts.push(png.subarray(at + 8, at + 8 + length));
      at += length + 12;
    }
    const raw = inflateSync(Buffer.concat(parts));
    const [row, step] = [this.width * this.channels, this.channels];
    const bytes = Buffer.alloc(row * this.height);
    // A window has twenty million of them, so each filter has a loop of its own.
    for (let y = 0; y < this.height; y++) {
      const [from, to] = [y * (row + 1) + 1, y * row];
      const filter = raw[from - 1];
      const above = to - row;
      if (filter === 0) raw.copy(bytes, to, from, from + row);
      else if (filter === 1)
        for (let x = 0; x < row; x++) bytes[to + x] = raw[from + x]! + (x < step ? 0 : bytes[to + x - step]!);
      else if (filter === 2) for (let x = 0; x < row; x++) bytes[to + x] = raw[from + x]! + (y ? bytes[above + x]! : 0);
      else
        for (let x = 0; x < row; x++) {
          const left = x < step ? 0 : bytes[to + x - step]!;
          const up = y ? bytes[above + x]! : 0;
          const corner = y && x >= step ? bytes[above + x - step]! : 0;
          bytes[to + x] = raw[from + x]! + (filter === 3 ? (left + up) >> 1 : paeth(left, up, corner));
        }
    }
    this.bytes = bytes;
  }

  /** The color at a point of the window. */
  at(x: number, y: number): Color {
    const [column, row] = [Math.floor(x * this.scale), Math.floor(y * this.scale)];
    if (column < 0 || row < 0 || column >= this.width || row >= this.height)
      throw new Error(`${x}, ${y} is not in the window`);
    const at = (row * this.width + column) * this.channels;
    return [this.bytes[at]!, this.bytes[at + 1]!, this.bytes[at + 2]!];
  }

  /** Every color in a box of the window, with how many pixels have it, the most first. */
  colors([left, top, width, height]: readonly [number, number, number, number]): [Color, number][] {
    const seen = new Map<string, [Color, number]>();
    const step = 1 / this.scale;
    for (let y = top; y < top + height; y += step)
      for (let x = left; x < left + width; x += step) {
        const color = this.at(x, y);
        const known = seen.get(color.join());
        if (known) known[1]++;
        else seen.set(color.join(), [color, 1]);
      }
    return [...seen.values()].sort((a, b) => b[1] - a[1]);
  }

  /** The contrast of what is written in a box with its ground: the color most of it has, and the one farthest from it. */
  contrast(box: readonly [number, number, number, number]) {
    const colors = this.colors(box);
    const ground = colors[0]![0];
    return Math.max(...colors.map(([color]) => contrast(color, ground)));
  }
}

function paeth(left: number, up: number, corner: number) {
  const guess = left + up - corner;
  const [a, b, c] = [Math.abs(guess - left), Math.abs(guess - up), Math.abs(guess - corner)];
  return a <= b && a <= c ? left : b <= c ? up : corner;
}
