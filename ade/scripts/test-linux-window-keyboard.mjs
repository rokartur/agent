// Keyboard input into the packaged app on Linux, through the real X11 path (XTEST), under the window manager named on the
// command line. It is the executable form of tauri-apps/tauri#16251 and #16351 (ADR 0008 waits on them) and of what the Linux
// window module (ade/tauri/src/linux_window) promises: the page gets the keys whenever the window manager made this window the
// active one, however the focus got there, and never when it did not.
//
// Usage: node test-linux-window-keyboard.mjs <none|openbox|fluxbox|icewm|xfwm4|metacity|i3> [scenario,scenario,...]
// Environment: ADE_APP (the packaged executable), ADE_LW_OUT (result directory), ADE_LW_SPY=1 (record X focus events).
// Exit status 0 only when every scenario that applies to the window manager passed.
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import {
  appWindows, chromium, compile, execFileSync, failed, keyCount, launchApp, mkdirSync, mkdtempSync, pageState, readFileSync, recordInPage, sleep,
  spawn, windowManager, writeFileSync, x,
} from "./test-linux-window-lib.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const wmName = process.argv[2] ?? "openbox";
const only = process.argv[3] ? new Set(process.argv[3].split(",")) : null;
const exe = process.env.ADE_APP;
const out = process.env.ADE_LW_OUT ?? "/tmp/ade-t3-6517-lw-out";
mkdirSync(out, { recursive: true });
const real = wmName !== "none"; // a window manager gives the focus; without one X's focus is PointerRoot and the key follows the pointer
const port = 9500 + ["none", "openbox", "fluxbox", "icewm", "xfwm4", "metacity", "i3"].indexOf(wmName);
const result = { wm: wmName, exe, scenarios: [], ok: true };

const wmHome = mkdtempSync("/tmp/ade-t3-6517-lw-wm-");
const wm = windowManager(wmName, wmHome);
await sleep(real ? 3000 : 300);
result.wmRunning = wm ? wm.exitCode === null : null;

// Control: a plain X client under the same window manager must get the same XTEST key, or the harness is at fault.
const other = { proc: null, log: "", wid: null };
async function startOther() {
  other.log = "";
  other.proc = spawn("xev", ["-geometry", "300x200+850+520", "-event", "keyboard"], { stdio: ["ignore", "pipe", "ignore"] });
  other.proc.stdout.on("data", (d) => (other.log += d));
  await sleep(1500);
  other.wid = x("xdotool", "search", "--onlyvisible", "--name", "Event Tester").split("\n")[0];
}
const activate = (wid) => (real ? x("xdotool", "windowactivate", "--sync", wid) : x("xdotool", "windowfocus", wid));
await startOther();
if (other.wid && !failed(other.wid)) activate(other.wid);
await sleep(500);
x("xdotool", "mousemove", "--window", other.wid, "100", "100");
x("xdotool", "click", "1");
await sleep(300);
x("xdotool", "key", "--clearmodifiers", "x");
await sleep(500);
result.control = { client: "xev", wid: other.wid, keyPressSeen: /KeyPress/.test(other.log) && /keysym 0x78/.test(other.log) };

const home = mkdtempSync("/tmp/ade-t3-6517-lw-kbd-");
const { app, browser, page, pid } = await launchApp({ exe, port, home, log: join(out, `app-${wmName}.log`) });
await sleep(2500);
await recordInPage(page);

const win = appWindows(pid);
const top = win.top;
result.windows = { top, focusWindows: win.focusWindows, large: win.large, geometry: top ? x("xdotool", "getwindowgeometry", top) : null };
result.tree = top ? x("xwininfo", "-id", top, "-tree").split("\n").filter(Boolean).slice(0, 14) : [];
result.hints = top
  ? { wmHints: x("xprop", "-id", top, "WM_HINTS"), wmProtocols: x("xprop", "-id", top, "WM_PROTOCOLS"), netWmState: x("xprop", "-id", top, "_NET_WM_STATE") }
  : null;

