// Helpers shared by the Linux window tests (test-linux-window-*.mjs). They run inside the test container, under Xvfb, with the
// window manager the scenario names, against the packaged app (ADE_APP). Nothing here touches the host: every X client, window
// manager and profile directory belongs to the one container.
//
// Keys always go through the real X11 path (XTEST, as a person's keyboard). A page-side listener, not CDP's synthetic key events,
// says whether a key reached the page.
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, openSync, readFileSync, readdirSync, readlinkSync, writeFileSync } from "node:fs";
import { chromium } from "@playwright/test";

export const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/** Runs an X tool and returns its trimmed output, or `ERR <status>` when it fails (a missing window is a normal answer). */
export const x = (cmd, ...args) => {
  try {
    return execFileSync(cmd, args, { encoding: "utf8", timeout: 30000, stdio: ["ignore", "pipe", "ignore"] }).trim();
  } catch (error) {
    return `ERR ${error.status ?? error.code}`;
  }
};
export const failed = (text) => /^ERR/.test(text);

/** The window managers the tests know, with the command line that starts each without a config file of its own. */
export function windowManager(name, home) {
  const env = { ...process.env, HOME: home };
  // ADE_LW_WM_TRACE=<file>: the window manager runs behind xtrace, which writes every request it sends to the file (its
  // SetInputFocus ones carry the time that the server compares with the last focus change).
  const trace = process.env.ADE_LW_WM_TRACE;
  const start = (cmd, args = []) => (trace ? spawn("xtrace", ["-k", "-D", ":98", "-o", trace, "--", cmd, ...args], { env, stdio: "ignore" }) : spawn(cmd, args, { env, stdio: "ignore" }));
  switch (name) {
    case "none":
      return null;
    case "openbox":
      return start("openbox", ["--sm-disable"]);
    case "fluxbox":
      return start("fluxbox");
    case "icewm":
      return start("icewm");
    case "xfwm4":
      return start("xfwm4", ["--compositor=off", "--sm-client-disable"]);
    case "metacity":
      return start("metacity", ["--sm-disable"]);
    case "i3": {
      // A tiling window manager with the smallest config it accepts: no bar, no key bindings, new windows tiled. The app's window
      // fills the screen, as a person has it; the test's own clients (the key tester, the dialog) float above it. Without the
      // version header i3 migrates the file as a v3 one, with a bar and without these rules.
      const config = `${home}/i3.conf`;
      writeFileSync(config, '# i3 config file (v4)\nfont pango:monospace 8\nfloating_modifier Mod1\nfocus_follows_mouse no\nfor_window [title="Event Tester"] floating enable\nfor_window [title="lw-dialog"] floating enable\n');
      return start("i3", ["-c", config]);
    }
    default:
      throw new Error(`unknown window manager ${name}`);
  }
}

/** Writes `records` as the index of the store under `home`, framed as ade-core's log does: length, CRC-32, JSON (ade/web/e2e/app.ts). */
export function seedIndex(home, records) {
  const crc32 = (bytes) => {
    let crc = 0xffffffff;
    for (const byte of bytes) {
      crc ^= byte;
      for (let bit = 0; bit < 8; bit++) crc = crc & 1 ? (crc >>> 1) ^ 0xedb88320 : crc >>> 1;
    }
    return (crc ^ 0xffffffff) >>> 0;
  };
  const dir = `${home}/.agents/app`;
  mkdirSync(dir, { recursive: true });
  const frames = records.map((record) => {
    const payload = Buffer.from(JSON.stringify(record));
    const head = Buffer.alloc(8);
    head.writeUInt32LE(payload.length, 0);
    head.writeUInt32LE(crc32(payload), 4);
    return Buffer.concat([head, payload]);
  });
  writeFileSync(`${dir}/index.log`, Buffer.concat(frames));
}

/** Starts the app on a home of its own, as the e2e suite does (setup done, one session so the workspace shows), with a DevTools
 *  port, and returns its handles once the page has painted. */
