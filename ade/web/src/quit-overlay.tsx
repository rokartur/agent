import { useEffect, useRef } from "react";
import { useTranslation, type Translate } from "./internationalization";

/** How long cmd-q is held to quit. */
export const QUIT_HOLD_MS = 1200;
/** A full sweep once the key is let go, or once quitting has begun. */
const SWEEP_MS = 260;

const CELL = 6;
const SCATTER = 14;
const WOBBLE = 3;
export const GLOW = 12;

export type QuitHint = { phase: "hold" | "twice" | "closing"; shortcut: string };

const noise = (x: number, y: number) => {
  const wave = Math.sin(x * 127.1 + y * 311.7) * 43758.5453;
  return wave - Math.floor(wave);
};

/** Where the front is: before the first column at progress 0, and at 1 far enough for the last one to be bare. */
export const frontAt = (progress: number, columns: number) =>
  progress * (columns + SCATTER + 2 * WOBBLE + GLOW) - WOBBLE;

/** How many cells the front is past this one. */
export function passed(x: number, y: number, front: number, seconds: number) {
  return front - x - noise(x, y) * SCATTER - Math.sin(y * 0.16 + seconds * 3) * WOBBLE;
}

function paint(canvas: HTMLCanvasElement, progress: number, seconds: number) {
  // Setting the size also clears the canvas.
  canvas.width = innerWidth;
  canvas.height = innerHeight;
  const context = canvas.getContext("2d");
  if (!context) return;
  const theme = getComputedStyle(document.documentElement);
  const background = theme.getPropertyValue("--background");
  const accent = theme.getPropertyValue("--system-accent");
  context.fillStyle = background;
  if (document.documentElement.dataset["reducedMotion"] === "true") {
    context.globalAlpha = progress;
    context.fillRect(0, 0, canvas.width, canvas.height);
    return;
  }
  const columns = Math.ceil(canvas.width / CELL);
  const rows = Math.ceil(canvas.height / CELL);
  const front = frontAt(progress, columns);
  // Only the columns near the front are drawn cell by cell: all of a 2560 px window took up to 26 ms a frame.
  const bare = Math.max(0, Math.floor(front - SCATTER - WOBBLE - GLOW));
  context.fillRect(0, 0, bare * CELL, canvas.height);
  for (let x = bare; x < Math.min(columns, front + WOBBLE); x++) {
    for (let y = 0; y < rows; y++) {
      const depth = passed(x, y, front, seconds);
      if (depth <= 0) continue;
      context.globalAlpha = 1;
      context.fillStyle = background;
      context.fillRect(x * CELL, y * CELL, CELL, CELL);
      if (depth >= GLOW) continue;
      context.globalAlpha = 1 - depth / GLOW;
      context.fillStyle = accent;
      context.fillRect(x * CELL + 1, y * CELL + 1, CELL - 2, CELL - 2);
    }
  }
}

/** Progress per millisecond. */
function speedOf(phase: QuitHint["phase"] | undefined) {
  if (!phase) return -1 / SWEEP_MS;
  if (phase === "closing") return 1 / SWEEP_MS;
  return 1 / QUIT_HOLD_MS;
}

function textOf({ phase, shortcut }: QuitHint, t: Translate) {
  if (phase === "closing") return t("Closing Agent");
  if (phase === "twice") return t("Press {shortcut} again to quit.", { shortcut });
  return t("Keep holding {shortcut} or press it twice to quit.", { shortcut });
}

/** The window is the progress bar: a front of cells erases it while the key is held and gives it back on release. */
export function QuitOverlay({ hint }: { hint: QuitHint | null }) {
  const t = useTranslation();
  const canvas = useRef<HTMLCanvasElement>(null);
  const progress = useRef(0);
  const phase = hint?.phase;
  useEffect(() => {
    const element = canvas.current;
    if (!element) return;
    const speed = speedOf(phase);
    let last = performance.now();
    let frame = 0;
    const draw = () => {
      const now = performance.now();
      progress.current = Math.min(1, Math.max(0, progress.current + (now - last) * speed));
      last = now;
      if (!phase && progress.current === 0) {
        element.width = 0;
        return;
      }
      paint(element, progress.current, now / 1000);
      frame = requestAnimationFrame(draw);
    };
    draw();
    return () => cancelAnimationFrame(frame);
  }, [phase]);
  return (
    <>
      <canvas
        ref={canvas}
        width={0}
        aria-hidden="true"
        className="pointer-events-none fixed inset-0 z-100 size-full [image-rendering:pixelated]"
      />
      {hint && (
        <div
          role="alertdialog"
          aria-label={t("Quitting")}
          className="fixed inset-0 z-100 flex items-center justify-center"
        >
          <p className="rounded-full border border-border bg-surface-raised px-4 py-2 text-sm shadow-floating">
            {textOf(hint, t)}
          </p>
        </div>
      )}
    </>
  );
}
