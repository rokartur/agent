// How fast a key reaches the page, through the real X11 path (XTEST), and how long after a window manager activates the window the
// first key gets there. The module (ade/tauri/src/linux_window) sits outside the key path, so the first number must not move with
// it; the second is what its focus keeper costs: the keys sent between the activation and the keeper's answer.
//
// Usage: node test-linux-window-latency.mjs <none|openbox|fluxbox|icewm|xfwm4|metacity|i3> [cycles]
// Environment: ADE_APP (the packaged executable), ADE_LW_OUT (result directory), ADE_LINUX_WINDOW (passed to the app: off, focus, idle).
// Output: latency-<wm>.json. Exit status 0 when the page got keys and every activation cycle delivered one within a second.
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { appWindows, compile, launchApp, mkdirSync, mkdtempSync, sleep, spawn, windowManager, writeFileSync, x } from "./test-linux-window-lib.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const wmName = process.argv[2] ?? "openbox";
const cycles = Number(process.argv[3] ?? 15);
const out = process.env.ADE_LW_OUT ?? "/tmp/ade-t3-6517-lw-out";
mkdirSync(out, { recursive: true });
const real = wmName !== "none";
const port = 9600 + ["none", "openbox", "fluxbox", "icewm", "xfwm4", "metacity", "i3"].indexOf(wmName);
const keys = compile(join(here, "test-linux-window-keys.c"), "/tmp/ade-t3-6517-lw-keys", ["-lX11", "-l:libXtst.so.6"]);

const wm = windowManager(wmName, mkdtempSync("/tmp/ade-t3-6517-lw-wm-"));
await sleep(real ? 3000 : 300);
const other = { wid: null };
const xev = spawn("xev", ["-geometry", "300x200+850+520", "-event", "keyboard"], { stdio: "ignore" });
await sleep(1500);
other.wid = x("xdotool", "search", "--onlyvisible", "--name", "Event Tester").split("\n")[0];
const activate = (wid) => (real ? x("xdotool", "windowactivate", "--sync", wid) : x("xdotool", "windowfocus", wid));

const home = mkdtempSync("/tmp/ade-t3-6517-lw-lat-");
const { app, browser, page, pid } = await launchApp({ exe: process.env.ADE_APP, port, home, log: join(out, `app-latency-${wmName}.log`) });
await sleep(2500);
await page.evaluate(() => {
  // When the page's own handler ran, and when Chromium made the event: both in epoch milliseconds, the clock the sender prints.
  window.__lat = [];
  addEventListener("keydown", (e) => window.__lat.push({ handler: performance.timeOrigin + performance.now(), made: performance.timeOrigin + e.timeStamp }), true);
});
const top = appWindows(pid).top;

/** Sends `count` keys; resolves with the send times. The page's own list says which arrived. */
async function send(count, interval) {
  const proc = spawn(keys, [String(count), String(interval)], { stdio: ["ignore", "pipe", "ignore"] });
  let text = "";
  proc.stdout.on("data", (d) => (text += d));
  await new Promise((resolve) => proc.on("close", resolve));
  return text.trim().split("\n").filter(Boolean).map((line) => Number(line.split(" ")[1]));
}
const reset = () => page.evaluate(() => (window.__lat.length = 0));
const taken = () => page.evaluate(() => window.__lat.slice());
const percentile = (values, p) => (values.length ? [...values].sort((a, b) => a - b)[Math.min(values.length - 1, Math.floor((values.length * p) / 100))] : null);
const round = (v) => (v === null ? null : Math.round(v * 100) / 100);

const result = { wm: wmName, exe: process.env.ADE_APP, env: process.env.ADE_LINUX_WINDOW ?? null, cycles, ok: true };

// 1. Steady state: the window is the active one and has had a second to settle; one key every 20 ms.
if (real) activate(top);
else x("xdotool", "mousemove", "--window", top, "640", "400");
await sleep(1500);
await reset();
const sent = await send(200, 20);
await sleep(500);
let seen = await taken();
const handler = seen.map((s, i) => s.handler - sent[i]);
const made = seen.map((s, i) => s.made - sent[i]);
result.steady = { sent: sent.length, delivered: seen.length, handlerMs: { p50: round(percentile(handler, 50)), p95: round(percentile(handler, 95)), p99: round(percentile(handler, 99)), max: round(Math.max(...handler)) }, madeMs: { p50: round(percentile(made, 50)), p95: round(percentile(made, 95)) } };

// 2. After an activation: how long the keys sent right behind it are lost. A key every 2 ms for 400 ms from the moment the
//    activation call returned; the first one the page got says how long the window was deaf.
result.activation = [];
for (let cycle = 0; cycle < cycles && real; cycle++) {
  activate(other.wid);
  await sleep(450);
  await reset();
  activate(top);
  const returned = Date.now();
  const times = await send(200, 2);
  await sleep(300);
  seen = await taken();
  const first = seen.length ? seen[0].handler : null;
  // The index of the first key delivered: the page counts them in order, and keys 0..k-1 were lost.
  const lost = seen.length ? times.length - seen.length : times.length;
  const firstSent = lost < times.length ? times[lost] : null;
  result.activation.push({ cycle, delivered: seen.length, lostKeys: lost, deafMs: firstSent === null ? null : round(firstSent - returned), firstHandlerMs: first === null ? null : round(first - returned) });
}
const deaf = result.activation.map((a) => a.deafMs).filter((v) => v !== null);
result.activationSummary = {
  cycles: result.activation.length,
  neverDelivered: result.activation.filter((a) => a.deafMs === null).length,
  deafMs: { p50: round(percentile(deaf, 50)), p95: round(percentile(deaf, 95)), max: deaf.length ? round(Math.max(...deaf)) : null },
};
result.ok = result.steady.delivered >= result.steady.sent * 0.99 && (!real || result.activationSummary.neverDelivered === 0);
writeFileSync(join(out, `latency-${wmName}.json`), JSON.stringify(result, null, 1));
console.log(JSON.stringify({ steady: result.steady, activationSummary: result.activationSummary, ok: result.ok }, null, 1));
await browser.close().catch(() => {});
app.kill();
xev.kill();
wm?.kill();
process.exit(result.ok ? 0 : 1);
