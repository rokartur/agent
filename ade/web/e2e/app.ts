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
import { chromium, expect as playwrightExpect, test as base, type Page } from "@playwright/test";
import {
  connectApp,
  endpointFrom,
  reservePort,
  ownedBrowser,
  pageTargets as cdpTargets,
  PortCollision,
} from "./app-cdp";
import { App as NativeApp } from "./gpui/app";
import { expect as nativeExpect } from "./gpui/expect";
import { Page as NativePage } from "./gpui/page";

/** The native app, a build with the `driver` feature: `gpui/` finds its elements as Playwright finds a page's. */
export const NATIVE = process.env.ADE_CDP ? undefined : process.env.ADE_APP;
export const expect: typeof playwrightExpect = NATIVE ? nativeExpect : playwrightExpect;

// ADE_E2E_PORT moves every port, so two worktrees' suites can run side by side on one machine.
const PORT = Number(process.env.ADE_E2E_PORT ?? 9333);
// Past the worker's app on PORT and the bench's on PORT + 1.
// Playwright replaces a worker after a failure. Its old CEF helpers may still hold their profiles.
const firstPort = PORT + 2 + 64 * Number(process.env.TEST_WORKER_INDEX ?? 0);
let nextPort = firstPort;
const live = new Map<string, number>();
const previous = new Map<string, number>();
// Every fake agent session streams this many chunks.
export const FAKE_CHUNKS = 200;

/** The built app, `ADE_APP`, on a home of its own, with its window driven over CDP. */
export type Launch = (home: string, env?: Record<string, string>, options?: LaunchOptions) => ReturnType<typeof launch>;

