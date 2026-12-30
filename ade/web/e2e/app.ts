import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  realpathSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { test as base, type expect as Expect, type Page } from "@playwright/test";
import { App as NativeApp } from "./gpui/app";
import { expect as nativeExpect } from "./gpui/expect";
import { Page as NativePage } from "./gpui/page";
import { reservePort } from "./ports";

export const expect = nativeExpect as typeof Expect;

// ADE_E2E_PORT moves every port, so two worktrees' suites can run side by side on one machine.
const PORT = Number(process.env.ADE_E2E_PORT ?? 9333);
// Past the worker's app on PORT and the bench's on PORT + 1.
// Playwright replaces a worker after a failure, and the old one's app may still run.
const firstPort = PORT + 2 + 64 * Number(process.env.TEST_WORKER_INDEX ?? 0);
let nextPort = firstPort;
const live = new Map<string, number>();
const previous = new Map<string, number>();
// Every fake agent session streams this many chunks.
export const FAKE_CHUNKS = 200;

/** A font with serifs and one of fixed width that the system has; the app names only fonts it finds. */
export const [SERIF, MONO] =
  process.platform === "linux" ? ["Liberation Serif", "Liberation Mono"] : ["Georgia", "Courier New"];

/** The built app, `ADE_APP`, on a home of its own: `gpui/` finds its elements as Playwright finds a page's. */
export type Launch = (home: string, env?: Record<string, string>, options?: LaunchOptions) => ReturnType<typeof launch>;

/** The native window behind the page a test holds. */
export const native = (page: Page) => page as unknown as NativePage;

/** Drive the compact and desktop layouts in the same window. */
export function workspaceViewport(page: Page, width: 720 | 1100) {
  return native(page).setViewportSize({ width, height: width === 720 ? 620 : 780 });
}

export async function backToThread(page: Page) {
  const back = page.getByRole("button", { name: "Go back", exact: true });
  const drawer = page.getByRole("dialog", { name: "Threads", exact: true });
  if ((await page.locator("main.workspace").getAttribute("data-compact")) === "true") {
    await expect(back).toBeHidden();
    await page.getByRole("button", { name: "Toggle main sidebar", exact: true }).click();
    await expect(drawer).toBeVisible();
  }
  await expect(back).toBeVisible();
  await back.click();
  await expect(drawer).toHaveCount(0);
}

export const test = base.extend<{ launch: Launch }, { app: Page; home: string }>({
  // Each test owns its home and port. A failed test may leave an app running.
  // oxlint-disable-next-line no-empty-pattern
  launch: async ({}, use) => {
    const launched: ChildProcess[] = [];
    const pages: Page[] = [];
    await use(async (home, env, options) => {
      const app = await launch(home, options?.preferredPort, env, options);
      launched.push(app.process);
      pages.push(app.page);
      return app;
    });
    if (base.info().status !== base.info().expectedStatus)
      for (const page of pages) explain(lastLooks.get(page) ?? (await look(page)));
    for (const child of launched) child.kill("SIGKILL");
  },
  home: [
    // Playwright reads a fixture's dependencies from the pattern of its first parameter, so it must be `{}`.
    // oxlint-disable-next-line no-empty-pattern
    async ({}, use) => {
      await use(newHome());
      if (process.platform !== "darwin") return;
      // A helper of the app may write into its home after it. Check once per worker, including suites that only open
      // their own homes through launch. Removing them all can take longer than the assertion's timeout.
      removeHomes();
      await expect
        .poll(
          async () => {
            await delay(100);
            const remaining = [...homes].filter(existsSync);
            if (remaining.length) removeHomes();
            return remaining;
          },
          { message: "nothing holds this worker's homes" },
        )
        .toEqual([]);
    },
    { scope: "worker", auto: process.platform === "darwin" },
  ],
  app: [
    async ({ home }, use) => {
      const app = await launch(home, PORT, { ADE_FAKE_CHUNKS: String(FAKE_CHUNKS), ADE_FAKE_RATE: "1000" });
      await use(app.page);
      await app.browser.close();
      app.process.kill("SIGKILL");
    },
    { scope: "worker" },
  ],
});

/** What each window showed as its app quit. A test quits its app on the way out, before Playwright counts it as failed. */
const lastLooks = new WeakMap<Page, string>();

/** The running native apps by the port each answers on. */
const natives = new Map<number, NativePage>();

async function look(page: Page) {
  return page.isClosed() ? "The window had closed." : native(page).outline();
}

