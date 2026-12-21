// Runs the app once in a bench mode and prints its metrics as one JSON line. CPU time and RSS are summed over the
// app's process tree (CEF's browser, GPU, renderer and utility processes) without its fake agents. macOS only, as
// scripts/bench.sh is. ADE_BENCH_SLOW_FRAME_MS=<ms> makes each frame of the page that much slower, to see a budget fail.
// Usage: bun bench/run.ts <app executable> streams|terminal
const [exe, bench] = process.argv.slice(2);
if (!exe || (bench !== "streams" && bench !== "terminal"))
  throw new Error("usage: bun bench/run.ts <app executable> streams|terminal");
const slowFrameMs = Number(process.env.ADE_BENCH_SLOW_FRAME_MS ?? 0);
const DEBUGGING_PORT = 9334;

type Proc = { pid: number; ppid: number; rssMb: number; cpuS: number; fakeAgent: boolean };

function processes(): Proc[] {
  const out = Bun.spawnSync(["ps", "-A", "-o", "pid=,ppid=,rss=,time=,args="]).stdout.toString();
  return out
    .trim()
    .split("\n")
    .map((line) => {
      const [pid, ppid, rss, time = "", ...args] = line.trim().split(/\s+/);
      let cpuS = 0;
      for (const part of time.split(":")) cpuS = cpuS * 60 + Number(part);
      return {
        pid: Number(pid),
        ppid: Number(ppid),
        rssMb: Number(rss) / 1024,
        cpuS,
        fakeAgent: args.includes("--fake-agent"),
      };
    });
}

function tree(root: number) {
  const all = processes();
  const pids = new Set([root]);
  for (let grew = true; grew;) {
    grew = false;
    for (const proc of all) {
      if (pids.has(proc.ppid) && !pids.has(proc.pid) && !proc.fakeAgent) {
        pids.add(proc.pid);
        grew = true;
      }
    }
  }
  const mine = all.filter((proc) => pids.has(proc.pid));
  return {
    rssMb: mine.reduce((sum, proc) => sum + proc.rssMb, 0),
    cpu: new Map(mine.map((proc) => [proc.pid, proc.cpuS])),
  };
}

// A process that exited between two samples drops out of the later one, so each pid counts its own growth, and one
// new since the first sample counts whole.
function cpuBetween(from: ReturnType<typeof tree>, to: ReturnType<typeof tree>) {
  let total = 0;
  for (const [pid, cpuS] of to.cpu) total += cpuS - (from.cpu.get(pid) ?? 0);
  return total;
}

/** Makes every frame of the page spend `ms` on its main thread, through CDP. */
async function slowFrames(ms: number) {
  const targets: { type: string; webSocketDebuggerUrl: string }[] = await (
    await fetch(`http://127.0.0.1:${DEBUGGING_PORT}/json/list`)
  ).json();
  const page = targets.find((target) => target.type === "page");
  if (!page) throw new Error("no page target to slow");
  const socket = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((resolve) => socket.addEventListener("open", resolve, { once: true }));
  const answered = new Promise((resolve) => socket.addEventListener("message", resolve, { once: true }));
  const burn = `(function burn() { const end = performance.now() + ${ms}; while (performance.now() < end); requestAnimationFrame(burn); })()`;
  socket.send(JSON.stringify({ id: 1, method: "Runtime.evaluate", params: { expression: burn } }));
  await answered;
  socket.close();
}

const args = [`--bench-${bench}`, ...(slowFrameMs ? [`--remote-debugging-port=${DEBUGGING_PORT}`] : [])];
const app = Bun.spawn([exe, ...args], { stdout: "pipe", stderr: "ignore" });
const marks = new Map<string, number>();
const samples = new Map<string, ReturnType<typeof tree>>();
let report: Record<string, unknown> = {};
let peakRssMb = 0;
let streaming = false;
const sampler = setInterval(() => {
  if (streaming) peakRssMb = Math.max(peakRssMb, tree(app.pid).rssMb);
}, 250);

// A locked display can stop requestAnimationFrame entirely. Never treat a
// missing sample as a fast frame or leave the benchmark running indefinitely.
let timedOut = false;
const deadline = setTimeout(() => {
  timedOut = true;
  app.kill("SIGKILL");
}, 120_000);
try {
  let buffer = "";
  for await (const chunk of app.stdout.pipeThrough(new TextDecoderStream())) {
    buffer += chunk;
    const lines = buffer.split("\n");
    buffer = lines.pop() ?? "";
    for (const line of lines) {
      if (!line.startsWith("{")) continue;
      const message = JSON.parse(line);
      if (message.report) report = message.report;
      if (!message.mark) continue;
      marks.set(message.mark, message.at);
      samples.set(message.mark, tree(app.pid));
      if (message.mark === "ready" && slowFrameMs) await slowFrames(slowFrameMs);
      if (message.mark === "stream_start") streaming = true;
      if (message.mark === "stream_end") streaming = false;
    }
  }
  await app.exited;
  if (timedOut) throw new Error("Benchmark timed out after 120 seconds. Check that the display is unlocked.");
  if (app.exitCode !== 0) throw new Error("Benchmark process failed: " + (app.signalCode ?? app.exitCode));
} finally {
  clearTimeout(deadline);
  clearInterval(sampler);
  if (app.exitCode === null && app.signalCode === null) app.kill("SIGKILL");
}
if (report.error) throw new Error(`the bench page failed: ${report.error}`);
const p95 = bench === "streams" ? report.frame_p95_ms : report.flood_frame_p95_ms;
if (typeof p95 !== "number" || !Number.isFinite(p95) || p95 <= 0) {
  throw new Error("No usable frame samples. Check that the display is unlocked.");
}
// CEF's helpers outlive the browser process; a launch before they exit finds the profile locked and aborts.
const helpers = new Set([...samples.values()].flatMap((sample) => [...sample.cpu.keys()]));
const drainUntil = performance.now() + 30_000;
while (processes().some((proc) => helpers.has(proc.pid))) {
  if (performance.now() > drainUntil) throw new Error("Benchmark helpers are still running after 30 seconds.");
  await Bun.sleep(250);
}

/** The sample at mark `name`; a bench page that never reached it ends the run here. */
function sample(name: string) {
  const found = samples.get(name);
  const at = marks.get(name);
  if (!found || at === undefined) throw new Error(`the bench page never marked ${name}`);
  return { ...found, at };
}

const perMinute = (from: string, to: string) =>
  (cpuBetween(sample(from), sample(to)) * 60_000) / (sample(to).at - sample(from).at);
const metrics =
  bench === "streams"
    ? {
        idle_cpu_s: perMinute("idle_start", "idle_end"),
        stream_p95_ms: report.frame_p95_ms,
        stream_rss_mb: peakRssMb,
        stream_cpu_s: cpuBetween(sample("stream_start"), sample("stream_end")),
      }
    : {
        term_p95_ms: report.flood_frame_p95_ms,
        flood_mb_per_s: report.flood_mb_per_s,
        echo_p95_ms: report.echo_p95_ms,
        terms_rss_mb: sample("terminals_full").rssMb,
      };
console.log(JSON.stringify(metrics));
