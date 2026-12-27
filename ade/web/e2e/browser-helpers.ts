// What the browser, local page and MCP App suites share: homes named for this milestone, a fixture server on
// 127.0.0.1, and a DevTools session that reaches the browser tab's native page, which Playwright does not list as a
// page of its own (it connected before the page existed).

import { spawn, type ChildProcess } from "node:child_process";
import { once } from "node:events";
import { existsSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync } from "node:fs";
import { createServer as createHttpServer, type RequestListener } from "node:http";
import { createServer, type AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Browser, Locator, Page } from "@playwright/test";
import { expect, NATIVE } from "./app";
import type { App as NativeApp } from "./gpui/app";
import type { Page as NativePage } from "./gpui/page";

/** A home for one app under `/tmp/ade-t3-6517-browser2-*`, as the Studio's shared /tmp asks. */
export function browserHome() {
  // Windows gives the 8.3 name of the temporary folder, which only the native call spells out.
  const root = process.platform === "win32" ? realpathSync.native(tmpdir()) : "/tmp";
  return mkdtempSync(join(root, "ade-t3-6517-browser2-"));
}

/** Removes a home once its app quit; CEF's helpers may hold it for a moment. */
export function removeHome(home: string) {
  rmSync(home, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}

/** A fixture server on 127.0.0.1, run in `cwd` so the worktree's server list finds it. `routes` maps a path to HTML. */
export async function serve(
  cwd: string,
  routes: Record<string, string>,
): Promise<{ child: ChildProcess; port: number }> {
  const child = spawn(
    process.execPath,
    [
      "-e",
      `
      const { createServer } = require("node:http");
      const routes = JSON.parse(process.argv[1]);
      const server = createServer((request, response) => {
        const path = request.url.split("?")[0];
        if (path === "/download") {
          response.setHeader("Content-Type", "application/octet-stream");
          response.setHeader("Content-Disposition", 'attachment; filename="fixture.bin"');
          response.end("bytes");
          return;
        }
        const body = routes[path];
        response.statusCode = body === undefined ? 404 : 200;
        response.setHeader("Content-Type", "text/html; charset=utf-8");
        response.end(body ?? "<title>Missing</title>");
      });
      server.listen(0, "127.0.0.1", () => console.log(String(server.address().port)));
      `,
      JSON.stringify(routes),
    ],
    { cwd, stdio: ["ignore", "pipe", "inherit"] },
  );
  const [line] = (await once(child.stdout!, "data")) as [Buffer];
  return { child, port: Number(line.toString().trim()) };
}

/** Opens the browser tab from the workspace, as the "Open browser" button does. */
export async function openBrowser(page: Page) {
  await page.getByRole("button", { name: "Open browser", exact: true }).click();
  // The dock's pane is the "Browser" region; its content is the tab, by the test id every tab of the dock carries.
  const tab = page.getByTestId("browser");
  await expect(tab).toBeVisible();
  return tab;
}

type Pages = Awaited<ReturnType<typeof chromiumPages>>;
type Target = { targetId: string; type: string; url: string; title: string };

/** How long a page has to answer a DevTools call. */
const ANSWER_MS = 5_000;

/** The browser tab's native pages, seen over the app's DevTools port. */
export async function nativePages(browser: Browser): Promise<Pages> {
  return NATIVE ? systemPages((browser as unknown as { native: NativeApp }).native) : chromiumPages(browser);
}

type SystemPage = {
  label: string;
  url: string;
  shown: boolean;
  /** The process that draws it, 0 where the system does not say. */
  process: number;
  inspected: boolean;
  zoom: number;
};

/** What a page is while a menu, a list or a dialog of the app is over it. A native view draws above every popup of a web
 *  page, so there it has to go; in the native app what opens draws above the page, which stays. */
export const UNDER_POPUP = NATIVE && process.platform !== "win32" ? "visible" : "hidden";

/** What the browser tab `id` says of itself, one behind another too, which the native app does not draw. */
export async function tabState(page: Page, id: string, name: string): Promise<string | null> {
  if (!NATIVE) return page.locator(`[data-browser-tab="${id}"]`).getAttribute(name);
  const tabs = await (page as unknown as NativePage).request<Record<string, string>[]>("tabs");
  return tabs.find((tab) => tab["browser-tab"] === id)?.[name.replace(/^data-/, "")] ?? null;
}

/** The same of the native app, whose pages are the system's: the app passes the calls on (`pages` of ade/src/e2e.rs). */
function systemPages(app: NativeApp): Pages {
  const open = () => app.request<SystemPage[]>("pages");
  const targets = async () =>
    (await open()).map(({ label, url }) => ({ targetId: label, type: "page", url, title: "" }));
  const find = async (prefix: string) => (await targets()).find((target) => target.url.startsWith(prefix));
  const reached = async (prefix: string) => {
    let target: Target | undefined;
    await expect.poll(async () => (target = await find(prefix))?.targetId ?? "").not.toBe("");
    return target!;
  };
  const send = async (prefix: string, method: string, params: Record<string, unknown>) => {
    const call = app.request<Record<string, unknown>>("call", { page: (await reached(prefix)).targetId, method, params });
    const silence = new Promise<never>((_, reject) => {
      setTimeout(() => reject(new Error(`The page did not answer ${method}.`)), ANSWER_MS).unref();
    });
    return Promise.race([call, silence]);
  };
  const evaluate = async (prefix: string, expression: string) => {
    // One the app keeps out of sight still lays out, and WebKit tells no page of its zoom: the view knows both.
    if (expression === "document.visibilityState" || expression === "devicePixelRatio") {
      await reached(prefix);
      const page = (await open()).find((each) => each.url.startsWith(prefix));
      if (expression === "devicePixelRatio") return page?.zoom;
      return page?.shown ? "visible" : "hidden";
    }
    const result = await send(prefix, "Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    return (result.result as { value?: unknown } | undefined)?.value;
  };
  return {
    targets,
    renderers: async () => 1 + new Set((await open()).map((page) => page.process)).size,
    inspectors: async () => (await open()).filter((page) => page.inspected).map((page) => page.url),
    find,
    send,
    title: async (prefix: string) => ((await find(prefix)) ? ((await evaluate(prefix, "document.title")) as string) : undefined),
    evaluate,
    ...pointer(send),
    thumb: async (prefix: string, button: "back" | "forward", x = 20, y = 20) => {
      await app.request("page_thumb", { page: (await reached(prefix)).targetId, forward: button === "forward", x, y });
    },
    crash: async (prefix: string) => {
      await app.request("crash", { page: (await reached(prefix)).targetId });
    },
    close: async () => {},
  };
}

type Send = (prefix: string, method: string, params: Record<string, unknown>) => Promise<unknown>;

/** What a user does to a page, by the protocol both kinds of page answer. */
const pointer = (send: Send) => ({
  /** Presses `key` in the page with the platform's command key, as the user would with the page focused. */
  press: async (prefix: string, key: string, code: string, shift = false) => {
    const modifiers = (process.platform === "darwin" ? 4 : 2) | (shift ? 8 : 0);
    const keyCode = key.length === 1 ? key.toUpperCase().charCodeAt(0) : 0;
    for (const type of ["rawKeyDown", "keyUp"]) {
      await send(prefix, "Input.dispatchKeyEvent", { type, modifiers, key, code, windowsVirtualKeyCode: keyCode });
    }
  },
  /** Clicks the page at a point of its own, as the user's pointer would: it gets there first, which inspecting needs. */
  click: async (prefix: string, x: number, y: number) => {
    await send(prefix, "Input.dispatchMouseEvent", { type: "mouseMoved", x, y });
    for (const type of ["mousePressed", "mouseReleased"]) {
      await send(prefix, "Input.dispatchMouseEvent", { type, x, y, button: "left", clickCount: 1 });
    }
  },
});

async function chromiumPages(browser: Browser) {
  const devtools = await browser.newBrowserCDPSession();
  let nextMessage = 1;
  const all = async () => ((await devtools.send("Target.getTargets")) as { targetInfos: Target[] }).targetInfos;
  const targets = async () => (await all()).filter((target) => target.type === "page");
  const find = async (prefix: string) => (await targets()).find((target) => target.url.startsWith(prefix));

  /** Sends `method` to the page at `prefix` over a session of the test's own; the app's session is another. */
  const send = async (prefix: string, method: string, params: Record<string, unknown>) => {
    let target: Target | undefined;
    await expect.poll(async () => (target = await find(prefix))?.targetId ?? "").not.toBe("");
    const { sessionId } = (await devtools.send("Target.attachToTarget", {
      targetId: target!.targetId,
      flatten: false,
    })) as { sessionId: string };
    try {
      const id = nextMessage++;
      const reply = new Promise<{ result?: unknown; error?: { message: string } }>((resolve) => {
        const heard = (event: { sessionId: string; message: string }) => {
          if (event.sessionId !== sessionId) return;
          const message = JSON.parse(event.message) as { id?: number; result?: unknown; error?: { message: string } };
          if (message.id !== id) return;
          devtools.off("Target.receivedMessageFromTarget", heard);
          resolve(message);
        };
        devtools.on("Target.receivedMessageFromTarget", heard);
      });
      await devtools.send("Target.sendMessageToTarget", { sessionId, message: JSON.stringify({ id, method, params }) });
      // A page whose process ended never answers; whoever asked tries again once there is a page.
      let late: ReturnType<typeof setTimeout> | undefined;
      const silence = new Promise<never>((_, reject) => {
        late = setTimeout(() => reject(new Error(`The page did not answer ${method}.`)), ANSWER_MS);
      });
      const answer = await Promise.race([reply, silence]).finally(() => clearTimeout(late));
      if (answer.error) throw new Error(answer.error.message);
      return answer.result as Record<string, unknown>;
    } finally {
      await devtools.send("Target.detachFromTarget", { sessionId }).catch(() => undefined);
    }
  };

  return {
    targets,
    /** How many processes render pages now, the window's own among them. */
    renderers: async () => {
      const { processInfo } = await devtools.send("SystemInfo.getProcessInfo");
      return processInfo.filter((each) => each.type === "renderer").length;
    },
    /** The titles of the open DevTools windows, which name the page each inspects. */
    inspectors: async () =>
      (await all()).filter((target) => target.url.startsWith("devtools://")).map((target) => target.title),
    find,
    /** One DevTools call to the page at `prefix`; what it set for its session ends with the call. */
    send,
    title: async (prefix: string) => (await find(prefix))?.title,
    /** Evaluates `expression` in the page's own world, awaiting a promise, as a click there would. */
    evaluate: async (prefix: string, expression: string) => {
      const result = await send(prefix, "Runtime.evaluate", {
        expression,
        awaitPromise: true,
        returnByValue: true,
        userGesture: true,
      });
      return (result.result as { value?: unknown } | undefined)?.value;
    },
    ...pointer(send),
    /** Presses one of a mouse's thumb buttons over the page, as a mouse with side buttons does. */
    thumb: async (prefix: string, button: "back" | "forward", x = 20, y = 20) => {
      const buttons = button === "back" ? 8 : 16;
      await send(prefix, "Input.dispatchMouseEvent", { type: "mouseMoved", x, y });
      await send(prefix, "Input.dispatchMouseEvent", { type: "mousePressed", x, y, button, buttons, clickCount: 1 });
      await send(prefix, "Input.dispatchMouseEvent", { type: "mouseReleased", x, y, button, clickCount: 1 });
    },
    /** Ends the page's process, as one that ran out of memory ends. A process that is gone sends no answer. */
    crash: async (prefix: string) => {
      let target: Target | undefined;
      await expect.poll(async () => (target = await find(prefix))?.targetId ?? "").not.toBe("");
      const { sessionId } = (await devtools.send("Target.attachToTarget", {
        targetId: target!.targetId,
        flatten: false,
      })) as { sessionId: string };
      // Detaching immediately can discard Page.crash before it reaches the renderer.
      // Keep this session until Chromium confirms the crash, distinct from the app's recovery.
      let crashed = false;
      const heard = (event: { sessionId: string; message: string }) => {
        if (event.sessionId === sessionId && JSON.parse(event.message).method === "Inspector.targetCrashed") {
          crashed = true;
        }
      };
      devtools.on("Target.receivedMessageFromTarget", heard);
      try {
        for (const method of ["Inspector.enable", "Page.crash"]) {
          const message = JSON.stringify({ id: nextMessage++, method, params: {} });
          await devtools.send("Target.sendMessageToTarget", { sessionId, message });
        }
        await expect.poll(() => crashed, { message: "Chromium reported a renderer crash" }).toBe(true);
      } finally {
        devtools.off("Target.receivedMessageFromTarget", heard);
        await devtools.send("Target.detachFromTarget", { sessionId }).catch(() => undefined);
      }
    },
    close: () => devtools.detach(),
  };
}

/** Clicks the page while it waits for a pick, until `picked` shows. On Windows the real cursor, outside the page, can send
 *  a mouse leave in the middle of the click, and the pick then misses it. */
export async function clickPicked(
  pages: Awaited<ReturnType<typeof nativePages>>,
  prefix: string,
  at: { x: number; y: number },
  picked: Locator,
) {
  await expect(async () => {
    await pages.click(prefix, at.x, at.y);
    await expect(picked).toHaveCount(1, { timeout: 2_000 });
  }).toPass({ timeout: 15_000 });
}

/** Picks the element `id` of the page at `prefix`, as the user would, and returns the note the message got. */
export async function pickElement(
  app: Page,
  pages: Awaited<ReturnType<typeof nativePages>>,
  home: string,
  prefix: string,
  id: string,
): Promise<string> {
  const tab = app.getByTestId("browser");
  await tab.getByRole("button", { name: "Pick an element for the message" }).click();
  await expect(tab.getByRole("status").filter({ hasText: "Click an element" })).toBeVisible();
  const box = (await pages.evaluate(
    prefix,
    `(() => { const r = document.getElementById("${id}").getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 }; })()`,
  )) as { x: number; y: number };
  await clickPicked(pages, prefix, box, app.getByRole("button", { name: /^Remove element-button-\d+\.md$/ }));
  await expect(tab.getByRole("status").filter({ hasText: "Attached <button> to the message." })).toBeVisible();
  const blobs = join(home, ".agents", "app", "blobs");
  let note: string | undefined;
  await expect
    .poll(() => {
      const paths = existsSync(blobs) ? readdirSync(blobs, { recursive: true, encoding: "utf8" }) : [];
      const notes = paths.filter((path) => path.endsWith(".md")).map((path) => readFileSync(join(blobs, path), "utf8"));
      return (note = notes.find((text) => text.includes(`#${id}`)));
    })
    .toBeDefined();
  return note!;
}

/** A port on 127.0.0.1 that nothing listens on now. */
export async function closedPort(): Promise<number> {
  const probe = createServer();
  await new Promise<void>((resolve) => probe.listen(0, "127.0.0.1", resolve));
  const { port } = probe.address() as AddressInfo;
  await new Promise<void>((resolve) => probe.close(() => resolve()));
  return port;
}

/**
 * A fixture server in the test's own process, for pages that answer late or only after a while: `answer` gets every
 * request. On `port` when one is given, as a server that comes up where a page was looked for.
 */
export async function listen(answer: RequestListener, port = 0): Promise<{ port: number; close: () => Promise<void> }> {
  const server = createHttpServer(answer);
  await new Promise<void>((resolve, reject) => {
    server.once("error", reject);
    server.listen(port, "127.0.0.1", resolve);
  });
  return {
    port: (server.address() as AddressInfo).port,
    close: () =>
      new Promise<void>((resolve) => {
        server.closeAllConnections();
        server.close(() => resolve());
      }),
  };
}

/** Settings → Browser, opened with the app's key; `close` leaves it with Escape. */
export async function browserSettings(page: Page) {
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("region", { name: "Settings" });
  await settings
    .getByRole("navigation", { name: "Settings pages" })
    .getByRole("button", { name: "Browser", exact: true })
    .click();
  const section = settings.locator("#browser");
  await expect(section.locator("#browser-search-engine")).toBeVisible();
  // The page opens at the chat's project, where what this device keeps is shown and takes no input.
  const device = settings
    .getByRole("tablist", { name: "Scope" })
    .getByRole("tab", { name: "This device", exact: true });
  await device.click();
  await expect(device).toHaveAttribute("aria-selected", "true");
  return {
    settings,
    section,
    /** Opens the fold at the foot of the section, where a new tab's size, zoom and colours are. */
    advanced: async () => {
      const fold = section.getByRole("button", { name: "Advanced", exact: true });
      if ((await fold.getAttribute("aria-expanded")) !== "true") await fold.click();
      await expect(section.locator("#browser-default-zoom")).toBeVisible();
    },
    // By the page's own button: a list that has been open stays in the page, hidden, and the page leaves Escape to
    // a list.
    close: async () => {
      await settings.getByRole("button", { name: "Done", exact: true }).click();
      await expect(settings).toHaveCount(0);
    },
  };
}