/**
 * After a failed test, leaves what the window shows where CI collects reports from: Playwright describes the pages of
 * its own fixtures alone.
 */
function explain(shown: string) {
  const info = base.info();
  let folder: string;
  for (let count = 1; existsSync((folder = info.outputPath(`window-${count}`))); count++);
  mkdirSync(folder, { recursive: true });
  writeFileSync(join(folder, "error-context.md"), `# ${info.title}\n\n${shown}\n`);
}

// A helper can write into a home after the fixture's own cleanup. Only revisit paths made by this worker.
const homes = new Set<string>();

function removeHomes() {
  for (const path of homes) removeHome(path);
}

/** Removes a home once its test ended. Windows holds the folder while a helper still runs: the worker's exit tries again. */
export function removeHome(home: string) {
  try {
    rmSync(home, { recursive: true, force: true, maxRetries: 5 });
  } catch (error) {
    if (process.platform !== "win32") throw error;
  }
}

/** A home for one app: its store lands in `.agents/app` there. */
export function newHome(prefix: "ade-t3-e2e-" | "ade-t3-serve-" = "ade-t3-e2e-", name?: string) {
  const root = process.platform !== "win32" && Buffer.byteLength(tmpdir()) > 52 ? "/tmp" : tmpdir();
  // macOS aliases /tmp to /private/tmp. The app, the CLI and the cleanup registry need one identity.
  // Windows gives the 8.3 name of the temporary folder, which only the native call spells out.
  const named = name && join(root, prefix + name);
  if (named) {
    rmSync(named, { recursive: true, force: true });
    mkdirSync(named);
  }
  const home = realpathSync.native(named || mkdtempSync(join(root, prefix)));
  if (!homes.size) process.once("exit", removeHomes);
  homes.add(home);
  return home;
}

// Tools of the user's accounts, which a GitHub runner has in /usr/bin and a test that names only system folders does not expect.
const ACCOUNT_TOOLS = new Set(["gh", "glab", "az", "fj", "gt", "cafe"]);
let system: string | undefined;

/** `path` with Linux's system folders replaced by links to the same programs, less the account tools. */
function systemPath(path: string) {
  if (process.platform !== "linux" || ![...ACCOUNT_TOOLS].some((tool) => existsSync(join("/usr/bin", tool))))
    return path;
  if (!system) {
    const folder = mkdtempSync(join(tmpdir(), "ade-t3-system-"));
    process.once("exit", () => rmSync(folder, { recursive: true, force: true }));
    for (const from of ["/usr/bin", "/bin"])
      for (const name of readdirSync(from))
        if (!ACCOUNT_TOOLS.has(name) && !existsSync(join(folder, name))) {
          rmSync(join(folder, name), { force: true });
          symlinkSync(join(from, name), join(folder, name));
        }
    system = folder;
  }
  const folder = system;
  return path
    .split(delimiter)
    .map((dir) => (dir === "/usr/bin" || dir === "/bin" ? folder : dir))
    .join(delimiter);
}

export type LaunchOptions = { inheritEnv?: boolean; preferredPort?: number; args?: string[]; bundled?: boolean };

export function sandboxEnv(home: string, env: Record<string, string>, options?: LaunchOptions) {
  // A test that wants the CLI supplies a PATH with its own executable and provider configuration.
  const agent = process.platform === "win32" ? "agent.exe" : "agent";
  const path = (process.env.PATH ?? "")
    .split(delimiter)
    .filter((dir) => dir && !existsSync(join(dir, agent)))
    .join(delimiter);
  const base =
    options?.inheritEnv === false
      ? Object.fromEntries(
          [
            "SystemRoot",
            "WINDIR",
            "ComSpec",
            "PATHEXT",
            "TMPDIR",
            "TEMP",
            "TMP",
            "DISPLAY",
            "XAUTHORITY",
            "WAYLAND_DISPLAY",
            "XDG_RUNTIME_DIR",
            "LANG",
            "LC_ALL",
          ].map((key) => [key, process.env[key]]),
        )
      : process.env;
  const tmp = join(home, "tmp");
  mkdirSync(tmp, { recursive: true });
  return {
    ...base,
    PATH: path,
    HOME: home,
    USERPROFILE: home,
    CFFIXED_USER_HOME: home,
    TMPDIR: tmp,
    TMP: tmp,
    TEMP: tmp,
    // These profiles begin after setup. The first-run suite opts into
    // onboarding explicitly. Agent reads this override only in a build with the driver.
    ADE_ONBOARDING: "off",
    // Most suites drive other agents through the same pages. agent-accounts.e2e.ts reads what a release offers.
    ADE_ALL_PROVIDERS: "on",
    // The agents of the tests are on PATH; without this the app takes its own.
    ADE_BUILT_IN_AGENT: "off",
    ...env,
    ...(env.PATH ? { PATH: systemPath(env.PATH) } : {}),
  };
}