let spy = null;
if (process.env.ADE_LW_SPY === "1" && top) {
  const bin = compile(join(here, "test-linux-window-spy.c"), "/tmp/ade-t3-6517-lw-spy");
  spy = { log: "", proc: spawn(bin, [top, "600"], { stdio: ["ignore", "pipe", "ignore"] }) };
  spy.proc.stdout.on("data", (d) => (spy.log += d));
  await sleep(500);
}

// ADE_LW_KEEPER=1: the prototype of the focus keeper (test-linux-window-keeper.c) runs beside the unmodified app, as a stand-in
// for the module that runs inside it.
let keeper = null;
if (process.env.ADE_LW_KEEPER === "1" && top) {
  const bin = compile(join(here, "test-linux-window-keeper.c"), "/tmp/ade-t3-6517-lw-keeper", ["-lX11", "-lXi"]);
  keeper = { log: "", proc: spawn(bin, [top, "900"], { stdio: ["ignore", "pipe", "ignore"] }) };
  keeper.proc.stdout.on("data", (d) => (keeper.log += d));
  await sleep(700);
}

const runs = [];
const clickPage = async (px = 640, py = 400) => {
  x("xdotool", "mousemove", "--window", top, String(px), String(py));
  await sleep(300);
  x("xdotool", "click", "1");
  await sleep(500);
};

/** Escape until no dialog is open: the palette clears its field with the first one and closes with the next. */
async function closeDialogs() {
  const open = () => page.evaluate(() => !!document.querySelector('[role="dialog"]')).catch(() => false);
  for (let i = 0; i < 4 && (await open()); i++) {
    x("xdotool", "key", "--clearmodifiers", "Escape");
    await sleep(450);
  }
  return !(await open());
}

