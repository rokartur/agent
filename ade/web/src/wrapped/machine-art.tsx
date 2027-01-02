// A computer whose screen lights up, after T3 Code at 3f4e5a2 (MIT, public/licenses/t3-code-MIT.txt).
import type { MachineKind } from "./machines";
import { d } from "./stage";

interface Shape {
  readonly width: number;
  readonly height: number;
  readonly screen: {
    readonly x: number;
    readonly y: number;
    readonly width: number;
    readonly height: number;
  };
  readonly columns: number;
  readonly rows: number;
  /** Everything but the screen, in the slide's ink. */
  readonly body: string;
}

const MONITOR: Shape = {
  width: 260,
  height: 212,
  screen: { x: 13, y: 13, width: 234, height: 139 },
  columns: 12,
  rows: 10,
  body: "M12 0H248A12 12 0 0 1 260 12V158A12 12 0 0 1 248 170H157L162 198H184A7 7 0 0 1 184 212H76A7 7 0 0 1 76 198H98L103 170H12A12 12 0 0 1 0 158V12A12 12 0 0 1 12 0Z",
};
const LAPTOP: Shape = {
  width: 300,
  height: 186,
  screen: { x: 48, y: 12, width: 204, height: 140 },
  columns: 12,
  rows: 10,
  body: "M48 0H252A12 12 0 0 1 264 12V164H300V169A17 17 0 0 1 283 186H17A17 17 0 0 1 0 169V164H36V12A12 12 0 0 1 48 0Z",
};
const SHAPES: Record<MachineKind, Shape> = {
  laptop: LAPTOP,
  desktop: MONITOR,
};

/** The widest a machine gets for its height, to share a row between several. */
export const machineAspect = (kind: MachineKind) => SHAPES[kind].width / SHAPES[kind].height;

/** A computer whose screen lights up from the bottom, one cell for each part of `lit`. */
export function MachineArt({
  kind,
  lit,
  height,
  delay,
}: {
  readonly kind: MachineKind;
  /** From 0 to 1. */
  readonly lit: number;
  readonly height: number;
  readonly delay: number;
}) {
  const { width, height: tall, screen, columns, rows, body } = SHAPES[kind];
  const cells = columns * rows;
  // Any spend lights a cell, and a screen is full only when all of it is.
  const on = lit >= 1 ? cells : Math.min(cells - 1, Math.max(lit > 0 ? 1 : 0, Math.round(lit * cells)));
  const [w, h] = [screen.width / columns, screen.height / rows];
  return (
    <svg
      viewBox={`0 0 ${width} ${tall}`}
      height={height}
      width={(height * width) / tall}
      aria-hidden="true"
      style={{ flex: "none", maxWidth: "100%" }}
    >
      <path d={body} fill="var(--hg-ink)" />
      <rect {...screen} rx="3" fill="var(--hg-bg)" />
      {Array.from({ length: cells }, (_, index) => {
        const row = Math.floor(index / columns);
        const cell = {
          x: screen.x + (index % columns) * w + 1.2,
          y: screen.y + screen.height - (row + 1) * h + 1.2,
          width: w - 2.4,
          height: h - 2.4,
          rx: 1.5,
        };
        return index < on ? (
          <rect key={index} {...cell} className="hz-lit" fill="var(--hg-accent)" style={d(delay + row * 60)} />
        ) : (
          <rect key={index} {...cell} fill="var(--hg-ink)" opacity="0.16" />
        );
      })}
    </svg>
  );
}
