// View → Use Custom Frontend… in the built app (plans/ade-t3-evidence/desktop.md, WIN-12…14): a build folder, a
// development server with an identity, the way back to the bundled frontend, and what the frontend's frame cannot do.
//
// Every frontend here is a folder of the test's home or a server of this file on 127.0.0.1 with a port the system
// chose. No test types an address it did not start a server at, so nothing that listens on this computer is asked.

import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Locator, Page } from "@playwright/test";
import type { Candidate_Serialize, FrontendState_Serialize } from "../src/desktop-bindings";
import { expect, invoke, pageTargets, test } from "./app";
import {
  buildFolder,
  composer,
  desktopHome,
  desktopState,
  devServer,
  FAST,
  FRAME,
  frameShows,
  front,
  frontendPage,
  frontendState,
  hostPlatform,
  inFrame,
  menuAction,
  notice,
  run,
} from "./desktop-fixtures";

const FOLDER_HINT = "Enter the full path to a build folder containing index.html.";
const SERVER_HINT =
  "Enter the root URL of a running Agent development server on this device, your LAN or your tailnet.";
const HTTPS_HINT =
  "Agent loads a development server over http:// only. Enter its http:// address on this device, your LAN or your tailnet.";
/** How long the frame may take to load a page again: the folder is read every 300 ms, a server is asked every second. */
const SOON = { timeout: 20_000 };

test.describe.configure({ timeout: 150_000 });

const layer = (page: Page) => page.getByRole("region", { name: "Custom frontend", exact: true });
const picker = (page: Page, title = "Custom frontend") => page.getByRole("dialog", { name: title, exact: true });
const source = (page: Page) => picker(page).getByRole("textbox", { name: "Development server URL or build folder" });
const unavailable = (page: Page) => layer(page).getByRole("heading", { name: "Custom frontend unavailable" });
const shows = async (page: Page) => (await frameShows(page))?.shows ?? null;

/** Where the keyboard lands is checked without ending the test at a miss: the rest of a flow is still worth its check. */
const softly = expect.configure({ soft: true });

/**
 * Typing goes to `target`. Asked of the document, not of the desktop: a test's window is not the one in front, so the
 * system counts nothing in it as focused, and `toBeFocused` would miss whatever the page did.
 */
async function takesKeyboard(target: Locator, when: string) {
  await expect(target).toBeVisible();
  await softly
    .poll(() => target.evaluate((element) => element === document.activeElement), { message: `the keyboard ${when}` })
    .toBe(true);
}

/** What the app keeps for the next launch. */
function savedFrontend(home: string) {
  const file = join(home, ".agents", "app", "desktop.json");
  return existsSync(file)
    ? ((JSON.parse(readFileSync(file, "utf8")) as { frontend?: unknown }).frontend ?? null)
    : null;
}

const USE_ROW = "View › Use Custom Frontend…";
const RESTORE_ROW = "View › Restore Bundled Frontend";

/** The View menu's rows about the frontend, as the built menu has them: from "Use Custom Frontend…" to the next line. */
async function frontendRows(page: Page) {
  const rows = (await desktopState(page)).menu;
  const from = rows.indexOf(USE_ROW);
  return rows.slice(from, rows.indexOf("View › ---", from));
}

/** Uses `input` as the picker does once the person approved it, without the picker. */
async function use(page: Page, input: string) {
  const candidate = (await invoke(page, "desktop_frontend_check", { input })) as Candidate_Serialize;
  expect(candidate.trust, "a folder or a new server on this device needs no comparison").toBeNull();
  return (await invoke(page, "desktop_frontend_use", { selection: candidate.selection })) as FrontendState_Serialize;
}

/** Runs a palette command while the frontend's layer is up: the keys go to the window's own bar, not to the frame. */
async function runOverLayer(page: Page, title: string) {
  await layer(page).getByText("Custom frontend", { exact: true }).first().click();
  await run(page, title);
}

/**
 * Trusts what the picker holds, over a frontend that is in use. Chromium sends a click to the frame that was under the
 * pointer until it has drawn the picker above it, and then the picker still waits for one.
 */
async function trustOverLayer(page: Page) {
  const trust = picker(page).getByRole("button", { name: "Trust and Use" });
  await expect(async () => {
    if (await trust.isVisible()) await trust.click({ timeout: 1_000 });
    await expect(picker(page)).toHaveCount(0, { timeout: 2_000 });
  }).toPass({ timeout: 15_000 });
}

