import { invoke } from "@tauri-apps/api/core";
import { browserCapture, type BrowserKey } from "./browser-ipc";
import { isMac } from "./browser-keys";
import { captureFile } from "./browser-capture";

export type Options = { fps: number; cursor: boolean; clicks: boolean; shortcuts: boolean };
type Point = [number, number];
type Pointer = { point: Point | null; click: Point | null };
const pointer = (id: string, active: boolean) => invoke<Pointer | null>("browser_record_pointer", { id, active });
export const revealRecording = (path: string) => invoke<void>("reveal_browser_recording", { path });
export function shortcutLabel(key: BrowserKey, mac: boolean) {
  const mod = mac ? "⌘" : "Ctrl+";
  const labels: Record<BrowserKey, string> = {
    find: mod + "F",
    address: mod + "L",
    reload: mod + "R",
    hardReload: mod + (mac ? "⇧" : "Shift+") + "R",
    zoomIn: mod + "+",
    zoomOut: mod + "−",
    zoomReset: mod + "0",
    toggle: mod + (mac ? "⇧" : "Shift+") + "J",
    back: mac ? "⌘[" : "Alt+←",
    forward: mac ? "⌘]" : "Alt+→",
    focusNext: "F6",
    focusPrevious: "Shift+F6",
  };
  return labels[key];
}

export function videoSize(width: number, height: number) {
  const scale = Math.min(1, 1920 / width, 1080 / height);
  return [Math.max(2, Math.floor((width * scale) / 2) * 2), Math.max(2, Math.floor((height * scale) / 2) * 2)] as const;
}

export function drawOverlay(
  ctx: CanvasRenderingContext2D,
  p: Pointer | null,
  opts: Options,
  label: string,
  w: number,
  h: number,
) {
  ctx.save();
  ctx.translate((ctx.canvas.width - w) / 2, (ctx.canvas.height - h) / 2);
  if (opts.clicks && p?.click) {
    ctx.beginPath();
    ctx.arc(w * p.click[0], h * p.click[1], 19, 0, Math.PI * 2);
    ctx.fillStyle = "rgba(45,133,255,.35)";
    ctx.fill();
    ctx.strokeStyle = "white";
    ctx.lineWidth = 2;
    ctx.stroke();
  }
  if (opts.cursor && p?.point) {
    ctx.save();
    ctx.translate(w * p.point[0], h * p.point[1]);
    const arrow = new Path2D("M0 0 L0 21 L5 16 L9 24 L13 22 L9 14 L16 14 Z");
    ctx.fillStyle = "#151515";
    ctx.strokeStyle = "white";
    ctx.lineWidth = 2;
    ctx.stroke(arrow);
    ctx.fill(arrow);
    ctx.restore();
  }
  if (opts.shortcuts && label) {
    ctx.font = "bold 20px system-ui";
    const width = ctx.measureText(label).width + 32;
    ctx.fillStyle = "rgba(0,0,0,.8)";
    ctx.beginPath();
    ctx.roundRect((w - width) / 2, h - 68, width, 42, 10);
    ctx.fill();
    ctx.fillStyle = "white";
    ctx.textAlign = "center";
    ctx.fillText(label, w / 2, h - 40);
  }
  ctx.restore();
}

type Save = (video: Uint8Array) => Promise<string>;
const saveDownload: Save = (video) => invoke<string>("save_browser_recording", video);
export async function saveVideo(chunks: Blob[], frames: number, save = saveDownload) {
  if (!frames) return null;
  const blob = new Blob(chunks, { type: "video/webm" });
  if (!blob.size) throw new Error("The browser produced no video data.");
  if (blob.size > 64 * 1024 * 1024) throw new Error("The recording exceeds 64 MiB.");
  return save(new Uint8Array(await blob.arrayBuffer()));
}

/** How long a stopped recording waits for its first encoded picture. */
const FIRST_DATA_MS = 5000;

