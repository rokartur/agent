// CPU of the idle packaged app's whole process tree on Linux, per thread, from /proc. The budget in plans/ade.md is 2.4 s of CPU
// per 60 s. tauri-apps/tauri#16189 is the browser's main thread running at 100% of a core with almost no voluntary context
// switches: a busy loop in CEF's external message pump.
//
// Usage: node test-linux-window-idle.mjs [wm]       wm: none (default) | openbox | ...  (a window manager changes nothing here,
//        but the keyboard fix runs beside the pump, so the idle run is repeated under one)
// Environment: ADE_APP, ADE_LW_OUT, ADE_IDLE_SETTLE (s, default 20), ADE_IDLE_WINDOW (s, default 60), ADE_LW_WITH_CDP=1 (a
// DevTools port, as the end-to-end tests run it), ADE_LW_TAG (a word in the result's file name: base, fixed, off), and
// ADE_LINUX_WINDOW (off, focus, idle: which fixes of the module run, passed to the app).
// Exit status 0 when the tree used no more than 2.4 s of CPU per 60 s.
import { join } from "node:path";
import { launchApp, mkdirSync, mkdtempSync, processTree, readFileSync, readdirSync, sleep, spawn, windowManager, writeFileSync } from "./test-linux-window-lib.mjs";

const wmName = process.argv[2] ?? "none";
const exe = process.env.ADE_APP;
const out = process.env.ADE_LW_OUT ?? "/tmp/ade-t3-6517-lw-out";
mkdirSync(out, { recursive: true });
const SETTLE_S = Number(process.env.ADE_IDLE_SETTLE ?? 20);
const WINDOW_S = Number(process.env.ADE_IDLE_WINDOW ?? 60);
const HZ = 100; // CLK_TCK on Linux
const tag = process.env.ADE_LW_TAG ? `-${process.env.ADE_LW_TAG}` : "";
const appLog = join(out, `app-idle-${wmName}${tag}.log`);
const home = mkdtempSync("/tmp/ade-t3-6517-lw-idle-");
const wm = windowManager(wmName, mkdtempSync("/tmp/ade-t3-6517-lw-wm-"));
await sleep(wmName === "none" ? 200 : 3000);
const read = (p) => {
  try {
    return readFileSync(p, "utf8");
  } catch {
    return null;
  }
};

let app;
let browser = null;
if (process.env.ADE_LW_WITH_CDP === "1") {
  const launched = await launchApp({ exe, port: 9490, home, log: appLog });
  app = launched.app;
  browser = launched.browser;
} else {
  app = spawn(exe, [], { env: { ...process.env, HOME: home, ADE_ONBOARDING: "off" }, stdio: "ignore" });
}

function sample() {
  const threads = new Map();
  let rssKb = 0;
  for (const pid of processTree(app.pid)) {
    const cmd = (read(`/proc/${pid}/cmdline`) ?? "").split("\0");
    const type = cmd.find((a) => a.startsWith("--type="))?.slice(7) ?? "browser";
    rssKb += Number((read(`/proc/${pid}/status`)?.match(/^VmRSS:\s*(\d+)/m) ?? [])[1] ?? 0);
    let tids = [];
    try {
      tids = readdirSync(`/proc/${pid}/task`);
    } catch {}
    for (const tid of tids) {
      const stat = read(`/proc/${pid}/task/${tid}/stat`);
      if (!stat) continue;
      const comm = stat.slice(stat.indexOf("(") + 1, stat.lastIndexOf(")"));
      const f = stat.slice(stat.lastIndexOf(")") + 2).split(" ");
      const status = read(`/proc/${pid}/task/${tid}/status`) ?? "";
      const vol = Number((status.match(/^voluntary_ctxt_switches:\s*(\d+)/m) ?? [])[1] ?? 0);
      const invol = Number((status.match(/^nonvoluntary_ctxt_switches:\s*(\d+)/m) ?? [])[1] ?? 0);
      threads.set(`${pid}/${tid}`, { pid, tid: Number(tid), type, comm, ticks: Number(f[11]) + Number(f[12]), vol, invol, main: pid === Number(tid) });
    }
  }
  return { threads, rssMb: rssKb / 1024 };
}

await sleep(SETTLE_S * 1000);
const a = sample();
const t0 = Date.now();
await sleep(WINDOW_S * 1000);
const b = sample();
const wall = (Date.now() - t0) / 1000;
let total = 0;
const rows = [];
for (const [key, tb] of b.threads) {
  const ta = a.threads.get(key);
  const cpu = (tb.ticks - (ta?.ticks ?? 0)) / HZ; // a thread new since the first sample counts whole
  total += cpu;
  rows.push({ proc: tb.type, pid: tb.pid, tid: tb.tid, comm: tb.comm, mainThread: tb.main, cpuS: +cpu.toFixed(2), busyPct: +((cpu / wall) * 100).toFixed(1), voluntarySwitches: tb.vol - (ta?.vol ?? 0) });
}
rows.sort((p, q) => q.cpuS - p.cpuS);
const browserMain = rows.find((r) => r.proc === "browser" && r.mainThread);
// What the module said: to the app's own log file, or to the stderr this script kept when a DevTools port was on.
const moduleLog = [`${home}/.agents/app/ade.log`, appLog]
  .map((file) => read(file) ?? "")
  .join("\n")
  .split("\n")
  .filter((line) => /ade: linux window/.test(line));
const result = {
  exe, wm: wmName, tag: tag.slice(1) || null, linuxWindowEnv: process.env.ADE_LINUX_WINDOW ?? null, moduleLog,
  withCdp: process.env.ADE_LW_WITH_CDP === "1", settleS: SETTLE_S, windowS: WINDOW_S, wallS: +wall.toFixed(1),
  cpuS: +total.toFixed(2), cpuPer60s: +((total / wall) * 60).toFixed(2), budgetPer60s: 2.4,
  rssMb: +b.rssMb.toFixed(0), processes: new Set([...b.threads.values()].map((t) => t.pid)).size,
  browserMainThread: browserMain,
  // The issue's signature: the browser's main thread above 50% busy with next to no wake-ups (a few a second at most; a loop that
  // is doing real work blocks far more often than that).
  spinsLikeIssue16189: !!browserMain && browserMain.busyPct > 50 && browserMain.voluntarySwitches < wall * 5,
  topThreads: rows.slice(0, 8),
  ok: (total / wall) * 60 <= 2.4,
};
writeFileSync(join(out, `idle-${wmName}${result.withCdp ? "-cdp" : ""}${tag}.json`), JSON.stringify(result, null, 1));
await browser?.close().catch(() => {});
app.kill("SIGKILL");
wm?.kill("SIGKILL");
console.log(JSON.stringify(result, null, 1));
process.exit(result.ok ? 0 : 1);