test("WIN-12: Use Custom Frontend… takes a build folder with index.html after Trust and Use, refuses what is none, and loads it at the next launch", async ({
  launch,
}) => {
  const home = desktopHome();
  const empty = join(home, "empty");
  mkdirSync(empty);
  // The app names a folder by the path it resolves to.
  const build = realpathSync(buildFolder(join(home, "build"), "first build"));
  // "Browse…" answers with the build folder, as the system's folder chooser would.
  const env = { ...FAST, ADE_FAKE_PICKED_FOLDER: build };
  const app = await launch(home, env);
  const { page } = app;
  await front(page, "a");
  await composer(page).fill("a draft under the frontend");
  expect(await frontendRows(page), "nothing to restore while the bundled frontend is in use").toEqual([USE_ROW]);

  await menuAction(page, "custom-frontend");
  await takesKeyboard(source(page), "is in the address when the picker opens");
  await expect(picker(page)).toContainText("Agent will load this frontend at startup. Switch back anytime from View.");
  await expect(picker(page)).toContainText("Only use code you trust.");
  await expect(picker(page)).toContainText("It cannot read your sessions, files or settings and cannot run commands");
  const trust = picker(page).getByRole("button", { name: "Trust and Use" });
  await expect(trust, "nothing to trust yet").toBeDisabled();

  // What is no build folder and no development server is refused where it was typed, and nothing is kept. None of
  // these is asked over the network: each is refused by its form.
  const refused: [string, string][] = [
    [empty, FOLDER_HINT],
    [join(home, "nowhere"), FOLDER_HINT],
    ["build", FOLDER_HINT],
    ["https://127.0.0.1:5173", HTTPS_HINT],
    ["http://127.0.0.1:5173/app", SERVER_HINT],
    ["http://example.com:5173", SERVER_HINT],
  ];
  for (const [typed, hint] of refused) {
    await source(page).fill(typed);
    await expect(picker(page).getByText(hint), "typing takes the last refusal away").toHaveCount(0);
    await expect(source(page)).not.toHaveAttribute("aria-invalid", "true");
    await trust.click();
    // The refusal is the field's own message, and the field takes the keyboard again for the correction.
    await expect(source(page), typed).toHaveAccessibleDescription(hint);
    await expect(source(page), typed).toHaveAttribute("aria-invalid", "true");
    await expect(picker(page).getByText(hint).first(), typed).toBeVisible();
    await takesKeyboard(source(page), `is back in the address after "${typed}" was refused`);
    expect((await frontendState(page)).saved, typed).toBeNull();
    expect(savedFrontend(home), typed).toBeNull();
  }
  await expect(layer(page)).toHaveCount(0);

  await picker(page).getByRole("button", { name: "Browse…" }).click();
  await expect(source(page)).toHaveValue(build);
  await takesKeyboard(source(page), "is in the address after Browse…");
  await expect(picker(page).getByText(SERVER_HINT)).toHaveCount(0);
  await trust.click();
  await expect(picker(page)).toHaveCount(0);

  // The frontend is drawn over the window, in a frame that may run scripts and nothing more of the window.
  await expect(layer(page)).toBeVisible();
  await expect(layer(page).locator("header")).toContainText(build);
  await expect.poll(() => shows(page), SOON).toBe("first build");
  const state = await frontendState(page);
  expect(state).toMatchObject({
    saved: { kind: "directory", directory: build },
    unavailable: false,
    fingerprint: null,
  });
  expect(state.url).toMatch(/^http:\/\/127\.0\.0\.1:\d+\/$/);
  await expect(page.locator(FRAME)).toHaveAttribute("src", state.url!);
  await expect(page.locator(FRAME)).toHaveAttribute(
    "sandbox",
    "allow-scripts allow-same-origin allow-forms allow-modals",
  );
  await expect(page.locator(FRAME)).toHaveAttribute("referrerpolicy", "no-referrer");
  expect(savedFrontend(home)).toEqual({ kind: "directory", directory: build });
  // View names what is loaded, in a row that does nothing, and offers the way back.
  await expect.poll(() => frontendRows(page)).toEqual([USE_ROW, `View › ${build} (disabled)`, RESTORE_ROW]);
  // The window's own page is still there underneath, with what it held.
  await expect(composer(page)).toHaveValue("a draft under the frontend");
  await app.quit();

  // "Agent will load this frontend at startup."
  const again = await launch(home, env);
  await expect(layer(again.page)).toBeVisible(SOON);
  await expect.poll(() => shows(again.page), SOON).toBe("first build");
  expect((await frontendState(again.page)).saved).toEqual({ kind: "directory", directory: build });
  // The menu's own way back.
  await expect.poll(() => frontendRows(again.page)).toEqual([USE_ROW, `View › ${build} (disabled)`, RESTORE_ROW]);
  await menuAction(again.page, "restore-frontend");
  await expect(layer(again.page)).toHaveCount(0);
  await expect.poll(() => savedFrontend(home)).toBeNull();
  await expect.poll(() => frontendRows(again.page)).toEqual([USE_ROW]);
  await front(again.page, "a");
  await again.quit();
});

