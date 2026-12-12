// Runs the spike app once and prints its measurements as JSON: start to first paint, idle CPU and RSS, peak RSS and
// frame intervals while 8 sessions stream. CPU and RSS are summed over the app's process tree: CEF's browser, GPU,
// renderer and utility processes. Usage: bun bench.ts <path to the app executable>
import { readdirSync, readFileSync } from "node:fs";

const exe = process.argv[2];
if (!exe) throw new Error("usage: bun bench.ts <app executable>");

type Proc = { pid: number; ppid: number; rssMb: number; cpuS: number };

function processes(): Proc[] {
  if (process.platform === "linux") return linux();
  if (process.platform === "win32") return windows();
  return mac();
}

function mac(): Proc[] {
  const out = Bun.spawnSync(["ps", "-A", "-o", "pid=,ppid=,rss=,time="]).stdout.toString();
  return out
    .trim()
    .split("\n")
    .map((line) => {
      const [pid, ppid, rss, time] = line.trim().split(/\s+/);
      let cpuS = 0;
      for (const part of time.split(":")) cpuS = cpuS * 60 + Number(part);
      return { pid: Number(pid), ppid: Number(ppid), rssMb: Number(rss) / 1024, cpuS };
    });
}

function linux(): Proc[] {
  const procs: Proc[] = [];
  for (const entry of readdirSync("/proc")) {
    if (!/^\d+$/.test(entry)) continue;
    try {
      const stat = readFileSync(`/proc/${entry}/stat`, "utf8");
      const fields = stat.slice(stat.lastIndexOf(")") + 2).split(" ");
      // After the command: state is field 3, so field n of proc(5) is fields[n - 3].
      procs.push({ pid: Number(entry), ppid: Number(fields[1]), cpuS: (Number(fields[11]) + Number(fields[12])) / 100, rssMb: (Number(fields[21]) * 4096) / 2 ** 20 });
    } catch {
      // The process exited between the listing and the read.
    }
  }
  return procs;
}

function windows(): Proc[] {
  const script = "Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId,WorkingSetSize,UserModeTime,KernelModeTime | ConvertTo-Json -Compress";
  const rows = JSON.parse(Bun.spawnSync(["powershell", "-NoProfile", "-Command", script]).stdout.toString());
  return rows.map((row: Record<string, number>) => ({
    pid: row.ProcessId,
    ppid: row.ParentProcessId,
    rssMb: row.WorkingSetSize / 2 ** 20,
    cpuS: (row.UserModeTime + row.KernelModeTime) / 1e7,
  }));
}

function tree(root: number) {
  const all = processes();
  const pids = new Set([root]);
  for (let grew = true; grew; ) {
    grew = false;
    for (const proc of all) {
      if (pids.has(proc.ppid) && !pids.has(proc.pid)) {
        pids.add(proc.pid);
        grew = true;
      }
    }
  }
  const mine = all.filter((proc) => pids.has(proc.pid));
  return { count: mine.length, rssMb: mine.reduce((sum, proc) => sum + proc.rssMb, 0), cpu: new Map(mine.map((proc) => [proc.pid, proc.cpuS])) };
}

// CPU spent between two samples: a process that exited in between drops out of the later sum, so each pid counts its
// own growth, and one new since the first sample counts whole.
function cpuBetween(from: ReturnType<typeof tree>, to: ReturnType<typeof tree>) {
  let total = 0;
  for (const [pid, cpuS] of to.cpu) total += cpuS - (from.cpu.get(pid) ?? 0);
  return total;
}

// macOS only: RSS counts the Chromium framework once per process; the physical footprint does not.
function footprintMb(root: number) {
  if (process.platform !== "darwin") return undefined;
  const pids = [...tree(root).cpu.keys()].flatMap((pid) => ["-p", String(pid)]);
  const out = Bun.spawnSync(["footprint", ...pids]).stdout.toString();
  const total = out.match(/Footprint:\s*([\d.]+)\s*(KB|MB|GB)/g) ?? [];
  let mb = 0;
  for (const line of total) {
    const [, value, unit] = line.match(/([\d.]+)\s*(KB|MB|GB)/)!;
    mb += Number(value) * (unit === "GB" ? 1024 : unit === "KB" ? 1 / 1024 : 1);
  }
  return mb;
}

const launched = Date.now();
const app = Bun.spawn([exe], { stdout: "pipe", stderr: "inherit", env: process.env });
const marks: Record<string, number> = {};
const samples: Record<string, ReturnType<typeof tree>> = {};
const footprints: Record<string, number | undefined> = {};
let report: unknown;
let peakRssMb = 0;
let streaming = false;

const sampler = setInterval(() => {
  if (!streaming) return;
  peakRssMb = Math.max(peakRssMb, tree(app.pid).rssMb);
}, 250);

const decoder = new TextDecoder();
let buffer = "";
for await (const chunk of app.stdout) {
  buffer += decoder.decode(chunk);
  let newline: number;
  while ((newline = buffer.indexOf("\n")) >= 0) {
    const line = buffer.slice(0, newline).trim();
    buffer = buffer.slice(newline + 1);
    if (!line.startsWith("{")) continue;
    const message = JSON.parse(line);
    if (message.report) report = message.report;
    if (!message.mark) continue;
    marks[message.mark] = message.at;
    console.error(`mark ${message.mark}`);
    samples[message.mark] = tree(app.pid);
    if (["idle_end", "idle2_end", "rss_full", "rss_one_shown"].includes(message.mark)) footprints[message.mark] = footprintMb(app.pid);
    if (message.mark === "stream_start") streaming = true;
    if (message.mark === "stream_end") streaming = false;
  }
}
await app.exited;
clearInterval(sampler);
// CEF's helpers outlive the browser process; a launch before they exit finds the profile locked and aborts.
const helpers = new Set(Object.values(samples).flatMap((sample) => [...sample.cpu.keys()]));
while (processes().some((proc) => helpers.has(proc.pid))) await Bun.sleep(250);

if (process.env.SPIKE_PAGE) {
  console.log(
    JSON.stringify(
      {
        platform: `${process.platform}-${process.arch}`,
        page: report,
        rss_16_terminals_mb: samples.rss_full.rssMb,
        footprint_16_terminals_mb: footprints.rss_full,
        rss_one_terminal_mb: samples.rss_one_shown.rssMb,
        footprint_one_terminal_mb: footprints.rss_one_shown,
      },
      null,
      2,
    ),
  );
  process.exit(0);
}

const perMinute = (from: string, to: string) => (cpuBetween(samples[from], samples[to]) * 60_000) / (marks[to] - marks[from]);
console.log(
  JSON.stringify(
    {
      platform: `${process.platform}-${process.arch}`,
      start_to_first_paint_ms: marks.first_paint - launched,
      processes: samples.idle_end.count,
      idle_rss_mb: samples.idle_end.rssMb,
      idle_footprint_mb: footprints.idle_end,
      idle_cpu_s_per_60s: perMinute("idle_start", "idle_end"),
      stream_cpu_s: cpuBetween(samples.stream_start, samples.stream_end),
      stream_peak_rss_mb: peakRssMb,
      idle_after_stream_cpu_s_per_60s: perMinute("idle2_start", "idle2_end"),
      idle_after_stream_rss_mb: samples.idle2_end.rssMb,
      idle_after_stream_footprint_mb: footprints.idle2_end,
      page: report,
    },
    null,
    2,
  ),
);
