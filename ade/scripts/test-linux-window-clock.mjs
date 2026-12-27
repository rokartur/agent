// An experiment on the X server's clock for focus requests, with no browser in it: test-linux-window-clock.c stands in for the
// app's windows, with the focus keeper's rule in five ways (none, the time of the focus event it answers, CurrentTime, and each of
// the two with an event for the window manager to see the time by), and this
// driver has the window manager activate that window and another one, in turns. What it counts:
//   keeperGave   rounds in which, after the window manager activated the stand-in, the X focus was on its browser window
//   dialogGave   rounds in which the window manager focused a dialog of the stand-in when it was mapped
//   wmGave       rounds in which, after the window manager activated the other window, the X focus was on that window
// A keeper that makes wmGave fall below the rounds takes the focus away from the window manager's own next request.
//
// Usage: node test-linux-window-clock.mjs <window manager> [rounds]      Output: clock-<wm>.json in ADE_LW_OUT.
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { compile, mkdirSync, mkdtempSync, sleep, spawn, windowManager, writeFileSync, x } from "./test-linux-window-lib.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const wmName = process.argv[2] ?? "i3";
const rounds = Number(process.argv[3] ?? 20);
const out = process.env.ADE_LW_OUT ?? "/tmp/ade-t3-6517-lw-out";
mkdirSync(out, { recursive: true });
const real = wmName !== "none";
const bin = compile(join(here, "test-linux-window-clock.c"), "/tmp/ade-t3-6517-lw-clock", ["-lX11", "-lXi"]);

const wm = windowManager(wmName, mkdtempSync("/tmp/ade-t3-6517-lw-wm-"));
await sleep(real ? 3000 : 300);
const activate = (wid) => (real ? x("xdotool", "windowactivate", wid) : x("xdotool", "windowfocus", wid));
const focus = () => x("xdotool", "getwindowfocus", "-f");  // -f: the window that has the focus, not the toplevel above it

const results = [];
for (const answer of ["gtk", "silent"]) {
  for (const variant of ["plain", "event", "tick", "current", "currenttick"]) {
    const proc = spawn(bin, [variant, answer], { stdio: ["ignore", "pipe", "inherit"] });
    const ids = await new Promise((resolve, reject) => {
      let text = "";
      proc.stdout.on("data", (chunk) => {
        text += chunk;
        const match = text.match(/T (\d+) B (\d+) F (\d+) O (\d+)/);
        if (match) resolve({ T: match[1], B: match[2], F: match[3], O: match[4] });
      });
      proc.on("close", () => reject(new Error("the stand-in ended before it printed its windows")));
    });
    await sleep(800);
    let keeperGave = 0;
    let dialogGave = 0;
    let wmGave = 0;
    let dialog = null;
    proc.stdout.on("data", (chunk) => {
      const match = String(chunk).match(/D (\d+)/);
      if (match) dialog = match[1];
    });
    const held = {};
    const names = { [ids.B]: "B", [ids.F]: "F", [ids.T]: "T", [ids.O]: "O" };
    for (let round = 0; round < rounds; round++) {
      activate(ids.T);
      await sleep(150);
      const first = focus();
      held[names[first] ?? first] = (held[names[first] ?? first] ?? 0) + 1;
      if (first === ids.B) keeperGave++;
      proc.kill("SIGUSR1");
      await sleep(300);
      if (dialog && focus() === dialog) dialogGave++;
      proc.kill("SIGUSR1");
      await sleep(200);
      activate(ids.O);
      await sleep(150);
      if (focus() === ids.O) wmGave++;
    }
    results.push({ wm: wmName, answer, variant, rounds, keeperGave, dialogGave, wmGave, afterActivatingTheApp: held });
    console.log(JSON.stringify(results.at(-1)));
    proc.kill("SIGTERM");
    await sleep(300);
  }
}
writeFileSync(join(out, `clock-${wmName}.json`), JSON.stringify(results, null, 1));
wm?.kill();
process.exit(0);