/** A restart prefers its old port and always uses the same home. */
async function launch(home: string, preferred?: number, env: Record<string, string> = {}, options?: LaunchOptions) {
  for (let attempt = 0; attempt < 64; attempt++) {
    const port = (attempt === 0 ? (preferred ?? previous.get(home)) : undefined) ?? nextPort++;
    if (nextPort === firstPort + 62) nextPort = firstPort;
    const release = await reservePort(port);
    if (!release) continue;
    try {
      const app = await launchOnPort(home, port, env, options);
      live.set(home, port);
      previous.set(home, port);
      app.process.once("exit", () => {
        if (live.get(home) === port) live.delete(home);
      });
      return app;
    } finally {
      release();
    }
  }
  throw new Error(`No available port for the ADE worker starting at ${firstPort}`);
}

async function launchOnPort(home: string, port: number, env: Record<string, string>, options?: LaunchOptions) {
  // Read here, not once: a test may start a copy of the app, or a script that starts it.
  let exe = process.env.ADE_APP;
  if (!exe) throw new Error("ADE_APP names the built app's executable");
  // macOS drops DYLD_ variables on the way through its own programs, such as the caffeinate around the tests.
  const libraries = [env.DYLD_INSERT_LIBRARIES, process.env.ADE_TEST_BEHIND].filter(Boolean).join(":");
  // The build under test is a bare executable; what it does only inside an app needs one around it.
  if (options?.bundled && process.platform === "darwin") {
    const inside = join(home, "Agent.app", "Contents", "MacOS");
    mkdirSync(inside, { recursive: true });
    if (!existsSync(join(inside, "ade"))) symlinkSync(exe, join(inside, "ade"));
    exe = join(inside, "ade");
  }
  const child = spawn(exe, ["--harness", ...(options?.args ?? [])], {
    // A test may read what the app prints for its log; the run's own output has it either way.
    stdio: ["ignore", "inherit", "pipe"],
    env: {
      ...sandboxEnv(home, env, options),
      ADE_E2E_LISTEN: String(port),
      ADE_REDUCED_MOTION: "1",
      DYLD_INSERT_LIBRARIES: libraries || undefined,
    },
  });
  child.stderr.pipe(process.stderr, { end: false });
  const exited = new Promise<number | null>((resolve) => {
    child.once("exit", resolve);
    child.once("error", () => resolve(null));
  });
  const app = await NativeApp.connect(port, () => child.exitCode === null && child.signalCode === null).catch(
    async (error: unknown) => {
      // What ended it, if it ended by itself.
      await Promise.race([exited, new Promise((resolve) => setTimeout(resolve, 500))]);
      const ended = child.signalCode ?? child.exitCode;
      child.kill("SIGKILL");
      if (ended === null) throw error;
      throw new Error(`the app ended as it started (${ended})`, { cause: error });
    },
  );
  const window = new NativePage(app);
  // The page's root was there before a test began. The window's panes come with the first list of sessions; a window that
  // opens on something else has none.
  for (const until = Date.now() + 2_000; Date.now() < until; await new Promise((resolve) => setTimeout(resolve, 50))) {
    const { nodes } = await app
      .request<{ nodes: { data?: Record<string, string> }[] }>("tree", { window: "main" })
      .catch(() => ({ nodes: [] }));
    if (nodes.some(({ data }) => data?.["tab-content"] !== undefined)) break;
  }
  const page = window as unknown as Page;
  natives.set(port, window);
  // A key pressed before the window has its first content goes nowhere.
  await page
    .locator("main")
    .first()
    .waitFor({ timeout: 5_000 })
    .catch(() => {});
  // gpui opens a window no larger than the screen, which is 1024x768 on GitHub's machines.
  const size = await window.tree().then(
    ({ shown }) => shown.size,
    () => undefined,
  );
  if (size && (size[0] < 1100 || size[1] < 780)) await window.setViewportSize({ width: 1100, height: 780 });
  child.once("exit", () => natives.delete(port));
  return {
    page,
    browser: { close: async () => app.close(), native: app },
    port,
    process: child,
    async quit() {
      lastLooks.set(page, await look(page).catch(String));
      const stuck = setTimeout(() => {
        console.error(`ADE ${child.pid} did not exit within 30 seconds of its quit`);
        child.kill("SIGKILL");
      }, 30_000);
      await invoke(page, "quit").catch(() => {});
      const code = await exited;
      clearTimeout(stuck);
      if (code !== 0) throw new Error(`ADE ${child.pid} shutdown failed (${child.signalCode ?? code})`);
      return code;
    },
  };
}