/** Drive the compact and desktop layouts in the same packaged window. */
export async function workspaceViewport(page: Page, width: 720 | 1100) {
  if (page instanceof NativePage) return page.setViewportSize({ width, height: width === 720 ? 620 : 780 });
  const cdp = await page.context().newCDPSession(page);
  const height = width === 720 ? 620 : 780;
  await cdp.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 2, mobile: false });
  await expect.poll(() => page.evaluate(() => [innerWidth, innerHeight, devicePixelRatio])).toEqual([width, height, 2]);
  await expect(page.locator("main.workspace")).toHaveAttribute("data-compact", String(width === 720));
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
  // Each test owns its CEF profile and live DevTools port. A failed test may leave an app running.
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
    // CEF shuts down on SIGTERM and can hang there, leaving the port and profile held for the next run.
    for (const child of launched) child.kill("SIGKILL");
  },
  home: [
    // Playwright reads a fixture's dependencies from the pattern of its first parameter, so it must be `{}`.
    // oxlint-disable-next-line no-empty-pattern
    async ({}, use) => {
      await use(newHome());
      if (process.platform !== "darwin") return;
      // On macOS CEF can recreate chrome_debug.log after its parent exits. Check once per worker,
      // including suites that only open their own homes through launch. Removing all profiles
      // can itself take longer than the assertion timeout on a busy machine. Only time retries.
      removeHomes();
      await expect
        .poll(
          async () => {
            await delay(100);
            const remaining = [...homes].filter(existsSync);
            if (remaining.length) removeHomes();
            return remaining;
          },
          { message: "CEF released this worker's test profiles" },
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

async function look(page: Page, patience = 5_000) {
  if (page.isClosed()) return "The window had closed.";
  if (page instanceof NativePage) return page.outline();
  const seen = page.evaluate(() => {
    const { tagName, ariaLabel } = document.activeElement ?? document.body;
    return `${innerWidth}×${innerHeight}, ${document.visibilityState}, focus on ${tagName} ${ariaLabel ?? ""}`;
  });
  // A window that answers but draws nothing gets no media query changes, no observers and no animation frames.
  const drawn = page.evaluate(
    () => new Promise<string>((resolve) => requestAnimationFrame(() => resolve("It draws frames."))),
  );
  // A window that hangs is a finding too, and must not hold up the next test.
  const parts = [seen, drawn, page.locator("body").ariaSnapshot({ timeout: patience })].map((part) =>
    Promise.race([part, delay(patience, "No answer from the window.")]).catch(String),
  );
  return (await Promise.all(parts)).join("\n\n");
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

// A CEF helper can recreate Library after the fixture's own cleanup. Only revisit paths made by this worker.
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
  // macOS aliases /tmp to /private/tmp. CEF, the CLI and the cleanup registry need one identity.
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
  // CEF names its debugging directory after the port under std::env::temp_dir().
  // Reusing the same port for a different home must not reuse its browser storage.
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
    // onboarding explicitly. Agent reads this override only in a CDP run.
    ADE_ONBOARDING: "off",
    // Most suites drive other agents through the same pages. agent-accounts.e2e.ts reads what a release offers.
    ADE_ALL_PROVIDERS: "on",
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
    } catch (error) {
      if (!(error instanceof PortCollision)) throw error;
    } finally {
      release();
    }
  }
  throw new Error(`No available DevTools port for the ADE worker starting at ${firstPort}`);
}

async function launchNative(
  exe: string,
  home: string,
  port: number,
  env: Record<string, string>,
  options?: LaunchOptions,
) {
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
    stdio: ["ignore", "inherit", "inherit"],
    env: {
      ...sandboxEnv(home, env, options),
      ADE_E2E_LISTEN: String(port),
      ADE_REDUCED_MOTION: "1",
      DYLD_INSERT_LIBRARIES: libraries || undefined,
    },
  });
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
  const native = new NativePage(app);
  // The page's root was there before a test began. The window's panes come with the first list of sessions; a window that
  // opens on something else has none.
  for (const until = Date.now() + 2_000; Date.now() < until; await new Promise((resolve) => setTimeout(resolve, 50))) {
    const { nodes } = await app.request<{ nodes: { data?: Record<string, string> }[] }>("tree", { window: "main" }).catch(() => ({ nodes: [] }));
    if (nodes.some(({ data }) => data?.["tab-content"] !== undefined)) break;
  }
  const page = native as unknown as Page;
  natives.set(port, page as unknown as NativePage);
  // A key pressed before the window has its first content goes nowhere.
  await page.locator("main").first().waitFor({ timeout: 5_000 }).catch(() => {});
  child.once("exit", () => natives.delete(port));
  return {
    page,
    browser: { close: async () => app.close(), native: app } as unknown as Awaited<ReturnType<typeof connectApp>>["browser"],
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

async function launchOnPort(home: string, port: number, env: Record<string, string>, options?: LaunchOptions) {
  // Read here, not once: a test may start a copy of the app, or a script that starts it.
  if (NATIVE) return launchNative(process.env.ADE_APP!, home, port, env, options);
  const exe = process.env.ADE_APP;
  if (!exe) throw new Error("ADE_APP names the built app's executable");
  const isolated = sandboxEnv(home, env, options);
  const tmp = join(home, "tmp");
  // A busy former port must not force a fresh profile. Only create links in this
  // worker's own temporary homes. Windows directory junctions need no elevation.
  if (homes.has(home) && isolated.TMPDIR === tmp && isolated.TMP === tmp && isolated.TEMP === tmp) {
    const profile = join(tmp, "cef-profile");
    const alias = join(tmp, `ade-remote-debugging-${port}`);
    mkdirSync(profile, { recursive: true });
    if (!existsSync(alias)) symlinkSync(profile, alias, process.platform === "win32" ? "junction" : "dir");
  }
  // macOS drops DYLD_ variables on the way through its own programs, such as the caffeinate around the tests.
  const libraries = [env.DYLD_INSERT_LIBRARIES, process.env.ADE_TEST_BEHIND].filter(Boolean).join(":");
  const child = spawn(exe, [`--remote-debugging-port=${port}`, ...(options?.args ?? [])], {
    stdio: ["inherit", "inherit", "pipe"],
    env: { ...isolated, DYLD_INSERT_LIBRARIES: libraries || undefined },
  });
  const exited = new Promise<number | null>((resolve) => {
    child.once("exit", resolve);
    child.once("error", () => resolve(null));
  });
  let watchdog = false;
  // A start that fails takes its process along: left running, it holds CEF and every later launch fails too.
  const started = async () => {
    const endpoint = await endpointFrom(child, port, () => {
      watchdog = true;
    });
    const { browser, page } = await connectApp(child, port, endpoint);
    const positions = process.env.ADE_TEST_POSITIONS;
    if (positions) {
      await expect
        .poll(() => readFileSync(positions, "utf8").includes(` pid ${child.pid} `), {
          message: "app window inside the selected test display",
          timeout: 15_000,
        })
        .toBe(true);
    }
    return { browser, page };
  };
  const { browser, page } = await started().catch(async (error: unknown) => {
    child.kill("SIGKILL");
    await exited;
    throw error;
  });
  return {
    page,
    browser,
    port,
    process: child,
    /** Quits the way cmd-q does, so the app closes CEF and its helpers before the next launch takes its profile. */
    async quit() {
      lastLooks.set(page, await look(page, 1_000));
      // Started first and naming the step: a quit stuck in its first two ran into the test's own timeout without a word.
      let step = "answering the command";
      const stuck = setTimeout(() => {
        console.error(`ADE ${child.pid} did not exit within 30 seconds of its quit, stuck at ${step}`);
        child.kill("SIGKILL");
      }, 30_000);
      await invoke(page, "quit").catch(() => {});
      step = "closing the DevTools connection";
      // A child that outlives the app, such as a git still cloning, holds the app's DevTools socket open for 30 s more.
      await Promise.race([browser.close(), exited]);
      step = "ending the process";
      const code = await exited;
      clearTimeout(stuck);
      if (watchdog || code !== 0)
        throw new Error(
          `ADE ${child.pid} shutdown failed (${watchdog ? "teardown watchdog" : (child.signalCode ?? code)})`,
        );
      return code;
    },
  };
}

/** Starts the app again, as a link or the launcher does while it runs; resolves with that launch's exit code. */
export function launchAgain(home: string, args: string[]) {
  const exe = process.env.ADE_APP;
  if (!exe) throw new Error("ADE_APP names the built app's executable");
  const port = live.get(home);
  if (port === undefined) throw new Error("Cannot hand a link to a test home without a running ADE instance");
  const launch = spawn(exe, [NATIVE ? "--harness" : `--remote-debugging-port=${port}`, ...args], {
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
export async function compose(page: Page, text: string, commit = false) {
  if (page instanceof NativePage) return page.keyboard.compose(text, commit);
  const input = await page.context().newCDPSession(page);
  if (commit) await input.send("Input.insertText", { text });
  else await input.send("Input.imeSetComposition", { text, selectionStart: text.length, selectionEnd: text.length });
  await input.detach();
}

/** Calls an app command from the page, as `ade/web/src/ipc.ts` does. */
export function invoke(app: Page, command: string, args: Record<string, unknown> = {}) {
  if (app instanceof NativePage) return app.invoke(command, args);
  type Tauri = { __TAURI_INTERNALS__: { invoke: (command: string, args: unknown) => Promise<unknown> } };
  return app.evaluate(([command, args]) => (window as unknown as Tauri).__TAURI_INTERNALS__.invoke(command, args), [
    command,
    args,
  ] as const);
}

/** Opens `route` the way the app does, by its hash: the window runs on and keeps its state. */
export async function show(app: Page, route: string) {
  if (app instanceof NativePage) return app.show(route);
  await app.evaluate((hash) => {
    location.hash = hash;
  }, `#${route}`);
}

/** Writes `records` as the index of the store under `home`, framed as `ade-core`'s log: length, CRC-32, JSON. */
export function seedIndex(home: string, records: unknown[]) {
  writeLog(join(home, ".agents", "app"), "index.log", records);
}

/** Writes `records` as the log of session `id` in the store under `home`. */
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

export async function pageTargets(port: number): Promise<{ id: string; type: string; url: string }[]> {
  const app = natives.get(port);
  if (!app) return cdpTargets(port);
  const windows = await app.windows();
  return Promise.all(
    windows.map(async (page) => {
      const tab = [...(await page.tree()).within()].find((node) => node.raw.data?.["pop-out"])?.raw.data?.["pop-out"];
      return { id: page.label, type: "page", url: tab ? `#/pop-out?${new URLSearchParams({ tab }).toString()}` : "#/" };
    }),
  );
}

/** CEF lists a new target before it navigates from about:blank. Wait for the requested tab and window count together. */
export async function poppedTab(
  port: number,
  kind: "chat" | "diff" | "files" | "overview" | "terminal" | "browser",
  count: number,
) {
  let id = "";
  const native = natives.get(port);
  if (native) {
    await expect
      .poll(async () => {
        const windows = await native.windows();
        id = windows.find(({ label }) => label !== "main")?.label ?? "";
        return { count: windows.length, ready: !!id };
      })
      .toEqual({ count, ready: true });
    return id;
  }
  await expect
    .poll(async () => {
      const pages = await pageTargets(port);
      const popup = pages.find(({ url }) => {
        const query = url.split("#/pop-out?")[1];
        const tab = query && new URLSearchParams(query).get("tab");
        return tab && JSON.parse(tab).kind === kind;
      });
      id = popup?.id ?? "";
      return { count: pages.length, ready: !!id };
    })
    .toEqual({ count, ready: true });
  return id;
}

/** Playwright sees only the CEF windows that existed at connection time. Attach a second observer to the popup. */
export async function withPopup(port: number, id: string, run: (page: Page) => Promise<void>, close = true) {
  const app = natives.get(port);
  if (app) {
    await run(app.window(id) as unknown as Page);
    if (close) await closeTarget(port, id);
    return;
  }
  const second = await chromium.connectOverCDP(ownedBrowser(port).endpoint);
  try {
    // The observer hears of a window's address after the browser does.
    let popup: Page | undefined;
    await expect(async () => {
      const target = (await pageTargets(port)).find((candidate) => candidate.id === id);
      popup = second
        .contexts()[0]!
        .pages()
        .find((page) => page.url() === target?.url);
      expect(popup, "The requested popup is open and Playwright sees it").toBeTruthy();
    }).toPass({ timeout: 10_000 });
    await run(popup!);
    if (close) await closeTarget(port, id);
  } finally {
    await second.close();
  }
}

/** Closes a window the way its close button does. */
export async function closeTarget(port: number, id: string) {
  const app = natives.get(port);
  if (app) return app.window(id).press();
  await ownedBrowser(port).session.send("Target.closeTarget", { targetId: id });
}

/** The pieces of text Broadcast mode paints over in a window. */
export const maskedText = (page: Page): Promise<string[]> =>
  page instanceof NativePage
    ? page.request<string[]>("covered")
    : page.evaluate(() => {
        const ranges = (CSS as unknown as { highlights: Map<string, Iterable<AbstractRange>> }).highlights.get(
          "broadcast",
        );
        return [...(ranges ?? [])].map((range) =>
          (range.startContainer.nodeValue ?? "").slice(range.startOffset, range.endOffset),
        );
      });

/** Simulate a change from the Labs panel in another window of this disposable profile. */
export async function enableThreadWindows(page: Page, enabled = true) {
  if (page instanceof NativePage) {
    const key = "agent.settings.device.v1";
    const current = JSON.parse((await page.storage(key)) ?? "{}");
    await page.storage(key, JSON.stringify({ ...current, version: 1, threadPopoutWindowsEnabled: enabled }));
    return;
  }
  await page.evaluate((enabled) => {
    const key = "agent.settings.device.v1";
    const current = JSON.parse(localStorage.getItem(key) ?? "{}");
    const newValue = JSON.stringify({ ...current, version: 1, threadPopoutWindowsEnabled: enabled });
    localStorage.setItem(key, newValue);
    window.dispatchEvent(new StorageEvent("storage", { key, newValue }));
  }, enabled);
}