test("WIN-13: the palette configures and restores; a frontend that stops loading says so, loads again when rebuilt, and lets the bundled one back", async ({
  launch,
}) => {
  const home = desktopHome();
  const build = realpathSync(buildFolder(join(home, "build"), "first build"));
  const index = join(build, "index.html");
  const app = await launch(home, FAST);
  const { page } = app;
  await front(page, "a");
  await composer(page).fill("kept through every switch");

  // The palette's "Configure…" is the menu's picker.
  await run(page, "Custom frontend: Configure…");
  await takesKeyboard(source(page), "is in the address when the palette opens the picker");
  await source(page).fill(build);
  await picker(page).getByRole("button", { name: "Trust and Use" }).click();
  await expect(layer(page)).toBeVisible();
  await expect.poll(() => shows(page), SOON).toBe("first build");
  const first = await frameShows(page);
  const loaded = (await frontendState(page)).generation;

  // A rebuild writes index.html again: the frame loads the new build by itself.
  writeFileSync(index, frontendPage("second build"));
  await expect.poll(() => shows(page), SOON).toBe("second build");
  expect((await frontendState(page)).generation).toBe(loaded + 1);
  expect((await frameShows(page))?.load).not.toBe(first?.load);

  // A build that goes away leaves the loaded page as it is.
  const second = await frameShows(page);
  rmSync(index);
  await page.waitForTimeout(1_200);
  expect(await frameShows(page), "the page that was loaded stays").toEqual(second);
  expect(await frontendState(page)).toMatchObject({ unavailable: false, generation: loaded + 1 });

  // The next load of the window finds no page: the window says so itself, over the frame, with both ways on.
  await page.reload();
  await expect(unavailable(page)).toBeVisible(SOON);
  await expect(layer(page)).toContainText(
    "Build the web app into this folder. The window reloads when index.html appears.",
  );
  await expect(layer(page).getByRole("alert")).toContainText(build);
  await expect(page.locator(FRAME)).toHaveCount(0);
  const failed = await frontendState(page);
  expect(failed).toMatchObject({ unavailable: true, saved: { kind: "directory", directory: build } });
  // "Try again" asks once more, and says the same while there is still no page.
  await layer(page).getByRole("button", { name: "Try again" }).click();
  await expect.poll(async () => (await frontendState(page)).generation).toBe(failed.generation + 1);
  await expect.poll(async () => (await frontendState(page)).unavailable).toBe(true);
  await expect(unavailable(page)).toBeVisible();

  // "The window reloads when index.html appears."
  writeFileSync(index, frontendPage("third build"));
  await expect.poll(() => shows(page), SOON).toBe("third build");
  await expect(unavailable(page)).toHaveCount(0);
  expect((await frontendState(page)).unavailable).toBe(false);

  // The palette restores the bundled frontend; the window underneath is as it was.
  await runOverLayer(page, "Custom frontend: Restore bundled frontend");
  await expect(layer(page)).toHaveCount(0);
  expect(await frontendState(page)).toMatchObject({ saved: null, url: null, unavailable: false });
  await expect.poll(() => savedFrontend(home)).toBeNull();
  await expect.poll(() => frontendRows(page)).toEqual([USE_ROW]);
  await front(page, "a");
  await expect(composer(page)).toHaveValue("kept through every switch");
  await run(page, "Custom frontend: Restore bundled frontend");
  await notice(page, "The bundled frontend is already in use");

  // A frontend that fails still lets the bundled one back, from the window's own page over the frame.
  await use(page, build);
  await expect.poll(() => shows(page), SOON).toBe("third build");
  rmSync(index);
  await page.reload();
  await expect(unavailable(page)).toBeVisible(SOON);
  await layer(page).getByRole("alert").getByRole("button", { name: "Use bundled frontend" }).click();
  await expect(layer(page)).toHaveCount(0);
  expect((await frontendState(page)).saved).toBeNull();
  await expect.poll(() => savedFrontend(home)).toBeNull();
  await front(page, "a");
  await expect(composer(page)).toHaveValue("kept through every switch");
  await app.quit();
});

