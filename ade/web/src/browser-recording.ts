import { invoke } from "@tauri-apps/api/core";
import { browserCapture, type BrowserKey } from "./browser-ipc";
import { isMac } from "./browser-keys";
import { captureFile } from "./browser-capture";
import { translate } from "./internationalization";
import { webmBytes, webmCluster, webmHead } from "./browser-webm";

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
  if (!blob.size) throw new Error(translate("The browser produced no video data."));
  if (blob.size > 64 * 1024 * 1024) throw new Error(translate("The recording exceeds 64 MiB."));
  return save(new Uint8Array(await blob.arrayBuffer()));
}

/** How long a stopped recording waits for its first encoded picture. */
const FIRST_DATA_MS = 5000;
const WEBM = "video/webm;codecs=vp8";
const BITRATE = 4_000_000;

type Encoder = { state: string; stop: () => void; picture?: () => void };
type Heard = { data: (blob: Blob) => void; failed: () => void; done: () => void };

function mediaRecorder(stream: MediaStream, heard: Heard): Encoder {
  const recorder = new MediaRecorder(stream, { mimeType: WEBM, videoBitsPerSecond: BITRATE });
  recorder.ondataavailable = (event) => heard.data(event.data);
  recorder.onerror = heard.failed;
  recorder.onstop = heard.done;
  recorder.start(500);
  return recorder;
}

/** WebKitGTK on Ubuntu records only MP4 but encodes VP8, so its pictures are put in a WebM here. */
function vp8Encoder(canvas: HTMLCanvasElement, chunks: Blob[], heard: Heard): Encoder {
  const { width, height } = canvas;
  let pictures = 0;
  const encoder = new VideoEncoder({ output: (chunk) => heard.data(webmCluster(chunk)), error: heard.failed });
  encoder.configure({ codec: "vp8", width, height, bitrate: BITRATE, latencyMode: "realtime" });
  heard.data(webmHead(width, height));
  const began = performance.now();
  const self = {
    state: "recording",
    picture() {
      const picture = new VideoFrame(canvas, { timestamp: Math.round((performance.now() - began) * 1000) });
      encoder.encode(picture, { keyFrame: pictures++ % 50 === 0 });
      picture.close();
    },
    stop() {
      self.state = "inactive";
      // The last picture shows until the end.
      self.picture();
      const lasts = performance.now() - began;
      encoder.flush().then(() => {
        // WebKitGTK stops a film early that does not say how long it is.
        chunks[0] = webmHead(width, height, { lasts, bytes: webmBytes(chunks) });
        heard.done();
      }, heard.failed);
    },
  };
  return self;
}

// One request at a time. Never queue screenshots behind a busy or navigating tab.
export function recordTab(
  id: string,
  opts: Options,
  progress: (frames: number, elapsed: number) => void,
  { limit = 60 * 1024 * 1024, save }: { limit?: number; save?: Save } = {},
) {
  const canvas = document.createElement("canvas");
  const ctx = canvas.getContext("2d", { alpha: false });
  const records = !!canvas.captureStream && typeof MediaRecorder !== "undefined" && MediaRecorder.isTypeSupported(WEBM);
  if (!ctx || (!records && typeof VideoEncoder === "undefined"))
    throw new Error(translate("WebM recording is unavailable in this browser."));
  let frames = 0,
    bytes = 0,
    failures = 0,
    started = 0,
    stop = false,
    timer: number | undefined;
  let shortcut = "",
    until = 0,
    told = true;
  const chunks: Blob[] = [];
  let recorder: Encoder | undefined;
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
      close = () => {};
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
        const heard = {
          data: (blob: Blob) => {
            if (!blob.size) return;
            chunks.push(blob);
            bytes += blob.size;
            if (stop) close();
            else if (bytes >= limit) halt();
          },
          failed: () => {
            failure ??= new Error(translate("Video encoding failed."));
            halt(failure);
            finish();
          },
          done: finish,
        };
        if (records) recorder = mediaRecorder((stream = canvas.captureStream(opts.fps)), heard);
        else recorder = vp8Encoder(canvas, chunks, heard);
        started = performance.now();
      }
      const scale = Math.min(canvas.width / bitmap.width, canvas.height / bitmap.height);
      const w = bitmap.width * scale,
        h = bitmap.height * scale;
      ctx.fillStyle = "black";
      ctx.fillRect(0, 0, canvas.width, canvas.height);
      ctx.drawImage(bitmap, (canvas.width - w) / 2, (canvas.height - h) / 2, w, h);
      // On a slow computer the next picture comes after `until`: each shortcut is on one at least.
      drawOverlay(ctx, point, opts, !told || performance.now() < until ? shortcut : "", w, h);
      told = true;
      recorder!.picture?.();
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
      told = false;
    },
    saved: ended.then(() => {
      if (failure) throw failure;
      return saveVideo(chunks, frames, save);
    }),
  };
}