// One request at a time. Never queue screenshots behind a busy or navigating tab.
export function recordTab(
  id: string,
  opts: Options,
  progress: (frames: number, elapsed: number) => void,
  { limit = 60 * 1024 * 1024, save }: { limit?: number; save?: Save } = {},
) {
  const canvas = document.createElement("canvas");
  const ctx = canvas.getContext("2d", { alpha: false });
  if (
    !ctx ||
    !canvas.captureStream ||
    typeof MediaRecorder === "undefined" ||
    !MediaRecorder.isTypeSupported("video/webm;codecs=vp8")
  )
    throw new Error("WebM recording is unavailable in this browser.");
  let frames = 0,
    bytes = 0,
    failures = 0,
    started = 0,
    stop = false,
    timer: number | undefined;
  let shortcut = "",
    until = 0;
  const chunks: Blob[] = [];
  let recorder: MediaRecorder | undefined;
  let stream: MediaStream | undefined;
  let failure: unknown;
  let finish!: () => void;
  const ended = new Promise<void>((resolve) => {
    finish = resolve;
  });
  const trackPointer = opts.cursor || opts.clicks;
  let close = () => {};
  const halt = (error?: unknown) => {
    if (stop) return;
    stop = true;
    failure = error;
    clearTimeout(timer);
    if (trackPointer) void pointer(id, false).catch(() => {});
    let repaint: number | undefined;
    let giveUp: number | undefined;
    close = () => {
      clearInterval(repaint);
      clearTimeout(giveUp);
      if (recorder?.state === "recording") recorder.stop();
      else finish();
      stream?.getTracks().forEach((track) => track.stop());
    };
    if (bytes || error || recorder?.state !== "recording") return close();
    // On a slow computer the first picture is drawn but not encoded yet. The stream takes a picture only when the
    // canvas is painted, so it is painted again until the encoder has one.
    repaint = window.setInterval(() => ctx.drawImage(canvas, 0, 0), 100);
    giveUp = window.setTimeout(() => close(), FIRST_DATA_MS);
  };
  const tick = async () => {
    const before = performance.now();
    let bitmap: ImageBitmap | undefined;
    try {
      const [shot, point] = await Promise.all([
        browserCapture(id),
        trackPointer ? pointer(id, true).catch(() => null) : null,
      ]);
      if (stop) return;
      bitmap = await createImageBitmap(captureFile(shot));
      if (stop) return;
      if (!frames) {
        [canvas.width, canvas.height] = videoSize(bitmap.width, bitmap.height);
        stream = canvas.captureStream(opts.fps);
        recorder = new MediaRecorder(stream, { mimeType: "video/webm;codecs=vp8", videoBitsPerSecond: 4_000_000 });
        recorder.ondataavailable = (event) => {
          if (event.data.size) {
            chunks.push(event.data);
            bytes += event.data.size;
          }
          if (stop && event.data.size) close();
          else if (bytes >= limit) halt();
        };
        recorder.onerror = () => halt(new Error("Video encoding failed."));
        recorder.onstop = finish;
        recorder.start(500);
        started = performance.now();
      }
      const scale = Math.min(canvas.width / bitmap.width, canvas.height / bitmap.height);
      const w = bitmap.width * scale,
        h = bitmap.height * scale;
      ctx.fillStyle = "black";
      ctx.fillRect(0, 0, canvas.width, canvas.height);
      ctx.drawImage(bitmap, (canvas.width - w) / 2, (canvas.height - h) / 2, w, h);
      drawOverlay(ctx, point, opts, performance.now() < until ? shortcut : "", w, h);
      failures = 0;
      progress(++frames, performance.now() - started);
    } catch (error) {
      if (!frames) halt(error);
      else if (++failures >= 3) halt();
    } finally {
      bitmap?.close();
    }
    if (!stop)
      timer = window.setTimeout(() => void tick(), Math.max(0, 1000 / opts.fps - (performance.now() - before)));
  };
  void tick();
  return {
    stop: () => halt(),
    key: (key: BrowserKey) => {
      shortcut = shortcutLabel(key, isMac());
      until = performance.now() + 1200;
    },
    saved: ended.then(() => {
      if (failure) throw failure;
      return saveVideo(chunks, frames, save);
    }),
  };
}