test("WIN-13: a saved frontend that is gone at launch leaves the bundled frontend in the window and the choice saved, and View says so", async ({
  launch,
}) => {
  const home = desktopHome();
  const build = realpathSync(buildFolder(join(home, "build"), "first build"));
  const index = join(build, "index.html");
  const app = await launch(home, FAST);
  await front(app.page, "a");
  await use(app.page, build);
  await expect.poll(() => shows(app.page), SOON).toBe("first build");
  await app.quit();

  // The build is not there when the app starts again: the window is the bundled frontend, and nothing is forgotten.
  rmSync(index);
  const again = await launch(home, FAST);
  const { page } = again;
  await front(page, "a");
  await expect(layer(page)).toHaveCount(0);
  expect(await frontendState(page)).toMatchObject({
    saved: { kind: "directory", directory: build },
    url: null,
    unavailable: false,
  });
  expect(savedFrontend(home)).toEqual({ kind: "directory", directory: build });
  expect(await frontendRows(page)).toEqual([
    USE_ROW,
    `View › ${build} (disabled)`,
    "View › Saved frontend unavailable (disabled)",
    RESTORE_ROW,
  ]);
  await composer(page).fill("typed in the bundled frontend");

  // The build comes back: the picker opens with the saved folder, and using it again loads it.
  writeFileSync(index, frontendPage("built again"));
  await menuAction(page, "custom-frontend");
  await expect(source(page)).toHaveValue(build);
  await picker(page).getByRole("button", { name: "Trust and Use" }).click();
  await expect(layer(page)).toBeVisible();
  await expect.poll(() => shows(page), SOON).toBe("built again");
  await expect.poll(() => frontendRows(page)).toEqual([USE_ROW, `View › ${build} (disabled)`, RESTORE_ROW]);
  await menuAction(page, "restore-frontend");
  await expect(layer(page)).toHaveCount(0);
  await expect(composer(page)).toHaveValue("typed in the bundled frontend");
  await again.quit();
});

