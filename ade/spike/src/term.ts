// #495: the terminal candidates in the spike's window. One run per candidate (`term.html?impl=xterm|ghostty`): a
// flood at 10 MB/s through a PTY, the key-to-painted-echo time, then 16 terminals of 5,000 lines for the RSS.
import { Channel, invoke } from "@tauri-apps/api/core";
import "@xterm/xterm/css/xterm.css";

type Disposable = { dispose(): void };
type Term = {
  open(element: HTMLElement): void;
  write(data: string | Uint8Array, callback?: () => void): void;
  onData(listener: (data: string) => void): Disposable;
  dispose(): void;
};

const impl = new URLSearchParams(location.search).get("impl") ?? "xterm";
const python = navigator.userAgent.includes("Windows") ? "python" : "python3";
const options = { fontSize: 13, cols: 120, rows: 40, scrollback: 5000 };
const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
const mark = (name: string) => invoke("mark", { name });

function percentile(values: number[], p: number) {
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.min(sorted.length - 1, Math.floor((sorted.length * p) / 100))] ?? 0;
}

async function terminalFactory(): Promise<(element: HTMLElement) => Term> {
  if (impl === "ghostty") {
    const ghostty = await import("ghostty-web");
    await ghostty.init();
    return (element) => {
      const term = new ghostty.Terminal(options);
      term.open(element);
      // 0.4.0 throws "offset is out of bounds" on an empty write: a zero-length wasm alloc returns a bogus pointer.
      const write = term.write.bind(term);
      term.write = (data: string | Uint8Array, callback?: () => void) => {
        if (data.length > 0) write(data, callback);
        else if (callback) requestAnimationFrame(callback);
      };
      return term as unknown as Term;
    };
  }
  const { Terminal } = await import("@xterm/xterm");
  const { WebglAddon } = await import("@xterm/addon-webgl");
  return (element) => {
    const term = new Terminal(options);
    term.open(element);
    term.loadAddon(new WebglAddon());
    return term as unknown as Term;
  };
}

let nextId = 1;

/** A terminal on a PTY running `command`. `painted` runs in the frame after each output message is written, the
 * frame both renderers draw it in: ghostty-web 0.4.0 never fires `onRender`. */
function attach(term: Term, command: string[], painted?: () => void) {
  const id = nextId++;
  const output = new Channel<ArrayBuffer>();
  const received: number[] = [];
  const bytesReceived = { total: 0 };
  output.onmessage = (bytes) => {
    received.push(performance.now());
    bytesReceived.total += bytes.byteLength;
    term.write(new Uint8Array(bytes));
    if (painted) requestAnimationFrame(painted);
  };
  term.onData((data) => void invoke("term_write", { id, data }));
  return { id, received, bytesReceived, opened: invoke("term_open", { id, command, cols: options.cols, rows: options.rows, output }) };
}

// 10 MB/s of colored compiler-style lines for 5 s, as `ade --bench-terminal` prints.
const FLOOD = `
import sys, time
line = "\\x1b[1;32m   Compiling\\x1b[0m crate-%05d v0.1.0 (/work/crates/crate) \\x1b[33mwarning\\x1b[0m: unused variable\\r\\n"
chunk = "".join(line % n for n in range(100)).encode()
start = time.time()
sent = 0
while time.time() - start < 5:
    while sent < (time.time() - start) * 10_000_000 and time.time() - start < 5:
        sys.stdout.buffer.write(chunk)
        sent += len(chunk)
    sys.stdout.flush()
    time.sleep(0.005)
`;

const ECHO = `
import sys
while True:
    c = sys.stdin.read(1)
    if not c:
        break
    sys.stdout.write(c)
    sys.stdout.flush()
`;