export async function launchApp({ exe, port, home, env = {}, args = [], log }) {
  mkdirSync(home, { recursive: true });
  mkdirSync(`${home}/tmp`, { recursive: true });
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: [] }]);
  const stdio = log ? ["ignore", openSync(log, "a"), openSync(log, "a")] : "ignore";
  const isolated = { ...process.env, HOME: home, TMPDIR: `${home}/tmp`, TMP: `${home}/tmp`, TEMP: `${home}/tmp`, ADE_ONBOARDING: "off", ...env };
  const app = spawn(exe, [`--remote-debugging-port=${port}`, ...args], { env: isolated, stdio });
  let targets = [];
  for (let i = 0; i < 120 && !targets.length; i++) {
    targets = await fetch(`http://127.0.0.1:${port}/json/list`).then((r) => r.json()).catch(() => []);
    if (!targets.length) await sleep(1000);
  }
  if (!targets.length) throw new Error(`the app opened no DevTools page within 120 s (pid ${app.pid})`);
  const browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
  const page = browser.contexts()[0].pages()[0];
  await page.locator("#root > *").first().waitFor({ timeout: 90000 });
  return { app, browser, page, pid: app.pid };
}

/** Page-side recorders: every keydown, pointer event and focus change of the page, in order. */
export async function recordInPage(page) {
  await page.evaluate(() => {
    window.__keys = [];
    window.__ptr = [];
    window.__focus = [];
    addEventListener("keydown", (e) => window.__keys.push({ key: e.key, ctrl: e.ctrlKey, shift: e.shiftKey, alt: e.altKey }), true);
    for (const t of ["pointerdown", "mousedown", "click"]) addEventListener(t, () => window.__ptr.push(t), true);
    for (const t of ["focus", "blur"]) addEventListener(t, () => window.__focus.push(t), true);
    // What the toolkit tells the app about its window: Tauri's window focus and blur events, from GTK's notion of "active".
    window.__tauriFocus = [];
    const tauri = window.__TAURI_INTERNALS__;
    if (tauri?.invoke && tauri.transformCallback) {
      for (const event of ["tauri://focus", "tauri://blur"]) {
        const handler = tauri.transformCallback(() => window.__tauriFocus.push(event.slice(8)));
        Promise.resolve(tauri.invoke("plugin:event|listen", { event, target: { kind: "Any" }, handler })).catch(() => {});
      }
    }
  });
}
export const keyCount = (page) => page.evaluate(() => window.__keys.length);

/** What the page looks like now: size, open dialogs, inert regions, the toolbar's buttons. For a scenario that cannot reach a control. */
export function pageState(page) {
  return page.evaluate(() => {
    const describe = (el) => ({ tag: el.tagName, id: el.id || undefined, cls: String(el.className).slice(0, 80), testid: el.getAttribute("data-testid") || undefined, text: (el.innerText ?? "").slice(0, 160) });
    const buttons = [...document.querySelectorAll("button")].map((b) => ({
      label: b.getAttribute("aria-label") ?? b.title ?? b.innerText.trim().slice(0, 40),
      disabled: b.disabled,
      inert: !!b.closest("[inert]"),
      box: (({ x, y, width, height }) => [x, y, width, height].map(Math.round))(b.getBoundingClientRect()),
    }));
    return {
      viewport: [innerWidth, innerHeight],
      title: document.title,
      focus: document.activeElement ? `${document.activeElement.tagName}${"value" in document.activeElement ? `=${String(document.activeElement.value).slice(0, 40)}` : ""}` : null,
      hasFocus: document.hasFocus(),
      inert: [...document.querySelectorAll("[inert]")].map(describe),
      dialogs: [...document.querySelectorAll("dialog, [role=dialog], [role=alertdialog], [aria-modal=true]")].map(describe),
      textarea: [...document.querySelectorAll('[data-testid="chat"] textarea')].map((t) => ({ disabled: t.disabled, placeholder: t.placeholder })),
      buttons: buttons.filter((b) => /terminal|new|settings|search/i.test(b.label)),
      buttonCount: buttons.length,
      bodyText: document.body.innerText.slice(0, 600),
    };
  });
}