test("WIN-14: a stopped development server leaves its page, the same server's return loads it again, and another server at its address is not loaded until its identity is trusted", async ({
  launch,
}) => {
  const home = desktopHome();
  const root = join(home, "checkout");
  const other = join(home, "other-checkout");
  mkdirSync(root);
  mkdirSync(other);
  const keys = join(home, "keys");
  const app = await launch(home, FAST);
  const { page } = app;
  await front(page, "a");

  let mark = "dev server";
  let server = await devServer({ root, keys, page: () => frontendPage(mark) });
  const { port, origin, publicKey } = server;
  try {
    // A server on this device is new and still needs no comparison: nothing between it and the app can change it.
    await menuAction(page, "custom-frontend");
    await source(page).fill(`${origin}/`);
    await picker(page).getByRole("button", { name: "Trust and Use" }).click();
    await expect(picker(page)).toHaveCount(0);
    await expect(layer(page)).toBeVisible();
    await expect.poll(() => shows(page), SOON).toBe("dev server");
    // The bar names the server and the identity it proved, the one its terminal printed.
    await expect(layer(page).locator("header")).toContainText(`${origin} · ${server.fingerprint}`);
    expect(server.log).toContain(`[Agent] Frontend fingerprint ${server.fingerprint}`);
    expect(savedFrontend(home)).toEqual({ kind: "server", server: origin, public_key: publicKey });
    const trusted = await frontendState(page);
    expect(trusted).toMatchObject({ unavailable: false, fingerprint: server.fingerprint });
    expect(trusted.url).toMatch(/^http:\/\/127\.0\.0\.1:\d+\/$/);
    expect(new URL(trusted.url!).port, "the frame loads through the app, never from the server itself").not.toBe(
      String(port),
    );
    await expect(page.locator(FRAME)).toHaveAttribute("src", trusted.url!);
    const before = await frameShows(page);

    // The server stops: the page that was loaded stays, and the window does not call it unavailable.
    await server.stop();
    await page.waitForTimeout(2_500);
    expect(await frameShows(page), "the loaded page stays").toEqual(before);
    expect(await frontendState(page)).toMatchObject({ unavailable: false, generation: trusted.generation });
    await expect(unavailable(page)).toHaveCount(0);

    // The same checkout comes back at its address: the frame loads its page again, unasked.
    mark = "dev server, back";
    server = await devServer({ root, keys, port, page: () => frontendPage(mark) });
    await expect.poll(() => shows(page), SOON).toBe("dev server, back");
    expect((await frontendState(page)).generation).toBe(trusted.generation + 1);
    const back = await frameShows(page);

    // Another checkout answers at the address, with a key of its own: its page is not loaded.
    await server.stop();
    const stranger = await devServer({
      root: other,
      keys: join(home, "other-keys"),
      port,
      page: () => frontendPage("a stranger's page"),
    });
    server = stranger;
    expect(stranger.fingerprint).not.toBe(trusted.fingerprint);
    await page.waitForTimeout(3_500);
    expect(await frameShows(page), "the stranger's page is not loaded").toEqual(back);
    expect(await frontendState(page)).toMatchObject({
      fingerprint: trusted.fingerprint,
      generation: trusted.generation + 1,
    });

    // Choosing the address again shows whose it is now, and nothing changes until the person trusts it.
    await runOverLayer(page, "Custom frontend: Configure…");
    await expect(source(page)).toHaveValue(origin);
    await trustOverLayer(page);
    const changed = picker(page, "The frontend server identity has changed");
    await expect(changed).toBeVisible();
    // Enter must not trust: the question starts at Cancel, as T3 Code's message box does.
    await takesKeyboard(changed.getByRole("button", { name: "Cancel" }), "starts at Cancel in the identity question");
    await expect(changed).toContainText(origin);
    await expect(changed.getByLabel("Fingerprint")).toHaveText(stranger.fingerprint);
    await expect(changed).toContainText("Compare this fingerprint with the one printed in the server terminal.");
    await expect(changed, "a server on this device is not on a shared network").not.toContainText("Plain HTTP");
    await changed.getByRole("button", { name: "Cancel" }).click();
    await expect(source(page), "Cancel goes back to the address").toHaveValue(origin);
    await takesKeyboard(source(page), "is back in the address after Cancel");
    expect(await frameShows(page)).toEqual(back);
    expect(savedFrontend(home), "Cancel keeps the server that was trusted").toEqual({
      kind: "server",
      server: origin,
      public_key: publicKey,
    });

    await trustOverLayer(page);
    await changed.getByRole("button", { name: "Trust and Use" }).click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await expect.poll(() => shows(page), SOON).toBe("a stranger's page");
    await expect(layer(page).locator("header")).toContainText(`${origin} · ${stranger.fingerprint}`);
    expect(savedFrontend(home)).toEqual({ kind: "server", server: origin, public_key: stranger.publicKey });

    // The bar's own way back, whatever the frame draws.
    await layer(page).getByRole("button", { name: "Use bundled frontend" }).click();
    await expect(layer(page)).toHaveCount(0);
    await expect.poll(() => savedFrontend(home)).toBeNull();
    await front(page, "a");
  } finally {
    await server.stop();
  }
  await app.quit();
});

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
  const ports = [...spawnSync("lsof", args, { encoding: "utf8" }).stdout.matchAll(/^n.*:(\d+)$/gm)].map((found) => Number(found[1]));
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

test("WIN-13: a stalled frame offers retry and the bundled frontend still has the draft", async ({ launch }) => {
  const home = desktopHome();
  const root = join(home, "checkout");
  mkdirSync(root);
  let release!: (html: string) => void;
  const stalled = new Promise<string>((resolve) => {
    release = resolve;
  });
  const server = await devServer({ root, keys: join(home, "keys"), page: () => stalled });
  try {
    const app = await launch(home, FAST);
    const { page } = app;
    await front(page, "a");
    await composer(page).fill("a draft behind a stalled frame");
    const initial = await use(page, server.origin);
    const status = layer(page).getByRole("status");
    await expect(status).toContainText("Still waiting for the custom frontend to load.", SOON);
    await status.getByRole("button", { name: "Try again" }).click();
    await expect.poll(async () => (await frontendState(page)).generation).toBe(initial.generation + 1);
    await expect(status).toHaveCount(0);
    await layer(page).getByRole("button", { name: "Use bundled frontend" }).click();
    await expect(layer(page)).toHaveCount(0);
    await expect(composer(page)).toHaveValue("a draft behind a stalled frame");
    expect(savedFrontend(home)).toBeNull();
    await app.quit();
  } finally {
    release(frontendPage("late response"));
    await server.stop();
  }
});