function compilerLines(count: number) {
  const lines: string[] = [];
  for (let n = 0; n < count; n++) {
    lines.push(
      n % 7 === 0
        ? `\x1b[1;33mwarning\x1b[0m: unused variable: \`x${n}\`\r\n  \x1b[1;34m-->\x1b[0m src/module_${n}.rs:${n % 300}:5\r\n`
        : `\x1b[1;32m   Compiling\x1b[0m crate-${n} v0.1.${n % 50} (/work/crates/crate-${n})\r\n`,
    );
  }
  return lines.join("");
}

async function flood(open: (element: HTMLElement) => Term) {
  const term = open(document.getElementById("shown")!);
  const frames: number[] = [];
  let last = performance.now();
  let running = true;
  const tick = (now: number) => {
    frames.push(now - last);
    last = now;
    if (running) requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
  const started = performance.now();
  const { received, bytesReceived, opened } = attach(term, [python, "-u", "-c", FLOOD]);
  await opened;
  await mark("flood_opened");
  // The program prints for 5 s; then wait for the stream to stop and the last chunk to paint.
  while (performance.now() - started < 5_000 || performance.now() - (received.at(-1) ?? 0) < 500) await sleep(100);
  const lastByte = received.at(-1) ?? 0;
  await mark(`flood_drained_${received.length}`);
  await new Promise<void>((resolve) => term.write("", resolve));
  running = false;
  term.dispose();
  return {
    flood_frame_interval_p50: percentile(frames.slice(1), 50),
    flood_frame_interval_p95: percentile(frames.slice(1), 95),
    flood_frame_interval_max: Math.max(...frames.slice(1)),
    flood_chunks: received.length,
    flood_mb_per_s: bytesReceived.total / 1e6 / ((lastByte - started) / 1000),
    flood_drained_ms_after_last_byte: performance.now() - lastByte,
  };
}

async function echo(open: (element: HTMLElement) => Term) {
  const term = open(document.getElementById("shown")!);
  let onPainted = () => {};
  const { id, opened } = attach(term, [python, "-u", "-c", ECHO], () => onPainted());
  await opened;
  await sleep(1_000);
  const times: number[] = [];
  for (let n = 0; n < 200; n++) {
    const painted = new Promise<number>((resolve) => {
      onPainted = () => resolve(performance.now());
    });
    const typed = performance.now();
    await invoke("term_write", { id, data: "a" });
    times.push((await painted) - typed);
    await sleep(30);
  }
  term.dispose();
  await invoke("term_close", { id });
  return { echo_p50: percentile(times, 50), echo_p95: percentile(times, 95), echo_max: Math.max(...times) };
}

async function rss(open: (element: HTMLElement) => Term) {
  const output = compilerLines(6_000);
  const terms: Term[] = [];
  for (let n = 0; n < 16; n++) {
    const element = document.createElement("div");
    element.className = n === 0 ? "term" : "term hidden";
    (n === 0 ? document.getElementById("shown")! : document.getElementById("hidden")!).appendChild(element);
    const term = open(element);
    await new Promise<void>((resolve) => term.write(output, resolve));
    terms.push(term);
  }
  await sleep(3_000);
  await mark("rss_full");
  await sleep(2_000);
  for (const term of terms.slice(1)) term.dispose();
  await sleep(3_000);
  await mark("rss_one_shown");
}

addEventListener("error", (event) => void mark(`error ${event.message}`));
addEventListener("unhandledrejection", (event) => void mark(`rejection ${event.reason?.stack ?? event.reason}`.replace(/["\\\s]+/g, " ")));

async function main() {
  requestAnimationFrame(() => requestAnimationFrame(() => mark("first_paint")));
  const open = await terminalFactory();
  await sleep(2_000);
  document.getElementById("shown")!.textContent = "";
  await mark("flood_start");
  const floodResult = await flood(open);
  document.getElementById("shown")!.textContent = "";
  await mark("echo_start");
  const echoResult = await echo(open);
  document.getElementById("shown")!.textContent = "";
  await mark("rss_start");
  await rss(open);
  await invoke("report", { json: JSON.stringify({ impl, user_agent: navigator.userAgent, ...floodResult, ...echoResult }) });
  await invoke("quit");
}

void main();