/** The windows of one app, by the role each has in the X tree: T the toplevel GTK made, F GTK's 1x1 focus window, H the X11
 *  host the runtime made to hold the browsers, B a browser's own window. A toplevel is a viewable window of the process that
 *  takes WM_DELETE_WINDOW and is either a child of the root window or one the window manager manages (it sets WM_STATE on it):
 *  B takes WM_DELETE_WINDOW as well and is as large as T, but it is neither. `tops` lists them largest first. */
export function appWindows(pid) {
  const candidates = x("xdotool", "search", "--pid", String(pid)).split("\n").filter((s) => /^\d+$/.test(s));
  const info = (wid) => {
    const text = x("xwininfo", "-id", wid);
    const num = (re) => Number(text.match(re)?.[1] ?? 0);
    return { id: wid, w: num(/Width: (\d+)/), h: num(/Height: (\d+)/), viewable: /Map State: IsViewable/.test(text) };
  };
  const isToplevel = (wid) => {
    if (/window state:/.test(x("xprop", "-id", wid, "WM_STATE"))) return true;
    const tree = x("xwininfo", "-id", wid, "-tree");
    const root = tree.match(/Root window id: (0x[0-9a-f]+)/)?.[1];
    return !!root && root === tree.match(/Parent window id: (0x[0-9a-f]+)/)?.[1];
  };
  const parse = (text) =>
    text
      .split("\n")
      .map((line) => line.match(/^\s+(0x[0-9a-f]+) .*?\s(\d+)x(\d+)\+(-?\d+)\+(-?\d+)\s/))
      .filter(Boolean)
      .map((m) => ({ id: String(parseInt(m[1], 16)), w: Number(m[2]), h: Number(m[3]), x: Number(m[4]), y: Number(m[5]) }));
  const tops = candidates
    .map(info)
    .filter((w) => w.viewable && w.w >= 200 && w.h >= 150 && /WM_DELETE_WINDOW/.test(x("xprop", "-id", w.id, "WM_PROTOCOLS")) && isToplevel(w.id))
    .sort((a, b) => b.w * b.h - a.w * a.h);
  if (!tops.length) return { top: null, candidates };
  const top = tops[0].id;
  const below = parse(x("xwininfo", "-id", top, "-tree"));
  return {
    top,
    tops: tops.map((w) => w.id),
    candidates,
    focusWindows: below.filter((w) => w.w <= 2 && w.h <= 2).map((w) => w.id),
    large: below.filter((w) => w.w >= 100 && w.h >= 100).map((w) => w.id),
    below,
  };
}

/** Reads /proc: the processes of the app's tree. */
export function processTree(rootPid) {
  const read = (p) => {
    try {
      return readFileSync(p, "utf8");
    } catch {
      return null;
    }
  };
  const procs = readdirSync("/proc")
    .filter((n) => /^\d+$/.test(n))
    .map((n) => {
      const stat = read(`/proc/${n}/stat`);
      return stat && { pid: Number(n), ppid: Number(stat.slice(stat.lastIndexOf(")") + 2).split(" ")[1]) };
    })
    .filter(Boolean);
  const pids = new Set([rootPid]);
  for (let grew = true; grew; ) {
    grew = false;
    for (const p of procs) if (pids.has(p.ppid) && !pids.has(p.pid)) (pids.add(p.pid), (grew = true));
  }
  return [...pids];
}

/** Compiles a C helper of this directory once. */
export function compile(source, out, libs = ["-lX11"]) {
  if (existsSync(out)) return out;
  execFileSync("gcc", ["-O1", "-o", out, source, ...libs], { stdio: "inherit" });
  return out;
}

export const stamp = () => new Date().toISOString().slice(11, 23);
export { chromium, execFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, readlinkSync, spawn, writeFileSync };
