import { spawn, type ChildProcess } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium, expect, test as base, type Page } from "@playwright/test";

// ADE_E2E_PORT moves every port, so two worktrees' suites can run side by side on one machine.
const PORT = Number(process.env.ADE_E2E_PORT ?? 9333);
// Past the worker's app on PORT and the bench's on PORT + 1.
// Playwright replaces a worker after a failure. Its old CEF helpers may still hold their profiles.
let nextPort = PORT + 2 + 64 * Number(process.env.TEST_WORKER_INDEX ?? 0);
// Every fake agent session streams this many chunks.
export const FAKE_CHUNKS = 200;

/** The built app, `ADE_APP`, on a home of its own, with its window driven over CDP. */
type Launch = (home: string, env?: Record<string, string>) => ReturnType<typeof launch>;

export const test = base.extend<{ launch: Launch }, { app: Page; home: string }>({
  // An app a test starts itself, on a DevTools port of its own: the port names the CEF profile too, and CEF's helper
  // processes outlive a quit for a moment, holding the profile. Killed after the test should it fail before quitting.
  // oxlint-disable-next-line no-empty-pattern
  launch: async ({}, use) => {
    const launched: ChildProcess[] = [];
    await use(async (home, env) => {
      const app = await launch(home, nextPort++, env);
      launched.push(app.process);
      return app;
    });
    // CEF shuts down on SIGTERM and can hang there, leaving the port and profile held for the next run.
    for (const child of launched) child.kill("SIGKILL");
  },
  home: [
    // Playwright reads a fixture's dependencies from the pattern of its first parameter, so it must be `{}`.
    // oxlint-disable-next-line no-empty-pattern
    async ({}, use) => use(newHome()),
    { scope: "worker" },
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

/** A home for one app: its store lands in `.agents/app` there. */
export function newHome() {
  return mkdtempSync(join(tmpdir(), "ade-e2e-"));
}

/** Starts the app on `home` with its DevTools port at `port`, and waits for its window. */
async function launch(home: string, port: number, env: Record<string, string> = {}) {
  const exe = process.env.ADE_APP;
  if (!exe) throw new Error("ADE_APP names the built app's executable");
  const child = spawn(exe, [`--remote-debugging-port=${port}`], {
    stdio: "inherit",
    env: { ...process.env, HOME: home, USERPROFILE: home, ...env },
  });
  let spawnError: Error | undefined;
  child.once("error", (error) => {
    spawnError = error;
  });
  const exited = new Promise<number | null>((resolve) => child.once("exit", resolve));
  // Playwright never sees a CEF page made after it connected, so it connects once the window's page is there.
  // A start that fails takes its process along: left running, it holds CEF and every later launch fails too.
  const started = async () => {
    await expect
      .poll(
        () => {
          if (spawnError) throw spawnError;
          if (child.exitCode !== null || child.signalCode !== null)
            throw new Error(
              `ADE exited with ${child.signalCode ?? `code ${child.exitCode}`} before opening CDP port ${port}`,
            );
          return pageTargets(port).catch(() => []);
        },
        { timeout: 30_000, message: `waiting for the ADE window on CDP port ${port}` },
      )
      .not.toHaveLength(0);
    const browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
    const page = browser.contexts()[0]!.pages()[0]!;
    await page.locator("#root > *").first().waitFor();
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
  const { browser, page } = await started().catch((error: unknown) => {
    child.kill("SIGKILL");
    throw error;
  });
  return {
    page,
    browser,
    port,
    process: child,
    /** Quits the way cmd-q does, so the app closes CEF and its helpers before the next launch takes its profile. */
    async quit() {
      await invoke(page, "quit").catch(() => {});
      await browser.close();
      return exited;
    },
  };
}

/** Starts the app again, as a link or the launcher does while it runs; resolves with that launch's exit code. */
export function launchAgain(home: string, args: string[]) {
  const exe = process.env.ADE_APP;
  if (!exe) throw new Error("ADE_APP names the built app's executable");
  const launch = spawn(exe, [`--remote-debugging-port=${PORT}`, ...args], {
    stdio: "inherit",
    env: { ...process.env, HOME: home, USERPROFILE: home },
  });
  return new Promise<number | null>((resolve) => launch.on("exit", resolve));
}

/** Calls an app command from the page, as `ade/web/src/ipc.ts` does. */
export function invoke(app: Page, command: string, args: Record<string, unknown> = {}) {
  type Tauri = { __TAURI_INTERNALS__: { invoke: (command: string, args: unknown) => Promise<unknown> } };
  return app.evaluate(([command, args]) => (window as unknown as Tauri).__TAURI_INTERNALS__.invoke(command, args), [
    command,
    args,
  ] as const);
}

/** Opens `route` the way the app does, by its hash: the window runs on and keeps its state. */
export async function show(app: Page, route: string) {
  await app.evaluate((hash) => {
    location.hash = hash;
  }, `#${route}`);
}

/** Writes `records` as the index of the store under `home`, framed as `ade-core`'s log: length, CRC-32, JSON. */
export function seedIndex(home: string, records: unknown[]) {
  writeLog(join(home, ".agents", "app"), "index.log", records);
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

function readLog(path: string): Record<string, unknown>[] {
  const bytes = readFileSync(path);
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

/** The app's windows, as CEF lists them on its DevTools port: the ones made after Playwright connected too. */
export async function pageTargets(port: number) {
  const response = await fetch(`http://127.0.0.1:${port}/json/list`);
  const targets = (await response.json()) as { id: string; type: string; url: string }[];
  return targets.filter((target) => target.type === "page");
}

/** Closes a window the way its close button does. */
export async function closeTarget(port: number, id: string) {
  await fetch(`http://127.0.0.1:${port}/json/close/${id}`);
}

export { expect };
