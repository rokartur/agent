// The voice as a mound of characters or dots, and each word heard as dots that fly from it into place. After
// https://x.com/linziyan0410/status/2136280056049856848.
import { useEffect, useLayoutEffect, useRef } from "react";
import type { MediaPrefs } from "./media-prefs";

const CELL = { width: 6, height: 8 };
const ROWS = 9;
/** From the edge of the mound to its middle. */
const RAMP = "/|()!?1jtfrxnuvczXYUJCLQ0OZmwqpdbkhao*#%&8BWM$@";
/** Milliseconds a dot is in the air. `.voice-words` in index.css fades a word in when its dots arrive. */
const FLIGHT = 620;
const DOTS_PER_WORD = 26;
const MAX_DOTS = 400;

type Point = { x: number; y: number };
type Dot = { from: Point; to: Point; start: number };

/** A steady number from 0 to 1 for a cell at a moment, so that a redraw within the moment does not flicker. */
function noise(a: number, b: number, c: number) {
  const value = Math.sin(a * 127.1 + b * 311.7 + c * 74.7) * 43758.5453;
  return value - Math.floor(value);
}

/** The height of the mound, 0 to 1, at `x` from its left edge (0) to its right (1). It sways, and rises with `level`. */
export function moundHeight(x: number, level: number, seconds: number) {
  const middle = 0.5 + 0.06 * Math.sin(seconds * 1.7) + 0.03 * Math.sin(seconds * 3.1);
  const spread = Math.abs(x - middle) / 0.36;
  const slope = Math.max(0, 1 - spread) ** 1.4;
  const ripple = 1 + 0.12 * Math.sin(x * 23 + seconds * 5);
  return Math.min(1, slope * ripple * (0.3 + 0.7 * level));
}

/** The character for a cell `depth` (0 to 1) under the surface: thin at the edge, dense inside. */
export function glyphAt(depth: number, random: number) {
  const at = Math.min(1, Math.max(0, depth)) * 0.75 + random * 0.25;
  return RAMP[Math.min(RAMP.length - 1, Math.floor(at * RAMP.length))]!;
}

/** Where a dot is at `progress` (0 to 1) of its flight: up from the mound, then over into the word. */
export function flightAt({ from, to }: Pick<Dot, "from" | "to">, progress: number): Point {
  const t = progress * progress * (3 - 2 * progress);
  const over = { x: from.x + (to.x - from.x) * 0.45, y: Math.min(from.y, to.y) - 6 };
  const along = (a: number, b: number, c: number) => (1 - t) ** 2 * a + 2 * t * (1 - t) * b + t * t * c;
  return { x: along(from.x, over.x, to.x), y: along(from.y, over.y, to.y) };
}

function drawMound(
  ctx: CanvasRenderingContext2D,
  look: MediaPrefs["voiceLook"],
  size: { width: number; height: number },
  level: number,
  seconds: number,
) {
  const columns = Math.floor(size.width / CELL.width);
  const moment = Math.floor(seconds * 9);
  for (let column = 0; column < columns; column++) {
    const x = (column + 0.5) * CELL.width;
    const filled = moundHeight(x / size.width, level, seconds) * ROWS;
    for (let row = 0; row < filled; row++) {
      const y = size.height - (row + 0.5) * CELL.height;
      const depth = (filled - row) / 3;
      const random = noise(column, row, moment);
      if (look === "characters") {
        ctx.globalAlpha = Math.min(1, 0.35 + depth * 0.65) * (0.7 + random * 0.3);
        ctx.fillText(glyphAt(depth, random), x, y);
        continue;
      }
      const bright = random < 0.2 + depth * 0.35;
      ctx.globalAlpha = bright ? 1 : 0.35;
      ctx.beginPath();
      ctx.arc(x, y, bright ? 1.9 : 1, 0, Math.PI * 2);
      ctx.fill();
    }
  }
}

function drawDots(ctx: CanvasRenderingContext2D, dots: Dot[], now: number) {
  for (const dot of dots) {
    const progress = (now - dot.start) / FLIGHT;
    if (progress < 0) continue;
    const { x, y } = flightAt(dot, progress);
    ctx.globalAlpha = Math.min(1, (1 - progress) * 4);
    ctx.beginPath();
    ctx.arc(x, y, 1.1, 0, Math.PI * 2);
    ctx.fill();
  }
}

const still = () => document.documentElement.dataset.reducedMotion === "true";

/** Fills its positioned parent. `words` are the ones the parent shows, each in an element with `data-word`. */
export function VoiceMound({ look, level, words }: { look: MediaPrefs["voiceLook"]; level: number; words: string[] }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const heard = useRef(level);
  heard.current = level;
  const dots = useRef<Dot[]>([]);
  const placed = useRef<string[]>([]);

  useLayoutEffect(() => {
    const before = placed.current;
    placed.current = words;
    if (still()) return;
    const box = canvas.current!.getBoundingClientRect();
    const shown = canvas.current!.parentElement!.querySelectorAll("[data-word]");
    const now = performance.now();
    words.forEach((word, index) => {
      if (word === before[index]) return;
      const target = shown[index]!.getBoundingClientRect();
      for (let i = 0; i < DOTS_PER_WORD; i++) {
        const x = 0.35 + Math.random() * 0.3;
        const top = moundHeight(x, heard.current, now / 1000) * ROWS * CELL.height;
        dots.current.push({
          from: { x: x * box.width, y: box.height - top },
          to: {
            x: target.left - box.left + Math.random() * target.width,
            y: target.top - box.top + target.height * (0.25 + Math.random() * 0.5),
          },
          start: now + Math.random() * 260,
        });
      }
    });
    dots.current = dots.current.slice(-MAX_DOTS);
  }, [words]);

  useEffect(() => {
    const own = canvas.current!;
    const ctx = own.getContext("2d")!;
    const style = getComputedStyle(own);
    let shown = 0;
    let frame = 0;
    const draw = (now: number) => {
      const calm = still();
      const size = { width: own.clientWidth, height: own.clientHeight };
      const width = Math.round(size.width * devicePixelRatio);
      const height = Math.round(size.height * devicePixelRatio);
      if (own.width !== width) own.width = width;
      if (own.height !== height) own.height = height;
      ctx.setTransform(devicePixelRatio, 0, 0, devicePixelRatio, 0, 0);
      ctx.clearRect(0, 0, size.width, size.height);
      ctx.fillStyle = style.color;
      ctx.font = `8px ${style.fontFamily}`;
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      shown += (heard.current - shown) * 0.14;
      drawMound(ctx, look, size, calm ? 0.5 : shown, calm ? 0 : now / 1000);
      dots.current = calm ? [] : dots.current.filter((dot) => now - dot.start < FLIGHT);
      drawDots(ctx, dots.current, now);
      frame = requestAnimationFrame(draw);
    };
    frame = requestAnimationFrame(draw);
    return () => cancelAnimationFrame(frame);
  }, [look]);

  return <canvas ref={canvas} aria-hidden data-look={look} className="voice-mound" />;
}
