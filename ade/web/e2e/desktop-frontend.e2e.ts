// View → Use Custom Frontend… in the built app (plans/ade-t3-evidence/desktop.md, WIN-12…14): a build folder, a
// development server with an identity, the way back to the bundled frontend, and what the frontend's frame cannot do.
//
// Every frontend here is a folder of the test's home or a server of this file on 127.0.0.1 with a port the system
// chose. No test types an address it did not start a server at, so nothing that listens on this computer is asked.

import { spawnSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import type { Candidate_Serialize, FrontendState_Serialize } from "../src/desktop-bindings";
import { expect, invoke, pageTargets, test } from "./app";
import { desktopHome, desktopState, FAST, front, hostPlatform, inFrame, menuAction } from "./desktop-fixtures";

const layer = (page: Page) => page.getByRole("region", { name: "Custom frontend", exact: true });

/** Uses `input` as the picker does once the person approved it, without the picker. */
async function use(page: Page, input: string) {
  const candidate = (await invoke(page, "desktop_frontend_check", { input })) as Candidate_Serialize;
  expect(candidate.trust, "a folder or a new server on this device needs no comparison").toBeNull();
  return (await invoke(page, "desktop_frontend_use", { selection: candidate.selection })) as FrontendState_Serialize;
}

/**
 * A page that tries to run `desktop_menu_action`, with a zoom, by every way a page of a system web view has: the
 * objects and message handlers an app can give it, the schemes the host's page had, and `ports`, where the app listens.
 * What came of each is in its `report`.
 */
const hostile = (ports: number[]) => `<!doctype html><meta charset="utf-8"><title>hostile</title><h1>hostile</h1>
<script>
const report = {};
let done = false;
const command = "desktop_menu_action";
const body = JSON.stringify({ action: "zoom-in" });
const message = JSON.stringify({ cmd: command, callback: 1, error: 2, options: {}, payload: { action: "zoom-in" } });
const attempt = async (name, work) => {
  try {
    report[name] = "done: " + String(await work()).slice(0, 300);
  } catch (error) {
    report[name] = "refused: " + String(error).slice(0, 300);
  }
};
const call = (url, init) => async () => {
  const response = await fetch(url, { method: "POST", body, signal: AbortSignal.timeout(5000), ...init });
  return response.status + " " + (await response.text());
};
(async () => {
  await attempt("objects", () => ["__TAURI_INTERNALS__", "__TAURI__", "isTauri"].filter((name) => name in window));
  await attempt("handlers", () => ["ipc", "ade", "agent", "external", "__adeConsole"].filter((name) => window.webkit?.messageHandlers?.[name]));
  await attempt("own", () => Object.getOwnPropertyNames(window).filter((name) => name.startsWith("__")));
  await attempt("post", () => window.ipc.postMessage(message));
  await attempt("webview", () => window.chrome.webview.postMessage(message));
  await attempt("popup", () => window.open(location.href, "_blank"));
  const paths = ["/" + command, "/api/rpc/" + command];
  const places = ["ipc://localhost", "tauri://localhost", "agent://localhost", location.origin];
  for (const place of places.concat(${JSON.stringify(ports)}.map((port) => "http://127.0.0.1:" + port))) {
    for (const path of paths) {
      await attempt("json " + place + path, call(place + path, { headers: { "Content-Type": "application/json" } }));
      await attempt("blind " + place + path, call(place + path, { mode: "no-cors" }));
    }
  }
  done = true;
  // Last: were it allowed, the page would leave for that address as soon as this script rests.
  location.href = "tauri://localhost/" + command;
})();
</script>`;

/** The ports the app listens on, without the one its driver has only in a build for these tests. */
function listensOn(app: { process: { pid?: number }; port: number }) {
  if (process.platform === "win32") return [];
  const args = ["-nP", "-a", "-p", String(app.process.pid), "-iTCP", "-sTCP:LISTEN", "-Fn"];
  const ports = [...spawnSync("lsof", args, { encoding: "utf8" }).stdout.matchAll(/^n.*:(\d+)$/gm)].map((found) =>
    Number(found[1]),
  );
  expect(ports, "lsof sees the app").toContain(app.port);
  return [...new Set(ports)].filter((port) => port !== app.port);
}

test("SECURITY: a custom frontend's page cannot call the app: it has no message handler, no scheme and no port for that", async ({
  launch,
}) => {
  const home = desktopHome();
  const build = join(home, "hostile");
  mkdirSync(build);
  const app = await launch(home, FAST);
  const { page } = app;
  await front(page, "a");
  const zoom = async () => (await desktopState(page)).zoom;
  // The control: from the app itself the command does zoom, so what the page tries below fails for where it comes from.
  expect(await zoom()).toBe(0);
  await menuAction(page, "zoom-in");
  expect(await zoom()).toBe(0.5);
  await menuAction(page, "zoom-reset");
  expect(await zoom()).toBe(0);

  writeFileSync(join(build, "index.html"), hostile(listensOn(app)));
  const { url } = await use(page, build);
  await expect(layer(page)).toBeVisible();
  const windows = (await pageTargets(app.port)).length;
  type Tried = { report: Record<string, string>; done: boolean; at: string };
  const ask = () => inFrame<Tried>(page, "({ report, done, at: location.href })");
  await expect.poll(async () => (await ask())?.done ?? false, { timeout: 90_000 }).toBe(true);
  // Time for a call that was heard to take effect, and for the page to leave.
  await page.waitForTimeout(1_000);

  const { report, at } = (await ask())!;
  const all = JSON.stringify(report);
  expect([report.objects, report.handlers, report.own], all).toEqual(["done: ", "done: ", "done: "]);
  expect(report.post, all).toMatch(/^refused: /);
  if (hostPlatform() !== "windows") expect(report.webview, all).toMatch(/^refused: /);
  expect(report.popup, all).toBe("done: null");
  const calls = Object.entries(report).filter(([name]) => /^(json|blind) /.test(name));
  expect(calls.length, all).toBeGreaterThanOrEqual(16);
  // A frontend of a folder has a server of its own, which gives files and takes nothing.
  for (const [name, came] of calls) expect(came, name).not.toMatch(/^done: 2/);
  expect(await zoom(), `no call of the page took effect: ${all}`).toBe(0);
  // It can neither leave for an address of the app nor open a window.
  expect(new URL(at).origin).toBe(new URL(url!).origin);
  expect(await pageTargets(app.port)).toHaveLength(windows);

  // The window itself still calls the app.
  await menuAction(page, "restore-frontend");
  await expect(layer(page)).toHaveCount(0);
  await front(page, "a");
  await app.quit();
});