/** Starts the app again, as a link or the launcher does while it runs; resolves with that launch's exit code. */
export function launchAgain(home: string, args: string[]) {
  const exe = process.env.ADE_APP;
  if (!exe) throw new Error("ADE_APP names the built app's executable");
  if (!live.has(home)) throw new Error("Cannot hand a link to a test home without a running ADE instance");
  const launch = spawn(exe, ["--harness", ...args], {
    stdio: "inherit",
    env: sandboxEnv(home, {}),
  });
  return new Promise<number | null>((resolve) => launch.on("exit", resolve));
}

/** Whether `windowsOf` can ask here. On Windows only in CI: the tests that use it change the user's own Run key. */
export const seesWindows = process.platform === "darwin" || (process.platform === "win32" && !!process.env.CI);

const mainWindow = (pid: number, script: string) =>
  execFileSync(
    "powershell.exe",
    ["-NoProfile", "-NonInteractive", "-Command", `$app = Get-Process -Id ${pid}; ${script}`],
    {
      encoding: "utf8",
    },
  ).trim();

/** How many windows of the app `pid` are on the screen, as the system tells it. */
export function windowsOf(pid: number) {
  // With the window hidden Windows still names one: winit's own, which has no title and nothing drawn in it.
  if (process.platform === "win32") return Number(mainWindow(pid, "[int]($app.MainWindowTitle -ne '')"));
  const script = `ObjC.import("CoreGraphics");
    const all = ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo(1 | 16, 0)));
    all.filter((one) => one.kCGWindowOwnerPID === ${pid} && one.kCGWindowLayer === 0 && one.kCGWindowBounds.Width > 300).length`;
  return Number(execFileSync("osascript", ["-l", "JavaScript", "-e", script], { encoding: "utf8" }));
}

/** Closes the main window: the title bar's button on Windows, the menu's Close Window elsewhere. */
export async function closeWindow(page: Page, pid: number) {
  if (process.platform === "win32") expect(mainWindow(pid, "$app.CloseMainWindow()")).toBe("True");
  else await invoke(page, "desktop_menu_action", { action: "close-window" });
}

/** What an input method does in the focused place: shows `text` while it is composed, or with `commit` writes it. */
export function compose(page: Page, text: string, commit = false) {
  return native(page).keyboard.compose(text, commit);
}

/** Calls an app command, by the name and with the arguments the paired phone's page has for it. */
/** The dialogs over the page: the settings and the usage page are dialogs of their own. */
export const dialogOver = (page: Page) =>
  page.getByRole("dialog").filter({ hasNot: page.getByRole("region", { name: /^(Settings|Usage)$/ }) });

export function invoke(app: Page, command: string, args: Record<string, unknown> = {}) {
  return native(app).invoke(command, args);
}

/** Opens `route`: the window runs on and keeps its state. */
export function show(app: Page, route: string) {
  return native(app).show(route);
}

/** Writes `records` as the index of the store under `home`, framed as `ade-core`'s log: length, CRC-32, JSON. */
export function seedIndex(home: string, records: unknown[]) {
  writeLog(join(home, ".agents", "app"), "index.log", records);
}

/** `seedIndex` with the right panel open on the diff, the files and the overview, as older releases left it. */
export function seedDocked(home: string, records: unknown[]) {
  const own = records.some((record) => (record as { kind?: string }).kind === "layout");
  seedIndex(home, own ? records : [...records, dockedLayout]);
}

const dockedLayout = {
  kind: "layout",
  dock: {
    version: 2,
    layout: {
      left: null,
      bottom: null,
      center: { kind: "tabs", tabs: [{ kind: "chat" }], active: 0 },
      right: {
        open: true,
        size: 540,
        node: { kind: "tabs", tabs: [{ kind: "diff" }, { kind: "files" }, { kind: "overview" }], active: 0 },
      },
    },
  },
};

