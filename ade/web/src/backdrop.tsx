// The picture behind an empty session, chosen in Settings → Appearance. A worker draws it for the size of its pane, and
// the canvas paints it in the theme's own text color, one pixel to a cell, so a change of theme only paints it again.
import { useLayoutEffect, useRef } from "react";
import { useAppearance } from "./appearance";
import type { SceneId, SceneReply, SceneRequest } from "./backdrops";
import { onThemePainted } from "./theme";

/** The side of a cell in CSS pixels, before it is rounded to whole pixels of the display. */
const CELL = 1.5;
/** How many pictures are kept: every preview of the settings, and a few sessions. */
const KEPT = 24;

const keyOf = ({ scene, columns, rows }: SceneRequest) => `${scene} ${columns} ${rows}`;
const kept = new Map<string, SceneReply>();
const waiting = new Map<string, ((picture: SceneReply | null) => void)[]>();
let worker: Worker | null = null;

function answer(key: string, picture: SceneReply | null) {
  const asked = waiting.get(key);
  waiting.delete(key);
  asked?.forEach((resolve) => resolve(picture));
}

function drawer(): Worker {
  if (worker) return worker;
  const next = new Worker(new URL("./backdrop.worker.ts", import.meta.url), { type: "module" });
  next.onmessage = ({ data }: MessageEvent<SceneReply>) => {
    const key = keyOf(data);
    kept.set(key, data);
    if (kept.size > KEPT) kept.delete(kept.keys().next().value!);
    answer(key, data);
  };
  // A background is worth no message: the session stays plain, and the next one asks a new worker.
  next.onerror = next.onmessageerror = () => {
    next.terminate();
    if (worker === next) worker = null;
    for (const key of waiting.keys()) answer(key, null);
  };
  return (worker = next);
}

function drawn(request: SceneRequest): Promise<SceneReply | null> {
  const key = keyOf(request);
  return new Promise((resolve) => {
    const asked = waiting.get(key);
    if (asked) return void asked.push(resolve);
    waiting.set(key, [resolve]);
    drawer().postMessage(request);
  });
}

/** The picture `scene`, as large as the element it is put in. `cell` is the side of its cells in CSS pixels. */
export function Backdrop({ scene, cell = CELL }: { scene: SceneId; cell?: number }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useLayoutEffect(() => {
    const target = canvas.current!;
    const box = target.parentElement!;
    let shown: SceneReply | null = null;
    let busy = false;
    let gone = false;

    const paint = () => {
      const context = shown && target.getContext("2d");
      if (!shown || !context) return;
      const { columns, rows, cells } = shown;
      if (target.width !== columns) target.width = columns;
      if (target.height !== rows) target.height = rows;
      const image = context.createImageData(columns, rows);
      for (let at = 0; at < cells.length; at++) image.data[at * 4 + 3] = cells[at]!;
      context.putImageData(image, 0, 0);
      context.globalCompositeOperation = "source-in";
      context.fillStyle = getComputedStyle(target).color;
      context.fillRect(0, 0, columns, rows);
      context.globalCompositeOperation = "source-over";
    };
    const show = (picture: SceneReply, side: number) => {
      const style = target.style;
      style.width = `${picture.columns * side}px`;
      style.height = `${picture.rows * side}px`;
      if (picture === shown) return;
      shown = picture;
      paint();
    };
    const draw = () => {
      const ratio = window.devicePixelRatio || 1;
      // Whole pixels of the display, so every cell is as large as the next.
      const side = Math.max(1, Math.round(cell * ratio)) / ratio;
      const columns = Math.ceil(box.clientWidth / side);
      const rows = Math.ceil(box.clientHeight / side);
      if (!columns || !rows) return;
      const request = { scene, columns, rows };
      const ready = kept.get(keyOf(request));
      if (ready) return show(ready, side);
      // One picture at a time: while a window is dragged larger, the sizes it passed through are not drawn.
      if (busy) return;
      busy = true;
      void drawn(request).then((picture) => {
        busy = false;
        if (gone || !picture) return;
        show(picture, side);
        // The element may have another size by now, and even its picture.
        draw();
      });
    };

    draw();
    const observer = new ResizeObserver(draw);
    observer.observe(box);
    // The scale changes when the window moves to another display. A media query only answers for the scale it names.
    let scale: MediaQueryList;
    const watchScale = () => {
      scale = matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`);
      scale.addEventListener("change", rescaled, { once: true });
    };
    const rescaled = () => {
      draw();
      watchScale();
    };
    watchScale();
    const painted = onThemePainted(paint);
    return () => {
      gone = true;
      observer.disconnect();
      scale.removeEventListener("change", rescaled);
      painted();
    };
  }, [scene, cell]);
  return <canvas ref={canvas} width={0} height={0} />;
}

/** The background an empty session has by the settings, behind everything else in the element it is put in. */
export function ChatBackdrop() {
  const { backdrop } = useAppearance().shown;
  if (backdrop === "none") return null;
  return (
    <div className="chat-backdrop" data-backdrop={backdrop} aria-hidden="true">
      <div>
        <Backdrop scene={backdrop} />
      </div>
    </div>
  );
}
