import type { ChildProcess } from "node:child_process";
import { createSocket } from "node:dgram";
import { once } from "node:events";
import { createServer } from "node:net";
import { createInterface } from "node:readline";
import { chromium, expect, type CDPSession } from "@playwright/test";

// CEF must bind TCP itself. Hold the same UDP port on loopback until startup completes, so
// competing Playwright workers cannot both probe a free TCP port and start on the same CEF profile.
// No datagrams are sent. The OS releases the reservation even if a worker crashes.
export async function reservePort(port: number) {
  if (!Number.isInteger(port) || port < 1 || port > 65535) throw new Error("Invalid ADE_E2E_PORT");
  const lock = createSocket("udp4");
  try {
    const listening = once(lock, "listening");
    lock.bind({ address: "127.0.0.1", port, exclusive: true });
    await listening;
  } catch (error) {
    lock.close();
    if ((error as NodeJS.ErrnoException).code === "EADDRINUSE") return;
    throw error;
  }
  try {
    if (await freePort(port)) return () => lock.close();
    lock.close();
  } catch (error) {
    lock.close();
    throw error;
  }
}

// Probe by binding locally. Never contact an existing server to find out what it is.
function freePort(port: number) {
  return new Promise<boolean>((resolve, reject) => {
    const probe = createServer((connection) => connection.destroy());
    probe.once("error", (error: NodeJS.ErrnoException) => {
      if (error.code === "EADDRINUSE") resolve(false);
      else reject(error);
    });
    probe.listen({ host: "127.0.0.1", port, exclusive: true }, () => probe.close(() => resolve(true)));
  });
}

export class PortCollision extends Error {}

/** CEF writes its browser's unique endpoint to the child's stderr. A competing process may
 * take the port after freePort. CEF then falls back to IPv6, which is a different listener. */
export function endpointFrom(child: ChildProcess, port: number, onWatchdog: () => void) {
  return new Promise<string>((resolve, reject) => {
    const lines = createInterface({ input: child.stderr!, crlfDelay: Infinity });
    const giveUp = setTimeout(
      () => reject(new Error(`CEF did not announce a DevTools endpoint on port ${port}`)),
      30_000,
    );
    const stop = () => {
      clearTimeout(giveUp);
      child.off("exit", exited);
      child.off("error", failed);
    };
    const failed = (error: Error) => {
      stop();
      reject(error);
    };
    const exited = (code: number | null, signal: NodeJS.Signals | null) =>
      failed(new Error(`ADE stopped before opening its window (${signal ?? code})`));
    child.once("exit", exited);
    child.once("error", failed);
    lines.on("line", (line) => {
      if (line.includes("Teardown watchdog expired")) onWatchdog();
      const announced = /^DevTools listening on (.+)$/.exec(line.trim());
      if (!announced) {
        process.stderr.write(line + "\n");
        return;
      }
      const endpoint = announced[1]!;
      stop();
      if (
        !endpoint.startsWith(`ws://127.0.0.1:${port}/devtools/browser/`) ||
        !/\/devtools\/browser\/[a-f0-9-]+$/i.test(endpoint)
      ) {
        reject(new PortCollision(`CEF could not open its own IPv4 listener on port ${port}`));
        return;
      }
      resolve(endpoint);
    });
  });
}

const owned = new Map<number, { endpoint: string; session: CDPSession }>();

export function ownedBrowser(port: number) {
  const browser = owned.get(port);
  if (!browser) throw new Error(`DevTools port ${port} is not owned by this worker`);
  return browser;
}

function isApp(url: string) {
  return /^(?:https?:\/\/tauri\.localhost|tauri:\/\/localhost)\/(?:(?:index|startup-recovery)\.html)?(?:[?#]|$)/.test(
    url,
  );
}

async function pages(session: CDPSession) {
  const { targetInfos } = await session.send("Target.getTargets");
  return targetInfos
    .filter((target) => target.type === "page")
    .map(({ targetId: id, type, url }) => ({ id, type, url }));
}

export async function pageTargets(port: number) {
  return pages(ownedBrowser(port).session);
}

export async function connectApp(child: ChildProcess, port: number, endpoint: string) {
  // CEF can open the first window, or move it to ADE's page, after the runner lists its targets. In that case
  // reconnect to the very same browser endpoint.
  for (const until = Date.now() + 30_000; Date.now() < until;) {
    const browser = await chromium.connectOverCDP(endpoint, { timeout: 15_000 });
    let connected = false;
    try {
      const session = await browser.newBrowserCDPSession();
      const { processInfo } = await session.send("SystemInfo.getProcessInfo");
      if (processInfo.find((row) => row.type === "browser")?.id !== child.pid) {
        throw new Error("The DevTools process is not the ADE instance started by this worker");
      }
      await expect
        .poll(async () => (await pages(session)).some(({ url }) => isApp(url)), {
          timeout: 30_000,
          message: "ADE opened its application window",
        })
        .toBe(true);
      for (const page of browser.contexts().flatMap((context) => context.pages())) {
        if (!isApp(page.url())) continue;
        await page
          .locator(new URL(page.url()).pathname === "/startup-recovery.html" ? "main > section" : "#root > *")
          .first()
          .waitFor();
        const label = await page.evaluate(() => {
          type Tauri = { __TAURI_INTERNALS__?: { metadata?: { currentWindow?: { label?: string } } } };
          return (window as unknown as Tauri).__TAURI_INTERNALS__?.metadata?.currentWindow?.label;
        });
        if (label !== "main") continue;
        if (child.signalCode !== null || child.exitCode !== null) throw new Error("ADE exited during startup");
        owned.set(port, { endpoint, session });
        child.once("exit", () => {
          if (owned.get(port)?.session === session) owned.delete(port);
        });
        if (process.env.ADE_TEST_BEHIND) {
          // macOS gives the page of a window kept behind no focus, and nothing in it would count as focused.
          const cdp = await page.context().newCDPSession(page);
          await cdp.send("Emulation.setFocusEmulationEnabled", { enabled: true });
        }
        connected = true;
        return { browser, page };
      }
    } finally {
      if (!connected) await browser.close();
    }
  }
  throw new Error("The launched process did not expose the ADE main window");
}
