import "@xterm/xterm/css/xterm.css";
import { WebglAddon } from "@xterm/addon-webgl";
import { Terminal } from "@xterm/xterm";
import { useQuery } from "@tanstack/react-query";
import { closeTerminal, finishBench, mark, openTerminal, writeTerminal } from "./ipc";
import { frameIntervals, percentile } from "./streams";

const OPTIONS = {
  fontSize: 13,
  cols: 120,
  rows: 40,
  scrollback: 6_000,
  vtExtensions: { kittyKeyboard: true },
};
const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

// 10 MB/s of colored compiler lines for 5 s.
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
import os, tty
tty.setraw(0)
os.write(1, b"ready")
while True:
    c = os.read(0, 1)
    if not c:
        break
    os.write(1, c)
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

async function attach(term: Terminal, command: string[]) {
  const id = nextId++;
  let bytes = 0;
  let lastByte = 0;
  let finish!: (how: string) => void;
  const exited = new Promise<string>((resolve) => {
    finish = resolve;
  });
  await openTerminal(
    id,
    command,
    null,
    OPTIONS.cols,
    OPTIONS.rows,
    (output) => {
      bytes += output.byteLength;
      lastByte = performance.now();
      term.write(new Uint8Array(output));
    },
    finish,
    undefined,
    undefined,
    undefined,
    // A tab's output also goes to disk, so its cost is in the numbers.
    { tab: `bench-${id}`, restore: false },
  );
  return { id, exited, bytes: () => bytes, lastByte: () => lastByte };
}

async function flood(shown: HTMLElement) {
  const { term, element } = open(shown);
  const frames = frameIntervals();
  const started = performance.now();
  const pty = await attach(term, ["python3", "-u", "-c", FLOOD]);
  try {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const timeout = new Promise<never>((_, reject) => {
      timer = setTimeout(() => reject(new Error("flood producer timed out")), 30_000);
    });
    const how = await Promise.race([pty.exited, timeout]).finally(() => clearTimeout(timer));
    if (how !== "Exited with code 0." || !pty.bytes()) throw new Error(`flood producer: ${how} (${pty.bytes()} bytes)`);
    await new Promise<void>((resolve) => term.write("", resolve));
    return {
      flood_frame_p95_ms: percentile(frames.stop(), 95),
      flood_mb_per_s: pty.bytes() / 1e6 / ((pty.lastByte() - started) / 1000),
    };
  } finally {
    frames.stop();
    await closeTerminal(pty.id);
    term.dispose();
    element.remove();
  }
}

/** xterm fires onRender after drawing. Match the buffer too, so another row redraw cannot acknowledge this key. */
function rendered(term: Terminal, matches: () => boolean) {
  return new Promise<number>((resolve, reject) => {
    const listener = term.onRender(() => {
      if (!matches()) return;
      clearTimeout(timer);
      listener.dispose();
      resolve(performance.now());
    });
    const timer = setTimeout(() => {
      listener.dispose();
      reject(new Error("the terminal did not render the expected echo within 5 seconds"));
    }, 5_000);
  });
}

async function echo(shown: HTMLElement) {
  const { term, element } = open(shown);
  const buffer = term.buffer.active;
  const line = () => buffer.getLine(buffer.baseY + buffer.cursorY);
  const ready = rendered(term, () => line()?.translateToString(true) === "ready");
  const [pty] = await Promise.all([attach(term, ["python3", "-u", "-c", ECHO]), ready]);
  try {
    const times: number[] = [];
    for (let n = 0; n < 200; n++) {
      const key = n % 2 ? "b" : "a";
      const painted = rendered(
        term,
        () =>
          line()
            ?.getCell(buffer.cursorX - 1)
            ?.getChars() === key,
      );
      const typed = performance.now();
      const [, at] = await Promise.all([writeTerminal(pty.id, key), painted]);
      times.push(at - typed);
      await sleep(30 + ((n * 7) % 17));
    }
    return { echo_p95_ms: percentile(times, 95) };
  } finally {
    await closeTerminal(pty.id);
    term.dispose();
    element.remove();
  }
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
