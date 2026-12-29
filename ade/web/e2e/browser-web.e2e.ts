// What the browser tab took from T3 Code's preview after its tabs (plans/ade-t3-evidence/browser-tabs.md; rows WEB-02,
// WEB-03, WEB-06): the ⋮ menu, the device toolbar, a page that ends or cannot be reached, profiles and what Settings
// gives a new tab. Every page comes from a fixture server on 127.0.0.1 in the test's own home under
// /tmp/ade-t3-6517-browser2-*; nothing leaves this computer, no real search engine is asked anything, and the only
// profiles read are those the test's own app makes there. The native page is reached over the app's DevTools port
// (browser-helpers.ts).

import { existsSync, mkdirSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import type { Locator, Page } from "@playwright/test";
import { expect, invoke, seedIndex, test } from "./app";
import {
  browserHome,
  browserSettings,
  closedPort,
  listen,
  nativePages,
  openBrowser,
  removeHome,
  serve,
  UNDER_POPUP,
} from "./browser-helpers";

const page = (title: string, body = "") => `<!doctype html><title>${title}</title><h1>${title}</h1>${body}`;

/** A home with one session in a worktree of its own, where the fixture server runs. */
function worktree() {
  const home = browserHome();
  const cwd = join(home, "worktree");
  mkdirSync(cwd);
  seedIndex(home, [{ id: "web", title: "Website", cwd, command: [process.env.ADE_APP!, "--fake-agent"], updated: 1 }]);
  return { home, cwd };
}

/** The tab in front, by what its component reports of its native view. */
const front = (app: Page) => app.locator("[data-browser-tab]:visible");
const open = async (app: Page, address: string) => {
  const field = front(app).getByRole("textbox", { name: "Address" });
  await field.fill(address);
  await field.press("Enter");
};
/** Opens the tab's ⋮ menu, once the one before it has left the page. */
const more = async (app: Page) => {
  await expect(app.getByRole("menu")).toHaveCount(0);
  await front(app).getByRole("button", { name: "More browser actions" }).click();
  const menu = app.getByRole("menu").first();
  await expect(menu).toBeVisible();
  return menu;
};
const choose = async (app: Page, item: string) => {
  const menu = await more(app);
  await menu.getByRole("menuitem", { name: item, exact: true }).click();
};
/** The size the tab says its page has under the device toolbar, or null when the page has the tab's own. */
const device = async (tab: Locator) => {
  const size = await tab.getAttribute("data-browser-device");
  return size ? size.split("x").map(Number) : null;
};

test("the ⋮ menu has T3 Code's entries in its order, and each does what it says (WEB-03)", async ({ launch }) => {
  const { home, cwd } = worktree();
  const server = await serve(cwd, { "/": page("Menu") });
  try {
    const app = await launch(home);
    const pages = await nativePages(app.browser);
    try {
      const url = `http://localhost:${server.port}`;
      await openBrowser(app.page);
      const tab = front(app.page);

      // Without a page only the recent pages can be cleared, and nothing can be opened elsewhere.
      const idle = await more(app.page);
      for (const item of ["Hard reload", "Show device toolbar", "Clear cookies", "Clear cache", "Start page"])
        await expect(idle.getByRole("menuitem", { name: item, exact: true })).toBeDisabled();
      await expect(idle.getByRole("menuitem", { name: "Clear history", exact: true })).toBeEnabled();
      await app.page.keyboard.press("Escape");
      await expect(tab.getByRole("button", { name: "Open in system browser" })).toHaveCount(0);

      await open(app.page, url);
      await expect.poll(() => pages.title(url)).toBe("Menu");
      // The address field offers the page to the system's browser; the test leaves that browser alone.
      await expect(tab.getByRole("button", { name: "Open in system browser" })).toHaveCount(1);

      const menu = await more(app.page);
      const entries = (await menu.getByRole("menuitem").allTextContents()).map((text) => text.trim());
      // Recording is Agent's own entry (WEB-10).
      expect(entries.map((entry) => entry.replace(/(⌘F|Ctrl\+F|\d+%)$/, ""))).toEqual([
        "Find on page",
        "Hard reload",
        "Record tab…",
        "Open DevTools",
        "Show device toolbar",
        "Appearance",
        "Zoom",
        "Clear cookies",
        "Clear cache",
        "Clear history",
        "Start page",
      ]);
      await expect(menu.getByText("Profile: Default", { exact: true })).toBeVisible();

      // The zoom row steps the page's zoom and stays open.
      const ratio = () => pages.evaluate(url, "devicePixelRatio") as Promise<number>;
      const scale = await ratio();
      const zoomed = async () => Math.round(((await ratio()) / scale) * 100);
      const row = menu.getByRole("menuitem").filter({ hasText: "%" });
      await expect(row).toContainText("100%");
      await menu.locator('button[aria-label="Zoom in"]').click();
      await expect.poll(zoomed).toBe(110);
      await expect(menu).toBeVisible();
      await expect(row).toContainText("110%");
      await menu.locator('button[aria-label="Zoom out"]').click();
      await expect(row).toContainText("100%");
      await menu.locator('button[aria-label="Zoom out"]').click();
      await expect.poll(zoomed).toBe(90);
      await expect(row).toContainText("90%");
      await menu.locator('button[aria-label="Reset zoom"]').click();
      await expect.poll(zoomed).toBe(100);
      await expect(menu).toBeVisible();
      await app.page.keyboard.press("Escape");

      // Appearance is what the page is told to prefer, whatever the app's own colours are.
      const dark = () => pages.evaluate(url, `matchMedia("(prefers-color-scheme: dark)").matches`) as Promise<boolean>;
      for (const [choice, prefers] of [
        ["Dark", true],
        ["Light", false],
        ["Dark", true],
      ] as const) {
        const again = await more(app.page);
        await again.getByRole("menuitem", { name: "Appearance", exact: true }).click();
        await app.page.getByRole("menuitemradio", { name: choice, exact: true }).click();
        await expect.poll(dark).toBe(prefers);
      }
      const last = await more(app.page);
      await last.getByRole("menuitem", { name: "Appearance", exact: true }).click();
      await expect(app.page.getByRole("menuitemradio", { name: "Dark", exact: true })).toBeChecked();
      await app.page.getByRole("menuitemradio", { name: "System", exact: true }).click();

      // Hard reload gives the page a new document.
      const loaded = (otherwise: number) =>
        (pages.evaluate(url, "performance.timeOrigin") as Promise<number>).catch(() => otherwise);
      const first = await loaded(0);
      expect(first).toBeGreaterThan(0);
      await choose(app.page, "Hard reload");
      await expect.poll(() => loaded(first)).not.toBe(first);

      // Clear cookies empties the profile the page is in.
      const cookie = `ade_menu_${Date.now()}`;
      await pages.evaluate(url, `document.cookie = "${cookie}=1; max-age=600; path=/"`);
      await expect.poll(() => pages.evaluate(url, "document.cookie")).toContain(cookie);
      await choose(app.page, "Clear cookies");
      await expect.poll(() => pages.evaluate(url, "document.cookie")).not.toContain(cookie);
      await choose(app.page, "Clear cache");
      await expect(tab.getByRole("alert")).toHaveCount(0);
      await expect.poll(() => pages.title(url)).toBe("Menu");
    } finally {
      await pages.close().catch(() => undefined);
      await app.quit();
    }
  } finally {
    server.child.kill();
    removeHome(home);
  }
});

test("Open DevTools inspects the tab's page in any build, and Clear cache empties it (WEB-04)", async ({ launch }) => {
  const { home } = worktree();
  let served = 0;
  const server = await listen((request, response) => {
    if (request.url === "/kept") {
      served += 1;
      response.setHeader("Cache-Control", "max-age=3600");
      return void response.end(String(served));
    }
    response.setHeader("Content-Type", "text/html; charset=utf-8");
    response.end(page("Inspected"));
  });
  try {
    const app = await launch(home);
    const pages = await nativePages(app.browser);
    try {
      const url = `http://localhost:${server.port}`;
      await openBrowser(app.page);
      await open(app.page, url);
      await expect.poll(() => pages.title(url)).toBe("Inspected");

      // The cache answers for the server until it is emptied.
      const kept = () => pages.evaluate(url, `fetch("/kept").then((answer) => answer.text())`);
      expect(await kept()).toBe("1");
      expect(await kept()).toBe("1");
      expect(served).toBe(1);
      await choose(app.page, "Clear cache");
      await expect.poll(kept).toBe("2");

      expect(await pages.inspectors()).toEqual([]);
      await choose(app.page, "Open DevTools");
      await expect.poll(pages.inspectors, { timeout: 20_000 }).toHaveLength(1);
      await expect.poll(async () => (await pages.inspectors())[0]).toContain(`localhost:${server.port}`);
      await expect(front(app.page).getByRole("alert")).toHaveCount(0);

      // The app's own page stays closed to them outside a development build.
      const { devtools } = (await invoke(app.page, "desktop_state")) as { devtools: boolean };
      if (!devtools) {
        await expect(invoke(app.page, "desktop_menu_action", { action: "toggle-dev-tools" })).rejects.toThrow(
          "Developer tools are not part of this build of Agent.",
        );
        await app.page.keyboard.press("F12");
        await app.page.waitForTimeout(1_000);
        expect(await pages.inspectors()).toHaveLength(1);
      }
    } finally {
      await pages.close().catch(() => undefined);
      await app.quit();
    }
  } finally {
    await server.close();
    removeHome(home);
  }
});

test("under the device toolbar the page lays out at the size asked, whatever room the tab has (WEB-06)", async ({
  launch,
}) => {
  const { home, cwd } = worktree();
  const server = await serve(cwd, { "/": page("Device") });
  try {
    const app = await launch(home);
    const pages = await nativePages(app.browser);
    try {
      const url = `http://localhost:${server.port}`;
      await openBrowser(app.page);
      const tab = front(app.page);
      await open(app.page, url);
      await expect.poll(() => pages.title(url)).toBe("Device");
      const inner = () => pages.evaluate(url, "[innerWidth, innerHeight]") as Promise<number[]>;
      const own = await inner();
      expect(await device(tab)).toBeNull();

      // The toolbar starts at the size the page has room for.
      await choose(app.page, "Show device toolbar");
      const toolbar = tab.getByRole("toolbar", { name: "Browser device toolbar" });
      await expect(toolbar).toBeVisible();
      const start = (await device(tab))!;
      expect(start[0]).toBeLessThan(own[0]!);
      expect(start[1]).toBeLessThan(own[1]!);
      await expect.poll(inner).toEqual(start);
      const preset = toolbar.getByRole("combobox", { name: "Browser device preset" });
      await expect(preset).toContainText("Responsive");

      // A preset, turned on its side.
      await preset.click();
      const phone = app.page.getByRole("option", { name: /^iPhone SE/ });
      await expect(phone).toContainText("375 × 667");
      await expect.poll(() => pages.evaluate(url, "document.visibilityState")).toBe(UNDER_POPUP);
      await phone.click();
      await expect(tab).toHaveAttribute("data-browser-device", "375x667");
      await expect.poll(inner).toEqual([375, 667]);
      await expect(preset).toContainText("iPhone SE");
      await toolbar.getByRole("button", { name: "Rotate viewport" }).click();
      await expect(tab).toHaveAttribute("data-browser-device", "667x375");
      await expect.poll(inner).toEqual([667, 375]);

      // A size typed in is a size of its own; with the shape locked the other side follows.
      const width = toolbar.getByRole("spinbutton", { name: "Viewport width" });
      const height = toolbar.getByRole("spinbutton", { name: "Viewport height" });
      await width.fill("500");
      await width.press("Enter");
      await expect(tab).toHaveAttribute("data-browser-device", "500x375");
      await expect.poll(inner).toEqual([500, 375]);
      await expect(preset).toContainText("Responsive");
      await toolbar.getByRole("button", { name: "Lock viewport aspect ratio" }).click();
      await expect(toolbar.getByRole("button", { name: "Unlock viewport aspect ratio" })).toHaveAttribute(
        "aria-pressed",
        "true",
      );
      await height.fill("300");
      await height.press("Enter");
      await expect(tab).toHaveAttribute("data-browser-device", "400x300");
      await expect.poll(inner).toEqual([400, 300]);
      await toolbar.getByRole("button", { name: "Unlock viewport aspect ratio" }).click();

      // The rails take the arrow keys: ten pixels a press, fifty with shift.
      const east = tab.locator('[data-browser-resize="east"]');
      await east.focus();
      await app.page.keyboard.press("ArrowRight");
      await expect(tab).toHaveAttribute("data-browser-device", "410x300");
      await app.page.keyboard.press("Shift+ArrowRight");
      await expect(tab).toHaveAttribute("data-browser-device", "460x300");
      await expect.poll(inner).toEqual([460, 300]);
      const south = tab.locator('[data-browser-resize="south"]');
      await south.focus();
      await app.page.keyboard.press("ArrowDown");
      await expect(tab).toHaveAttribute("data-browser-device", "460x310");
      await expect.poll(inner).toEqual([460, 310]);

      // A page larger than its room is drawn smaller and still laid out at its size; its place stays in the tab's.
      await preset.click();
      // CEF paints the native guest above the DOM. An option can be in the accessibility tree
      // before the guest has yielded the area below the toolbar to the popup.
      await expect.poll(() => pages.evaluate(url, "document.visibilityState")).toBe(UNDER_POPUP);
      await app.page.getByRole("option", { name: /^iPad Pro/ }).click();
      await expect(tab).toHaveAttribute("data-browser-device", "1024x1366");
      await expect.poll(inner).toEqual([1024, 1366]);
      const stage = (await tab.locator("[data-browser-viewport]").boundingBox())!;
      const bar = (await toolbar.boundingBox())!;
      const rail = (await south.boundingBox())!;
      expect(bar.y).toBeCloseTo(stage.y, 0);
      expect(rail.y + rail.height).toBeLessThanOrEqual(stage.y + stage.height + 1);

      // A reload keeps the size; the menu names the toolbar as shown and takes it away again.
      await tab.getByRole("button", { name: "Reload", exact: true }).click();
      await expect.poll(() => pages.title(url)).toBe("Device");
      await expect.poll(inner).toEqual([1024, 1366]);
      const menu = await more(app.page);
      await expect(menu.getByRole("menuitem", { name: "Hide device toolbar", exact: true })).toBeVisible();
      await menu.getByRole("menuitem", { name: "Hide device toolbar", exact: true }).click();
      await expect(toolbar).toHaveCount(0);
      expect(await device(tab)).toBeNull();
      await expect.poll(inner).toEqual(own);

      // And its own button closes it.
      await choose(app.page, "Show device toolbar");
      await expect(toolbar).toBeVisible();
      await toolbar.getByRole("button", { name: "Close device toolbar" }).click();
      await expect(toolbar).toHaveCount(0);
      await expect.poll(inner).toEqual(own);
    } finally {
      await pages.close().catch(() => undefined);
      await app.quit();
    }
  } finally {
    server.child.kill();
    removeHome(home);
  }
});

test("a page whose process ends starts again by itself, and after the third time waits to be asked (WEB-03)", async ({
  launch,
}) => {
  const { home, cwd } = worktree();
  const server = await serve(cwd, { "/": page("Sturdy") });
  try {
    const app = await launch(home);
    const pages = await nativePages(app.browser);
    try {
      const url = `http://localhost:${server.port}`;
      await openBrowser(app.page);
      const tab = front(app.page);
      await open(app.page, url);
      await expect.poll(() => pages.title(url)).toBe("Sturdy");
      // The page has a size of its own, which the page that comes back has to be told again.
      await choose(app.page, "Show device toolbar");
      const toolbar = tab.getByRole("toolbar", { name: "Browser device toolbar" });
      await toolbar.getByRole("combobox", { name: "Browser device preset" }).click();
      const phone = app.page.getByRole("option", { name: /^iPhone SE/ });
      await expect(phone).toContainText("375 × 667");
      await expect.poll(() => pages.evaluate(url, "document.visibilityState")).toBe(UNDER_POPUP);
      await phone.click();
      // A closed list still tells its options, as a page's select does.
      await expect(app.page.getByRole("listbox")).toHaveCount(0);
      const inner = () => (pages.evaluate(url, "[innerWidth, innerHeight]") as Promise<number[]>).catch(() => []);
      await expect.poll(inner).toEqual([375, 667]);

      /** When the page's document began; `otherwise` while there is no page to ask. */
      const loaded = (otherwise: number) =>
        (pages.evaluate(url, "performance.timeOrigin") as Promise<number>).catch(() => otherwise);
      const problem = tab.getByLabel("Page problem");
      let document = await loaded(0);
      expect(document).toBeGreaterThan(0);
      // Three times within half a minute the page is there again with no word of it and no button to press; the
      // time after that is the user's to answer. A slow computer may spread the crashes over more than half a
      // minute, which starts the count again.
      const started = Date.now();
      let returned = 0;
      for (let time = 1; time <= 8; time += 1) {
        await expect.poll(() => pages.evaluate(url, "document.visibilityState")).toBe("visible");
        await pages.crash(url);
        const outcome = async () =>
          (await problem.count()) > 0 ? "asked" : (await loaded(document)) !== document ? "back" : "waiting";
        await expect.poll(outcome, { timeout: 30_000 }).not.toBe("waiting");
        if ((await outcome()) === "asked") {
          expect(await problem.textContent()).toContain("This page stopped working");
          break;
        }
        returned += 1;
        await expect.poll(() => pages.title(url)).toBe("Sturdy");
        await expect(problem).toHaveCount(0);
        await expect.poll(inner).toEqual([375, 667]);
        document = await loaded(0);
        expect(document, `the document after crash ${time}`).toBeGreaterThan(0);
      }
      if (Date.now() - started < 30_000) expect(returned).toBe(3);
      else expect(returned).toBeGreaterThanOrEqual(3);
      await expect(problem).toBeVisible();
      await expect(problem).toContainText("This page stopped working");
      await expect(toolbar).toHaveCount(0);
      await problem.getByRole("button", { name: "Reload", exact: true }).click();
      await expect(problem).toHaveCount(0);
      await expect.poll(() => pages.title(url)).toBe("Sturdy");
      await expect.poll(() => loaded(document)).not.toBe(document);
      await expect.poll(inner).toEqual([375, 667]);
      await expect(tab).toHaveAttribute("data-browser-location", `${url}/`);
    } finally {
      await pages.close().catch(() => undefined);
      await app.quit();
    }
  } finally {
    server.child.kill();
    removeHome(home);
  }
});

test("a page that cannot be reached is tried again where it was, and a load can be stopped (WEB-03)", async ({
  launch,
}) => {
  const { home } = worktree();
  const port = await closedPort();
  let late: (() => void) | null = null;
  let server: Awaited<ReturnType<typeof listen>> | null = null;
  try {
    const app = await launch(home);
    const pages = await nativePages(app.browser);
    try {
      const url = `http://127.0.0.1:${port}`;
      await openBrowser(app.page);
      const tab = front(app.page);
      await open(app.page, `${url}/`);
      const problem = tab.getByLabel("Page problem");
      await expect(problem).toContainText("This page can't be reached");
      await expect(tab.getByRole("textbox", { name: "Address" })).toHaveValue(`${url}/`);
      // It is the tab's first page: there is nowhere to go back to, least of all the blank page its view opened at.
      await expect(tab.getByRole("button", { name: "Back", exact: true })).toBeDisabled();
      await expect(tab.getByRole("button", { name: "Forward", exact: true })).toBeDisabled();

      // The server comes up where the page was looked for.
      server = await listen((request, response) => {
        const answer = () => {
          response.setHeader("Content-Type", "text/html; charset=utf-8");
          response.end(page(request.url === "/slow" ? "Slow" : "Up"));
        };
        if (request.url === "/slow") late = answer;
        else answer();
      }, port);
      await problem.getByRole("button", { name: "Try again", exact: true }).click();
      await expect.poll(() => pages.title(url)).toBe("Up");
      await expect(problem).toHaveCount(0);

      // A page that takes its time can be stopped: the tab stays where it was and calls nothing a failure.
      await open(app.page, `${url}/slow`);
      const stop = tab.getByRole("button", { name: "Stop loading", exact: true });
      await expect(stop).toBeVisible();
      await expect.poll(() => late !== null).toBe(true);
      await stop.click();
      await expect(tab.getByRole("button", { name: "Reload", exact: true })).toBeVisible();
      await expect(problem).toHaveCount(0);
      expect(await pages.title(url)).toBe("Up");
      await expect(tab).toHaveAttribute("data-browser-location", `${url}/`);
    } finally {
      await pages.close().catch(() => undefined);
      await app.quit();
    }
  } finally {
    (late as (() => void) | null)?.();
    await server?.close();
    removeHome(home);
  }
});

/**
 * Where a profile's pages keep what they stored, once a tab opened in it: in the directory the host notes for the
 * profile, and on macOS in WebKit's own under the id the app gives that directory (`store_id` in src/pages/mac.rs).
 */
function storeOf(home: string, profile: string): string {
  const noted = readdirSync(home, { recursive: true, encoding: "utf8" }).find((path) =>
    path.endsWith("browser-profiles.json"),
  )!;
  const { directories } = JSON.parse(readFileSync(join(home, noted), "utf8")) as {
    directories: Record<string, string>;
  };
  if (process.platform !== "darwin") {
    return join(directories[profile]!, process.platform === "win32" ? "webview2" : "webkit");
  }
  const hash = (seed: bigint) =>
    [...Buffer.from(directories[profile]!)].reduce(
      (hash, byte) => BigInt.asUintN(64, (hash ^ BigInt(byte)) * 0x100000001b3n),
      seed,
    );
  const id = Buffer.alloc(16);
  id.writeBigUInt64BE(hash(0xcbf29ce484222325n), 0);
  id.writeBigUInt64BE(hash(0x6c62272e07bb0142n), 8);
  id[6] = (id[6]! & 0x0f) | 0x40;
  id[8] = (id[8]! & 0x3f) | 0x80;
  const name = id.toString("hex").replace(/^(.{8})(.{4})(.{4})(.{4})(.{12})$/, "$1-$2-$3-$4-$5");
  const stores = join(home, "Library", "WebKit");
  const app = readdirSync(stores).find((app) => existsSync(join(stores, app, "WebsiteDataStore")))!;
  return join(stores, app, "WebsiteDataStore", name.toUpperCase());
}

test("profiles keep their cookies apart; one is cleared from Settings, and one removed goes with what it kept (WEB-06)", async ({
  launch,
}) => {
  // Four visits to Settings and as many page loads take most of the usual minute on a busy computer.
  test.setTimeout(120_000);
  const { home, cwd } = worktree();
  const server = await serve(cwd, { "/": page("Profiles") });
  try {
    let app = await launch(home);
    const pages = await nativePages(app.browser);
    let removed = "";
    let stores = { default: "", work: "" };
    try {
      const url = `http://localhost:${server.port}`;
      const cookies = () => pages.evaluate(url, "document.cookie") as Promise<string>;
      const keep = (name: string) => pages.evaluate(url, `document.cookie = "${name}=1; max-age=600; path=/"`);
      await openBrowser(app.page);
      const tab = front(app.page);

      // The default profile keeps a cookie across the tab's views.
      await open(app.page, url);
      await expect.poll(() => pages.title(url)).toBe("Profiles");
      await expect(tab).toHaveAttribute("data-browser-profile", "default");
      await keep("ade_default");
      await pages.evaluate(url, 'document.cookie = "ade_session=1; path=/"');
      await expect.poll(cookies).toContain("ade_default");
      await choose(app.page, "Start page");
      await expect.poll(async () => (await pages.find(url)) === undefined).toBe(true);
      // Chromium unloads a profile nothing holds 3 to 7 s after its last page, and its session cookies with it.
      await app.page.waitForTimeout(8_000);

      // A profile of the user's own, made the one new tabs open in.
      let settings = await browserSettings(app.page);
      const row = settings.section.locator("#browser-profiles");
      await expect(row.locator("[data-browser-profile]")).toHaveCount(1);
      await row.getByRole("button", { name: "Add profile" }).click();
      await app.page.getByRole("menuitem", { name: "Blank profile", exact: true }).click();
      const added = row.locator('[data-browser-profile^="profile-"]');
      await expect(added).toHaveCount(1);
      const id = (await added.getAttribute("data-browser-profile"))!;
      removed = id;
      const name = added.getByRole("textbox", { name: "Rename New profile" });
      await name.fill("Work");
      await name.press("Enter");
      await added.getByRole("button", { name: "Work options" }).click();
      await app.page.getByRole("menuitem", { name: "Set as default", exact: true }).click();
      await expect(added).toContainText("Default");
      await settings.close();

      await open(app.page, url);
      await expect.poll(() => pages.title(url)).toBe("Profiles");
      await expect(tab).toHaveAttribute("data-browser-profile", id);
      // Nothing of the default profile's is here, and what is kept here stays here.
      expect(await cookies()).not.toContain("ade_default");
      await keep("ade_work");
      await expect.poll(cookies).toContain("ade_work");
      const menu = await more(app.page);
      await expect(menu.getByText("Profile: Work", { exact: true })).toBeVisible();
      await app.page.keyboard.press("Escape");
      stores = { default: storeOf(home, "default"), work: storeOf(home, id) };
      expect(existsSync(stores.work)).toBe(true);
      await choose(app.page, "Start page");
      await expect.poll(async () => (await pages.find(url)) === undefined).toBe(true);

      // Back in the default profile its cookie is still there; cleared from Settings with no tab open in it, it is not.
      settings = await browserSettings(app.page);
      const standard = settings.section.locator('[data-browser-profile="default"]');
      await standard.getByRole("button", { name: "Default options" }).click();
      await app.page.getByRole("menuitem", { name: "Set as default", exact: true }).click();
      await expect(standard).toContainText(/Default\s*Default/);
      await settings.close();
      await open(app.page, url);
      await expect.poll(() => pages.title(url)).toBe("Profiles");
      await expect(tab).toHaveAttribute("data-browser-profile", "default");
      await expect.poll(cookies).toContain("ade_default");
      expect(await cookies()).toContain("ade_session");
      expect(await cookies()).not.toContain("ade_work");
      await choose(app.page, "Start page");
      await expect.poll(async () => (await pages.find(url)) === undefined).toBe(true);

      settings = await browserSettings(app.page);
      await settings.section
        .locator('[data-browser-profile="default"]')
        .getByRole("button", { name: "Default options" })
        .click();
      await app.page.getByRole("menuitem", { name: "Clear cookies and cache", exact: true }).click();
      await expect(settings.section.locator("#browser-profiles")).toContainText("Cleared Default's cookies and cache");
      await settings.close();
      await open(app.page, url);
      await expect.poll(() => pages.title(url)).toBe("Profiles");
      await expect.poll(cookies).not.toContain("ade_default");
      expect(await cookies()).not.toContain("ade_session");
      await keep("ade_kept");
      await pages.evaluate(url, 'document.cookie = "ade_session=1; path=/"');
      await expect.poll(cookies).toContain("ade_session");
      await choose(app.page, "Start page");
      await expect.poll(async () => (await pages.find(url)) === undefined).toBe(true);

      // Removing the user's profile asks first, and takes it from the list.
      settings = await browserSettings(app.page);
      const work = settings.section.locator(`[data-browser-profile="${id}"]`);
      await work.getByRole("button", { name: "Work options" }).click();
      await app.page.getByRole("menuitem", { name: "Remove profile and data", exact: true }).click();
      const question = app.page.getByRole("dialog", { name: "Remove “Work”?" });
      await expect(question).toContainText("Its cookies and logins are deleted.");
      await question.getByRole("button", { name: "Remove profile", exact: true }).click();
      await expect(question).toHaveCount(0);
      await expect(work).toHaveCount(0);
      await expect(settings.section.locator("#browser-profiles").locator("[data-browser-profile]")).toHaveCount(1);
      await settings.close();
    } finally {
      await pages.close().catch(() => undefined);
      await app.quit();
    }

    // Tabs opened in the profile while the app ran, so its store is still there, and goes when the app starts next.
    expect(removed).not.toBe("");
    expect(existsSync(stores.work)).toBe(true);
    app = await launch(home);
    try {
      await expect.poll(() => existsSync(stores.work)).toBe(false);
      // The default profile's is not one to delete.
      expect(existsSync(stores.default)).toBe(true);

      // A cookie of the session goes with the app, and the tabs it was open in do not come back.
      const url = `http://localhost:${server.port}`;
      const next = await nativePages(app.browser);
      try {
        await openBrowser(app.page);
        await open(app.page, url);
        await expect.poll(() => next.title(url)).toBe("Profiles");
        const kept = await next.evaluate(url, "document.cookie");
        expect(kept).toContain("ade_kept");
        expect(kept).not.toContain("ade_session");
        expect((await next.targets()).filter((target) => target.url.startsWith(url))).toHaveLength(1);
      } finally {
        await next.close().catch(() => undefined);
      }
    } finally {
      await app.quit();
    }
  } finally {
    server.child.kill();
    removeHome(home);
  }
});

test("a new tab starts at the size, zoom and colours Settings has, and searches where Settings says (WEB-02, WEB-06)", async ({
  launch,
}) => {
  const { home, cwd } = worktree();
  const server = await serve(cwd, { "/": page("Defaults"), "/search": page("Search") });
  try {
    const app = await launch(home);
    const pages = await nativePages(app.browser);
    try {
      const url = `http://localhost:${server.port}`;
      const engine = `http://127.0.0.1:${server.port}/search?q=%s`;
      await openBrowser(app.page);
      const tab = front(app.page);
      // What an untouched page is like here, to tell the defaults by.
      await open(app.page, url);
      await expect.poll(() => pages.title(url)).toBe("Defaults");
      const ratio = () => pages.evaluate(url, "devicePixelRatio") as Promise<number>;
      const dark = () => pages.evaluate(url, `matchMedia("(prefers-color-scheme: dark)").matches`) as Promise<boolean>;
      const [scale, system] = [await ratio(), await dark()];
      await choose(app.page, "Start page");
      await expect.poll(async () => (await pages.find(url)) === undefined).toBe(true);

      const settings = await browserSettings(app.page);
      const pick = async (row: string, label: string, option: string | RegExp) => {
        await settings.section.locator(row).getByRole("combobox", { name: label }).click();
        await app.page.getByRole("option", { name: option }).click();
      };
      // The search engine first: nothing is typed into an address bar until it is this computer's own.
      await pick("#browser-search-engine", "Search engine", "Custom");
      const custom = settings.section.getByRole("textbox", { name: "Custom search URL" });
      await custom.fill(engine);
      await custom.press("Enter");
      await expect(settings.section).not.toContainText("Searches use DuckDuckGo until then.");
      await settings.advanced();
      await pick("#browser-default-viewport", "Default browser viewport", /^Pixel 7/);
      await pick("#browser-default-zoom", "Default browser zoom", "125%");
      await pick("#browser-default-appearance", "Default browser appearance", system ? "Light" : "Dark");
      const stored = JSON.parse(
        (await app.page.evaluate(() => localStorage.getItem("agent.browser.device.v1"))) ?? "{}",
      ) as Record<string, unknown>;
      expect(stored).toMatchObject({
        searchEngine: "custom",
        customSearchUrl: engine,
        defaultZoom: 1.25,
        defaultAppearance: system ? "light" : "dark",
        defaultViewport: { kind: "preset", preset: "pixel-7", width: 412, height: 915 },
      });
      await settings.close();

      // Words that are no address go to the engine Settings names, which here is the fixture.
      await open(app.page, "two words");
      const search = `http://127.0.0.1:${server.port}`;
      await expect.poll(() => pages.title(search)).toBe("Search");
      expect(await pages.evaluate(search, `new URL(location.href).searchParams.get("q")`)).toBe("two words");
      // The view is a new one, and started as Settings says.
      await expect(tab).toHaveAttribute("data-browser-device", "412x915");
      await expect(tab.getByRole("toolbar", { name: "Browser device toolbar" })).toBeVisible();
      // At 125% the view's pixels are not the page's: the size is the page's to within the rounding of one.
      await expect
        .poll(async () => {
          const [width, height] = (await pages.evaluate(search, "[innerWidth, innerHeight]")) as number[];
          return Math.abs(width! - 412) <= 1 && Math.abs(height! - 915) <= 1;
        })
        .toBe(true);
      await expect(tab.getByRole("button", { name: "Reset zoom (125%)" })).toBeVisible();
      await expect
        .poll(async () => Math.round((((await pages.evaluate(search, "devicePixelRatio")) as number) / scale) * 100))
        .toBe(125);
      await expect
        .poll(() => pages.evaluate(search, `matchMedia("(prefers-color-scheme: dark)").matches`))
        .toBe(!system);
    } finally {
      await pages.close().catch(() => undefined);
      await app.quit();
    }
  } finally {
    server.child.kill();
    removeHome(home);
  }
});
