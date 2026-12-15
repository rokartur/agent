import "@xterm/xterm/css/xterm.css";
import { WebglAddon } from "@xterm/addon-webgl";
import { Terminal } from "@xterm/xterm";
import { useQuery } from "@tanstack/react-query";
import { closeTerminal, finishBench, mark, openTerminal, writeTerminal } from "./ipc";
import { frameIntervals, percentile } from "./streams";

const OPTIONS = { fontSize: 13, cols: 120, rows: 40, scrollback: 6_000 };
const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

// 10 MB/s of colored compiler lines for 5 s, as the gpui app's `--bench-terminal` prints.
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

/** `--bench-terminal`: the terminal budgets of ADR 0008, measured with the terminal #495 picked. */
export function TerminalBench() {
  const run = useQuery({ queryKey: ["terminal-bench"], queryFn: runBench, staleTime: Infinity, retry: false });
  return (
    <main className="bg-background text-foreground">
      <p role="status">{run.isError ? String(run.error) : run.isSuccess ? "done" : "running"}</p>
      <div id="shown" className="h-[640px] w-[1000px]" />
      <div id="hidden" className="absolute -left-[10000px]" />
    </main>
  );
}

let nextId = 1;

function open(parent: HTMLElement) {
  const element = document.createElement("div");
  element.className = "h-[640px] w-[1000px]";
  parent.appendChild(element);
  const term = new Terminal(OPTIONS);
  term.open(element);
  term.loadAddon(new WebglAddon());
  return { term, element };
}

/** Runs `command` in terminal `term`; `painted` runs in the frame after each output message is written. */
async function attach(term: Terminal, command: string[], painted?: () => void) {
  const id = nextId++;
  const received: number[] = [];
  let bytes = 0;
  await openTerminal(id, command, null, OPTIONS.cols, OPTIONS.rows, (output) => {
    received.push(performance.now());
    bytes += output.byteLength;
    term.write(new Uint8Array(output));
    if (painted) requestAnimationFrame(painted);
  });
  return { id, received, bytes: () => bytes };
}

async function flood(shown: HTMLElement) {
  const { term, element } = open(shown);
  const frames = frameIntervals();
  const started = performance.now();
  const { id, received, bytes } = await attach(term, ["python3", "-u", "-c", FLOOD]);
  // The program prints for 5 s; then the stream stops and the last chunk paints.
  while (performance.now() - started < 5_000 || performance.now() - (received.at(-1) ?? 0) < 500) await sleep(100);
  const lastByte = received.at(-1) ?? started;
  await new Promise<void>((resolve) => term.write("", resolve));
  const intervals = frames.stop();
  await closeTerminal(id);
  term.dispose();
  element.remove();
  return {
    flood_frame_p95_ms: percentile(intervals, 95),
    flood_mb_per_s: bytes() / 1e6 / ((lastByte - started) / 1000),
  };
}

async function echo(shown: HTMLElement) {
  const { term, element } = open(shown);
  let onPainted = () => {};
  const { id } = await attach(term, ["python3", "-u", "-c", ECHO], () => onPainted());
  await sleep(1_000);
  const times: number[] = [];
  for (let n = 0; n < 200; n++) {
    const painted = new Promise<number>((resolve) => {
      onPainted = () => resolve(performance.now());
    });
    const typed = performance.now();
    await writeTerminal(id, "a");
    times.push((await painted) - typed);
    await sleep(30);
  }
  await closeTerminal(id);
  term.dispose();
  element.remove();
  return { echo_p95_ms: percentile(times, 95) };
}

/** 16 terminals of 6,000 compiler lines, one shown; `bench/run.ts` samples the RSS at the mark. */
async function sixteen(shown: HTMLElement, hidden: HTMLElement) {
  const lines: string[] = [];
  for (let n = 0; n < 6_000; n++) {
    lines.push(
      n % 7 === 0
        ? `\x1b[1;33mwarning\x1b[0m: unused variable: \`x${n}\`\r\n  \x1b[1;34m-->\x1b[0m src/module_${n}.rs:${n % 300}:5\r\n`
        : `\x1b[1;32m   Compiling\x1b[0m crate-${n} v0.1.${n % 50} (/work/crates/crate-${n})\r\n`,
    );
  }
  const output = lines.join("");
  for (let n = 0; n < 16; n++) {
    const { term } = open(n === 0 ? shown : hidden);
    await new Promise<void>((resolve) => term.write(output, resolve));
  }
  await sleep(3_000);
  await mark("terminals_full");
}

async function runBench() {
  const shown = document.getElementById("shown")!;
  const hidden = document.getElementById("hidden")!;
  try {
    await sleep(2_000);
    const report = { ...(await flood(shown)), ...(await echo(shown)) };
    await sixteen(shown, hidden);
    await finishBench(report);
  } catch (error) {
    await finishBench({ error: String(error) });
    throw error;
  }
  return null;
}