/** One key through XTEST; says whether the page saw it. `expect` false is the negative check: it must not reach the page. */
async function press(label, key, { expect = true, applies = true } = {}) {
  const before = await keyCount(page);
  x("xdotool", "key", "--clearmodifiers", key);
  await sleep(700);
  const delivered = (await keyCount(page)) > before;
  const row = {
    label, key, expect, delivered, applies, pass: !applies || delivered === expect,
    xFocus: x("xdotool", "getwindowfocus", "-f"), activeWindow: x("xprop", "-root", "_NET_ACTIVE_WINDOW").replace(/.*# /, ""),
    pageHasFocus: await page.evaluate(() => document.hasFocus()).catch(() => null),
    tauriFocusEvents: await page.evaluate(() => window.__tauriFocus?.slice(-4) ?? null).catch(() => null),
  };
  result.scenarios.push(row);
  return row;
}
async function scenario(name, fn) {
  if (only && !only.has(name)) return;
  const t0 = Date.now();
  try {
    await fn();
  } catch (error) {
    // What the page looked like when the scenario could not go on, with a picture.
    const state = await pageState(page).catch((e) => String(e));
    await page.screenshot({ path: join(out, `fail-${name}-${wmName}.png`) }).catch(() => {});
    result.scenarios.push({ label: name, error: String(error).slice(0, 900), pageState: state, pass: false, applies: true });
  }
  runs.push({ name, ms: Date.now() - t0 });
}

await scenario("S0", async () => press("S0 launch, no activation, no click", "x"));
await scenario("S1", async () => {
  activate(top);
  await sleep(500);
  await press("S1 window activated, no click", "x");
});
await scenario("S2", async () => {
  await clickPage();
  await press("S2 after a click in the page", "x");
});
await scenario("S3", async () => {
  // Focus leaves for another client, a key goes there and must not reach the page, then it comes back through activation.
  await startOther().catch(() => {});
  activate(other.wid);
  await sleep(600);
  const before = other.log.length;
  await press("S3a another client is active: the key must not reach the page", "z", { expect: false, applies: real });
  result.scenarios.at(-1).otherSawKey = /keysym 0x7a/.test(other.log.slice(before));
  activate(top);
  await sleep(600);
  await press("S3b back through activation, no click", "x");
});
await scenario("S4", async () => {
  await clickPage();
  await press("S4 after a click in the page again", "x");
});
await scenario("S5", async () => {
  for (let cycle = 1; cycle <= 5; cycle++) {
    activate(other.wid);
    await sleep(350);
    activate(top);
    await sleep(500);
    await press(`S5.${cycle} activation cycle ${cycle} of 5`, "x");
  }
});
await scenario("S6", async () => {
  x("xdotool", "windowminimize", top);
  await sleep(800);
  activate(top);
  await sleep(1200);
  await press("S6 minimised and restored by activation", "x");
});
await scenario("S7", async () => {
  // A modal dialog of this app (transient for the toplevel) takes the keyboard; its keys must stay out of the page, and the
  // window must have the keyboard again, in the page, when the dialog closes.
  const bin = compile(join(here, "test-linux-window-dialog.c"), "/tmp/ade-t3-6517-lw-dialog");
  const dlg = { log: "", proc: spawn(bin, [top, "20"], { stdio: ["ignore", "pipe", "ignore"] }) };
  dlg.proc.stdout.on("data", (d) => (dlg.log += d));
  await sleep(1500);
  await press("S7a a dialog of the app is open: the key must stay in the dialog", "d", { expect: false, applies: real });
  result.scenarios.at(-1).dialogSawKey = /key d/.test(dlg.log);
  dlg.proc.kill("SIGTERM");
  await sleep(1200);
  await press("S7b the dialog closed: the page has the keyboard", "x", { applies: real });
});
await scenario("S8", async () => {
  // The command palette, opened by a key and filled by typing: the window is active, nothing was clicked.
  activate(top);
  await sleep(600);
  x("xdotool", "key", "--clearmodifiers", "ctrl+k");
  await sleep(900);
  x("xdotool", "type", "--delay", "30", "settings");
  await sleep(600);
  const palette = await page.evaluate(() => {
    const at = document.activeElement;
    return { dialog: !!document.querySelector('[role="dialog"]'), tag: at?.tagName ?? null, typed: at && "value" in at ? at.value : null };
  });
  palette.closed = await closeDialogs();
  result.scenarios.push({ label: "S8 command palette takes typed text", ...palette, pass: palette.typed === "settings" && palette.closed, applies: true });
});
await scenario("S9", async () => {
  // The pointer is outside the page (over the root window, not in any browser window): a real keyboard focus does not need
  // it inside. Without a window manager X's focus is PointerRoot, so the key follows the pointer and this does not apply.
  x("xdotool", "mousemove", "1270", "790");
  await sleep(300);
  await press("S9 pointer outside the page", "x", { applies: real });
  await clickPage();
});
await scenario("S10", async () => {
  // Text through the keyboard into a field: case, digits, punctuation (the palette's field), after a trip through another client.
  activate(other.wid);
  await sleep(400);
  activate(top);
  await sleep(700);
  x("xdotool", "key", "--clearmodifiers", "ctrl+k");
  await sleep(900);
  const text = "Hello, World 123 ok";
  x("xdotool", "type", "--delay", "20", text);
  await sleep(500);
  const typed = await page.evaluate(() => {
    const at = document.activeElement;
    return at && "value" in at ? at.value : null;
  });
  const closed = await closeDialogs();
  result.scenarios.push({ label: "S10 mixed text arrives intact", typed, closed, pass: typed === text && closed, applies: true });
});
await scenario("S11", async () => {
  // The terminal: real keys into the shell the app runs, read back from its screen. The app puts the keyboard in the terminal
  // itself when it opens one; nothing here clicks into it.
  activate(top);
  await sleep(500);
  // As the e2e suite does: the button works once the session's agent is up, which enables the composer.
  await page.waitForFunction(() => {
    const box = document.querySelector('[data-testid="chat"] textarea');
    return !!box && !box.disabled;
  }, null, { timeout: 60000 }).catch(() => {});
  await page.getByRole("button", { name: "New terminal" }).click({ timeout: 20000 });
  const term = page.locator("[data-terminal]");
  await term.locator(".xterm").waitFor({ timeout: 30000 });
  // The page's own focus goes into the terminal (a click in it, as a person would), so what is tested is the X keyboard focus, not
  // where the page put its caret; the keys then come through XTEST as everywhere else.
  await sleep(1500);
  await term.locator(".xterm").click();
  await page.waitForFunction(() => !!document.activeElement?.closest?.("[data-terminal]"), null, { timeout: 15000 });
  await sleep(500);
  x("xdotool", "type", "--delay", "30", "echo lw-ok-$((6*7))");
  x("xdotool", "key", "Return");
  await sleep(1500);
  const screen = await term.locator(".xterm-rows").innerText().catch(() => "");
  const ran = screen.split("\n").some((l) => l.trim() === "lw-ok-42");
  // After a trip through another client the terminal still takes keys.
  activate(other.wid);
  await sleep(400);
  activate(top);
  await sleep(700);
  x("xdotool", "type", "--delay", "30", "echo lw-back-$((6*8))");
  x("xdotool", "key", "Return");
  await sleep(1500);
  const again = (await term.locator(".xterm-rows").innerText().catch(() => "")).split("\n").some((l) => l.trim() === "lw-back-48");
  result.scenarios.push({ label: "S11 terminal: typed command runs, and again after another client", ran, again, pass: ran && again, applies: true });
});
await scenario("S12", async () => {
  // Quiet: with nothing happening the focus must not move by itself (no tug of war between the window and the toolkit).
  const before = spy?.log.split("\n").filter((l) => /Focus(In|Out)/.test(l)).length ?? null;
  await sleep(6000);
  const after = spy?.log.split("\n").filter((l) => /Focus(In|Out)/.test(l)).length ?? null;
  result.scenarios.push({ label: "S12 idle: no focus events in 6 s", focusEventsInIdle: before === null ? null : after - before, pass: before === null || after === before, applies: true });
});
await scenario("S13", async () => {
  // A window the app opens later: a tab popped out into a window of its own. It has to get the keyboard the way the first one does,
  // and the first one must keep it when the person goes back.
  await page.locator('[data-tab="files"]').click({ button: "right", timeout: 10000 });
  await page.getByRole("menuitem", { name: "Pop out" }).click({ timeout: 10000 });
  let target = null;
  for (let i = 0; i < 40 && !target; i++) {
    const targets = await fetch(`http://127.0.0.1:${port}/json/list`).then((r) => r.json()).catch(() => []);
    target = targets.find((t) => t.type === "page" && t.url.includes("#/pop-out?")) ?? null;
    if (!target) await sleep(500);
  }
  if (!target) throw new Error("the popped-out tab opened no page within 20 s");
  // A page the app opened after this connection is found through a second one, as ade/web/e2e/app.ts's withPopup does.
  const popupBrowser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
  const popup = popupBrowser.contexts()[0].pages().find((candidate) => candidate.url() === target.url);
  if (!popup) throw new Error(`no page for the popped-out window (${target.url})`);
  await sleep(2000);
  await recordInPage(popup);
  // Its toplevel is mapped a little after the page exists; on a loaded machine that takes seconds.
  let tops = [];
  let second = null;
  for (let i = 0; i < 40 && !second; i++) {
    tops = appWindows(pid).tops ?? [];
    second = tops.find((id) => id !== top) ?? null;
    if (!second) await sleep(500);
  }
  if (!second) throw new Error(`the popped-out tab has no window of its own (toplevels: ${tops})`);
  activate(second);
  await sleep(800);
  result.popupTree = x("xwininfo", "-id", second, "-tree").split("\n").filter(Boolean).slice(0, 14);
  result.popupFocus = x("xdotool", "getwindowfocus", "-f").trim();
  const popupBefore = await keyCount(popup);
  x("xdotool", "key", "--clearmodifiers", "x");
  await sleep(700);
  const popupGotKey = (await keyCount(popup)) > popupBefore;
  activate(top);
  await sleep(800);
  const mainBefore = await keyCount(page);
  x("xdotool", "key", "--clearmodifiers", "x");
  await sleep(700);
  const mainGotKey = (await keyCount(page)) > mainBefore;
  await popupBrowser.close().catch(() => {});
  result.scenarios.push({ label: "S13 a window opened later gets the keys, and the first one again", second, popupGotKey, mainGotKey, pass: popupGotKey && mainGotKey, applies: real });
});
await scenario("S14", async () => {
  // Dead keys: the layout (US international) composes an accent from two key events, and Chromium does it from the events it gets,
  // so its window must be the one that holds the keyboard the whole time. A dead acute and an a make an a with an acute accent.
  if (failed(x("setxkbmap", "-layout", "us", "-variant", "intl"))) throw new Error("setxkbmap is not available in the container");
  try {
    activate(top);
    await sleep(700);
    x("xdotool", "key", "--clearmodifiers", "ctrl+k");
    await sleep(900);
    x("xdotool", "key", "--clearmodifiers", "dead_acute");
    await sleep(200);
    x("xdotool", "key", "--clearmodifiers", "a");
    await sleep(500);
    const typed = await page.evaluate(() => {
      const at = document.activeElement;
      return at && "value" in at ? at.value : null;
    });
    const closed = await closeDialogs();
    result.scenarios.push({ label: "S14 a dead key and a letter compose an accent", typed, closed, pass: typed === "\u00e1" && closed, applies: true });
  } finally {
    x("setxkbmap", "-layout", "us");
  }
});
await scenario("S15", async () => {
  // An input method. Chromium's input method context sees a key only through the X events of its own window, and learns that the
  // window has the focus from the FocusIn that window gets, so a window that holds the keyboard gives the input method what it
  // needs. Run with ADE_LW_IME=<GTK input method module> in the environment of the app (GTK_IM_MODULE names the same module;
  // cyrillic_translit turns the Latin "privet" into the Cyrillic word of the same sound); ADE_LW_IME_TYPE and ADE_LW_IME_EXPECT
  // change the text and what must come out of it.
  const method = process.env.ADE_LW_IME;
  if (!method) return;
  const typeThis = process.env.ADE_LW_IME_TYPE ?? "privet";
  const expect = process.env.ADE_LW_IME_EXPECT ?? "\u043f\u0440\u0438\u0432\u0435\u0442";
  activate(top);
  await sleep(700);
  x("xdotool", "key", "--clearmodifiers", "ctrl+k");
  await sleep(900);
  x("xdotool", "type", "--delay", "60", typeThis);
  await sleep(700);
  const typed = await page.evaluate(() => {
    const at = document.activeElement;
    return at && "value" in at ? at.value : null;
  });
  const closed = await closeDialogs();
  result.scenarios.push({ label: `S15 an input method (${method}) composes typed text`, typed, expect, closed, pass: typed === expect && closed, applies: true });
});

result.runs = runs;
result.cdpKey = await (async () => {
  const before = await keyCount(page);
  await page.keyboard.press("y");
  return { delivered: (await keyCount(page)) > before };
})();
result.summary = {
  total: result.scenarios.filter((s) => s.applies).length,
  failed: result.scenarios.filter((s) => s.applies && !s.pass).map((s) => s.label),
};
result.ok = result.control.keyPressSeen && result.summary.failed.length === 0;
if (keeper) {
  keeper.proc.kill("SIGTERM");
  writeFileSync(join(out, `keeper-${wmName}.log`), keeper.log);
}
if (spy) {
  spy.proc.kill("SIGTERM");
  writeFileSync(join(out, `spy-${wmName}.log`), spy.log);
  result.spyEvents = spy.log.split("\n").filter((l) => /Focus(In|Out)/.test(l)).length;
}
writeFileSync(join(out, `keyboard-${wmName}.json`), JSON.stringify(result, null, 1));
await browser.close().catch(() => {});
app.kill("SIGKILL");
other.proc?.kill("SIGKILL");
wm?.kill("SIGKILL");
console.log(JSON.stringify(result, null, 1));
process.exit(result.ok ? 0 : 1);