/**
 * Off macOS the window's own shortcuts are on Ctrl, as in T3 Code, and come before the CLI's Ctrl keys. Takes those of
 * `commands` away, as a user can in keybindings.json, so the CLI's key on the same press reaches the thread.
 */
export function freeCliKeys(home: string, ...commands: string[]) {
  if (process.platform === "darwin") return;
  const app = join(home, ".agents", "app");
  mkdirSync(app, { recursive: true });
  writeFileSync(join(app, "keybindings.json"), JSON.stringify(Object.fromEntries(commands.map((id) => [id, null]))));
}

/** Writes `records` as the log of session `id` in the store under `home`. */
export function seedSession(home: string, id: string, records: unknown[]) {
  writeLog(join(home, ".agents", "app", "sessions"), `${id}.log`, records);
}

function writeLog(dir: string, name: string, records: unknown[]) {
  mkdirSync(dir, { recursive: true });
  const frames = records.map((record) => {
    const payload = Buffer.from(JSON.stringify(record));
    const head = Buffer.alloc(8);
    head.writeUInt32LE(payload.length, 0);
    head.writeUInt32LE(crc32(payload), 4);
    return Buffer.concat([head, payload]);
  });
  writeFileSync(join(dir, name), Buffer.concat(frames));
}

/** The records of the index under `home`. */
export function readIndex(home: string) {
  return readLog(join(home, ".agents", "app", "index.log"));
}

/** The records of session `id`'s log under `home`. */
export function readSession(home: string, id: string) {
  return readLog(join(home, ".agents", "app", "sessions", `${id}.log`));
}

/** Reads a file the app may hold: a lock on Windows, unlike one elsewhere, also refuses other readers for its moment. */
export function readShared(path: string) {
  for (let attempt = 0; ; attempt++) {
    try {
      return readFileSync(path);
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== "EBUSY" || attempt === 40) throw error;
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 50);
    }
  }
}

function readLog(path: string): Record<string, unknown>[] {
  const bytes = readShared(path);
  const records = [];
  for (let at = 0; at + 8 <= bytes.length;) {
    const length = bytes.readUInt32LE(at);
    records.push(JSON.parse(bytes.subarray(at + 8, at + 8 + length).toString()));
    at += 8 + length;
  }
  return records;
}

function crc32(bytes: Buffer) {
  let crc = 0xffffffff;
  for (const byte of bytes) {
    crc ^= byte;
    for (let bit = 0; bit < 8; bit++) crc = crc & 1 ? (crc >>> 1) ^ 0xedb88320 : crc >>> 1;
  }
  return (crc ^ 0xffffffff) >>> 0;
}

const windowsOn = (port: number) => {
  const app = natives.get(port);
  if (!app) throw new Error(`No app of this worker answers on port ${port}`);
  return app;
};

export async function pageTargets(port: number): Promise<{ id: string; type: string; url: string }[]> {
  return Promise.all(
    (await windowsOn(port).windows()).map(async (page) => {
      const tab = [...(await page.tree()).within()].find((node) => node.raw.data?.["pop-out"])?.raw.data?.["pop-out"];
      return { id: page.label, type: "page", url: tab ? `#/pop-out?${new URLSearchParams({ tab }).toString()}` : "#/" };
    }),
  );
}

/** The window a tab was popped out into, once `count` windows are open. */
export async function poppedTab(port: number, count: number) {
  let id = "";
  await expect
    .poll(async () => {
      const windows = await windowsOn(port).windows();
      id = windows.find(({ label }) => label !== "main")?.label ?? "";
      return { count: windows.length, ready: !!id };
    })
    .toEqual({ count, ready: true });
  return id;
}

export async function withPopup(port: number, id: string, run: (page: Page) => Promise<void>, close = true) {
  await run(windowsOn(port).window(id) as unknown as Page);
  if (close) await closeTarget(port, id);
}

/** Closes a window the way its close button does. */
export async function closeTarget(port: number, id: string) {
  return windowsOn(port).window(id).press();
}

/** The pieces of text Broadcast mode paints over in a window. */
export const maskedText = (page: Page) => native(page).request<string[]>("covered");

/** Simulate a change from the Labs panel in another window of this disposable profile. */
export async function enableThreadWindows(page: Page, enabled = true) {
  const key = "agent.settings.device.v1";
  const current = JSON.parse((await native(page).storage(key)) ?? "{}");
  await native(page).storage(key, JSON.stringify({ ...current, version: 1, threadPopoutWindowsEnabled: enabled }));
}
