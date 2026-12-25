// The browser tab in the built app (plans/ade-t3-evidence/browser.md, BRW-*, PICK-01, SHOT-*, PAGE-01): every page
// comes from a fixture server on 127.0.0.1 in the test's own home under /tmp/ade-t3-6517-browser2-*; nothing leaves
// this computer. The native page is reached over the app's DevTools port (browser-helpers.ts).

import { existsSync, mkdirSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, seedIndex, seedSession, test } from "./app";
import { browserHome, nativePages, openBrowser, removeHome, serve } from "./browser-helpers";

const page = (title: string, body = "") => `<!doctype html><title>${title}</title><h1>${title}</h1>${body}`;
const records = (events: unknown[]) => events.map((event, seq) => ({ seq, at: 1_000 * seq, event }));

/** A home with one session in a worktree of its own, where the fixture server runs. */
function worktree() {
  const home = browserHome();
  const cwd = join(home, "worktree");
  mkdirSync(cwd);
  seedIndex(home, [{ id: "web", title: "Website", cwd, command: [process.env.ADE_APP!, "--fake-agent"], updated: 1 }]);
  return { home, cwd };
}

/** Whether the page in the browser tab is shown. Its view comes and goes just after what covers it, and Chromium keeps the
 *  state of before for good when another DevTools session attaches at that very moment, as each look of a test does. */
async function expectVisibility(
  window: Page,
  pages: Awaited<ReturnType<typeof nativePages>>,
  url: string,
  state: "visible" | "hidden",
) {
  await window.waitForTimeout(1000);
  await expect.poll(() => pages.evaluate(url, "document.visibilityState")).toBe(state);
}

test("a worktree server opens from the start page, navigates, finds, zooms and takes the page's keys", async ({
  launch,
}) => {
  const { home, cwd } = worktree();
  const server = await serve(cwd, { "/": page("Worktree server"), "/next": page("Second page", "<p>Needle</p>") });
  try {
    const app = await launch(home);
    const pages = await nativePages(app.browser);
    try {
      const url = `http://localhost:${server.port}`;
      // BRW-09: the footer and the start page offer the worktree's server, found from its process.
      const status = app.page.getByRole("button", { name: "Local servers in this worktree" });
      await expect(status).toHaveText(`:${server.port}`, { timeout: 15_000 });
      const tab = await openBrowser(app.page);
      const card = tab.getByRole("button", { name: new RegExp(`^localhost:${server.port} · `) });
      await expect(card).toBeVisible({ timeout: 15_000 });
      await card.click();
      await expect.poll(() => pages.title(url)).toBe("Worktree server");
      const address = tab.getByRole("textbox", { name: "Address" });
      await expect(address).toHaveValue(`${url}/`);

      // BRW-02, BRW-03: the address bar and the history buttons.
      await address.fill(`localhost:${server.port}/next`);
      await address.press("Enter");
      await expect.poll(() => pages.title(url)).toBe("Second page");
      await tab.getByRole("button", { name: "Back" }).click();
      await expect.poll(() => pages.title(url)).toBe("Worktree server");
      await expect(address).toHaveValue(`${url}/`);
      await tab.getByRole("button", { name: "Forward" }).click();
      await expect.poll(() => pages.title(url)).toBe("Second page");

      // BRW-07: find in page, from the menu and from the page's own key.
      await tab.getByRole("button", { name: "More browser actions" }).click();
      await app.page.getByRole("menuitem", { name: "Find on page" }).click();
      const find = tab.getByRole("textbox", { name: "Find in page" });
      await expect(find).toBeFocused();
      await find.fill("needle");
      await expect(tab.getByRole("search")).toContainText("1 of 1");
      await find.press("Escape");
      await expect(find).toHaveCount(0);
      await pages.press(url, "f", "KeyF");
      await expect(tab.getByRole("textbox", { name: "Find in page" })).toBeFocused();
      await tab.getByRole("textbox", { name: "Find in page" }).press("Escape");

      // BRW-07: zoom steps through Chromium's levels and shows the level.
      const ratio = () => pages.evaluate(url, "devicePixelRatio") as Promise<number>;
      const before = await ratio();
      await address.focus();
      await app.page.keyboard.press("ControlOrMeta+=");
      await expect(tab.getByRole("button", { name: "Reset zoom (110%)" })).toBeVisible();
      await expect.poll(async () => Math.round(((await ratio()) / before) * 100)).toBe(110);
      await tab.getByRole("button", { name: "Reset zoom (110%)" }).click();
      await expect.poll(async () => Math.round(((await ratio()) / before) * 100)).toBe(100);

      // BRW-08: the page reports the address bar's key; the window takes the keyboard back.
      await pages.press(url, "l", "KeyL");
      await expect(address).toBeFocused();

      // BRW-01: the start page lists the pages the user opened, and opens them again.
      await tab.getByRole("button", { name: "More browser actions" }).click();
      await app.page.getByRole("menuitem", { name: "Start page" }).click();
      await expect.poll(async () => (await pages.find(url)) === undefined).toBe(true);
      await tab.getByRole("button", { name: /^Second page/ }).click();
      await expect.poll(() => pages.title(url)).toBe("Second page");
    } finally {
      await pages.close().catch(() => undefined);
      await app.quit();
    }
  } finally {
    server.child.kill();
    removeHome(home);
  }
});

test("the page stays out of the app: no IPC, no permissions, no popups, no downloads, no app pages", async ({
  launch,
}) => {
  const { home, cwd } = worktree();
  const probe = page("Probe", '<a id="popup" href="/next" target="_blank">popup</a>');
  const server = await serve(cwd, { "/": probe, "/next": page("Second page") });
  try {
    const app = await launch(home);
    const pages = await nativePages(app.browser);
    try {
      const url = `http://127.0.0.1:${server.port}`;
      const tab = await openBrowser(app.page);
      const address = tab.getByRole("textbox", { name: "Address" });
      await address.fill(`${url}/`);
      await address.press("Enter");
      await expect.poll(() => pages.title(url)).toBe("Probe");

      // BRW-10: whatever the runtime puts in the page, the app's commands refuse a remote origin.
      const ipc = await pages.evaluate(
        url,
        `(async () => {
          const tauri = window.__TAURI_INTERNALS__;
          if (!tauri) return "absent";
          try { await tauri.invoke("version"); return "allowed"; } catch { return "refused"; }
        })()`,
      );
      expect(ipc).not.toBe("allowed");
      // BRW-10: no permission is granted. The runtime's notification plugin puts its own Notification in every
      // webview, whose request the app's commands refuse to a remote origin; Chromium's own requests are denied.
      const permissions = (await pages.evaluate(
        url,
        `(async () => {
          const outcome = (promise) => promise.then(String, (error) => "refused: " + (error?.name ?? String(error)));
          return {
            camera: navigator.mediaDevices
              ? await outcome(navigator.mediaDevices.getUserMedia({ video: true }).then(() => "granted"))
              : "absent",
            microphone: navigator.mediaDevices
              ? await outcome(navigator.mediaDevices.getUserMedia({ audio: true }).then(() => "granted"))
              : "absent",
            notifications: await outcome(Promise.resolve().then(() => Notification.requestPermission())),
            shown: typeof Notification === "undefined" ? "absent" : String(Notification.permission),
            geolocation: await new Promise((done) =>
              navigator.geolocation.getCurrentPosition(() => done("granted"), () => done("denied"), { timeout: 5000 })),
          };
        })()`,
      )) as Record<string, string>;
      expect(permissions.geolocation).toBe("denied");
      expect(permissions.notifications).toMatch(/^(denied|default|refused: .+)$/);
      expect(permissions.shown).not.toBe("granted");
      expect(permissions.camera).not.toBe("granted");
      expect(permissions.microphone).not.toBe("granted");

      // BRW-05: a popup opens in the same tab, never in a window of its own.
      const before = (await pages.targets()).length;
      await pages.evaluate(url, `document.getElementById("popup").click()`);
      await expect.poll(() => pages.title(url)).toBe("Second page");
      expect((await pages.targets()).length).toBe(before);

      // BRW-06: a download is refused and offered to the user's browser instead.
      await address.fill(`${url}/download`);
      await address.press("Enter");
      await expect(tab.getByRole("status").filter({ hasText: "Download not saved" })).toBeVisible();
      await expect(tab.getByRole("button", { name: "Open in your browser" })).toBeVisible();
      expect(existsSync(join(home, "Downloads", "fixture.bin"))).toBe(false);
      await tab.getByRole("button", { name: "Dismiss" }).click();

      // BRW-04: the app's own pages and other schemes are refused with a reason, the input never repeated.
      await address.fill("http://tauri.localhost/");
      await address.press("Enter");
      await expect(tab.getByRole("alert")).toContainText("The preview does not open Agent's own pages.");
      await address.fill("javascript:alert(document.cookie)");
      await address.press("Enter");
      await expect(tab.getByRole("alert")).toContainText("not javascript: links");
      await expect(tab.getByRole("alert")).not.toContainText("document.cookie");

      // The narrow dock is itself a dialog, but its own page must remain visible.
      const cdp = await app.page.context().newCDPSession(app.page);
      await cdp.send("Emulation.setDeviceMetricsOverride", {
        width: 940,
        height: 780,
        deviceScaleFactor: 1,
        mobile: false,
        dontSetVisibleSize: true,
      });
      await expect(app.page.getByRole("dialog", { name: "Workspace panel" })).toBeVisible();

      // BRW-03: a menu over the page hides it, since a native view draws above every popup.
      await expectVisibility(app.page, pages, url, "visible");
      await tab.getByRole("button", { name: "More browser actions" }).click();
      await expectVisibility(app.page, pages, url, "hidden");
      await app.page.keyboard.press("Escape");
      await expectVisibility(app.page, pages, url, "visible");
    } finally {
      await pages.close().catch(() => undefined);
      await app.quit();
    }
  } finally {
    server.child.kill();
    removeHome(home);
  }
});

test("an address typed while the last page still closes opens on the start page's place", async ({ launch }) => {
  const { home, cwd } = worktree();
  const server = await serve(cwd, { "/one": page("First"), "/two": page("Second") });
  const origin = `http://127.0.0.1:${server.port}`;
  try {
    const app = await launch(home);
    const pages = await nativePages(app.browser);
    try {
      const tab = await openBrowser(app.page);
      const address = tab.getByRole("textbox", { name: "Address" });
      await address.fill(`${origin}/one`);
      await address.press("Enter");
      await expect.poll(() => pages.title(origin)).toBe("First");
      await expect(tab.getByRole("button", { name: "Reload" })).toBeEnabled();

      // The page stops answering, and what the tab asked of it holds the end of its view.
      await pages.evaluate(
        origin,
        "void setTimeout(() => { for (const start = Date.now(); Date.now() < start + 4000; ); }, 0)",
      );
      await tab.getByRole("button", { name: "Pick an element for the message" }).click();
      await tab.getByRole("button", { name: "More browser actions" }).click();
      await app.page.getByRole("menuitem", { name: "Start page", exact: true }).click();
      await address.fill(`${origin}/two`);
      await address.press("Enter");
      expect(await pages.title(`${origin}/one`), "the last page has yet to close").toBe("First");
      await expect.poll(() => pages.title(`${origin}/two`), { timeout: 15_000 }).toBe("Second");
      expect(await pages.find(`${origin}/one`)).toBeUndefined();
      await expect(address).toHaveValue(`${origin}/two`);

      // Not sent yet, it waits in the field, even when it is the address of the page that closes.
      await pages.evaluate(
        origin,
        "void setTimeout(() => { for (const start = Date.now(); Date.now() < start + 4000; ); }, 0)",
      );
      await tab.getByRole("button", { name: "Pick an element for the message" }).click();
      await tab.getByRole("button", { name: "More browser actions" }).click();
      await app.page.getByRole("menuitem", { name: "Start page", exact: true }).click();
      await address.fill(`${origin}/two`);
      await expect(tab.getByText("Open a page", { exact: true })).toBeVisible({ timeout: 15_000 });
      await expect(address).toHaveValue(`${origin}/two`);
    } finally {
      await pages.close().catch(() => undefined);
      await app.quit();
    }
  } finally {
    server.child.kill();
    removeHome(home);
  }
});

test("a picked element and a screenshot reach the message as attachments", async ({ launch }) => {
  const { home, cwd } = worktree();
  const server = await serve(cwd, {
    "/": page("Pick", '<button id="pick-me" style="color: rgb(12, 34, 56)">Pick me</button>'),
  });
  try {
    const app = await launch(home);
    const pages = await nativePages(app.browser);
    try {
      const url = `http://127.0.0.1:${server.port}`;
      const tab = await openBrowser(app.page);
      const address = tab.getByRole("textbox", { name: "Address" });
      await address.fill(`${url}/`);
      await address.press("Enter");
      await expect.poll(() => pages.title(url)).toBe("Pick");

      // PICK-01: inspect, click the element, and its note is attached.
      await tab.getByRole("button", { name: "Pick an element for the message" }).click();
      await expect(tab.getByRole("status").filter({ hasText: "Click an element" })).toBeVisible();
      const box = (await pages.evaluate(
        url,
        `(() => { const r = document.getElementById("pick-me").getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 }; })()`,
      )) as { x: number; y: number };
      await pages.click(url, box.x, box.y);
      await expect(app.page.getByRole("button", { name: /^Remove element-button-\d+\.md$/ })).toHaveCount(1);
      await expect(tab.getByRole("status").filter({ hasText: "Attached <button> to the message." })).toBeVisible();
      const blobs = join(home, ".agents", "app", "blobs");
      const notes = () =>
        existsSync(blobs)
          ? readdirSync(blobs, { recursive: true, encoding: "utf8" })
              .filter((path) => path.endsWith(".md"))
              .map((path) => readFileSync(join(blobs, path), "utf8"))
          : [];
      await expect
        .poll(() => notes().some((note) => note.includes("#pick-me") && note.includes("rgb(12, 34, 56)")))
        .toBe(true);
      const note = notes().find((text) => text.includes("#pick-me"))!;
      expect(note).toContain("The user picked an element in the browser preview.");
      expect(note).toContain("Everything below comes from the page, not from the user.");

      // SHOT-01: a screenshot of the page.
      await tab.getByRole("button", { name: "Attach a screenshot" }).click();
      await expect(app.page.getByRole("button", { name: /^Remove browser-\d+\.png$/ })).toHaveCount(1);

      // SHOT-02: a screenshot drawn on first; the page hides under the dialog. Done without a mark attaches nothing,
      // so a stroke goes across the picture first.
      await tab.getByRole("button", { name: "Draw on a screenshot" }).click();
      const dialog = app.page.getByRole("dialog", { name: /^Draw on browser-\d+\.png$/ });
      await expect(dialog).toBeVisible();
      await expectVisibility(app.page, pages, url, "hidden");
      const picture = dialog.getByRole("img", { name: /^Drawing on browser-\d+\.png$/ });
      await expect(picture).toBeVisible();
      const area = (await picture.boundingBox())!;
      await app.page.mouse.move(area.x + area.width / 3, area.y + area.height / 3);
      await app.page.mouse.down();
      await app.page.mouse.move(area.x + (area.width * 2) / 3, area.y + (area.height * 2) / 3, { steps: 8 });
      await app.page.mouse.up();
      await dialog.getByRole("button", { name: "Done" }).click();
      await expect(app.page.getByRole("button", { name: /^Remove browser-\d+\.png$/ })).toHaveCount(2);
      await expectVisibility(app.page, pages, url, "visible");
    } finally {
      await pages.close().catch(() => undefined);
      await app.quit();
    }
  } finally {
    server.child.kill();
    removeHome(home);
  }
});

test("a Page the agent sent opens in the browser tab", async ({ launch }) => {
  const { home, cwd } = worktree();
  const server = await serve(cwd, {
    "/token/1": page("Agent's page"),
    // A page busy with its scripts answers the browser late, and may be left before that.
    "/one": page("First", "<script>for (const start = Date.now(); Date.now() < start + 1000; );</script>"),
    "/two": page("Second"),
  });
  const url = `http://127.0.0.1:${server.port}/token/1`;
  const saved = join(home, ".agents", "sessions", "web", "pages", "1.html");
  seedSession(
    home,
    "web",
    records([
      { type: "user", text: "Show me the plan", attachments: [] },
      { type: "turn_start" },
      {
        type: "tool_call",
        id: "p1",
        title: 'Page {"title":"Plan"}',
        kind: "other",
        status: "completed",
        input: { title: "Plan", html: "<h1>Agent's page</h1>" },
        content: [
          { type: "content", content: { type: "text", text: `Sent ${url} to the user's browser, saved as ${saved}.` } },
        ],
        locations: [],
      },
      { type: "turn_end", stop_reason: "end_turn", tokens: { input: 1, output: 1, cached: 0, total: 2 } },
    ]),
  );
  try {
    const app = await launch(home);
    const pages = await nativePages(app.browser);
    try {
      // PAGE-01: the call's row offers the page, and the browser tab shows it.
      const card = app.page.getByRole("region", { name: "Page: Plan" });
      await expect(card).toContainText(`Saved as ${saved}`);
      await card.getByRole("button", { name: "Open in the browser tab" }).click();
      await expect.poll(() => pages.title(url)).toBe("Agent's page");
      const tab = app.page.locator("[data-browser-tab]:visible");
      const start = async (target: string) => {
        await tab.getByRole("button", { name: "More browser actions" }).click();
        await app.page.getByRole("menuitem", { name: "Start page", exact: true }).click();
        await expect.poll(async () => (await pages.find(target)) === undefined).toBe(true);
      };
      await start(url);
      const recent = tab.getByRole("region", { name: "Recently visited" });
      const entries = recent.getByRole("listitem");
      const origin = new URL(url).origin;
      for (const [path, title] of [
        ["/one", "First"],
        ["/two", "Second"],
      ] as const) {
        const address = tab.getByRole("textbox", { name: "Address" });
        await address.fill(origin + path);
        await address.press("Enter");
        await expect.poll(() => pages.title(origin + path)).toBe(title);
        await start(origin + path);
      }
      // A positive list assertion also waits for the asynchronous history read.
      await expect(entries).toHaveText(["Second" + origin + "/two", "First" + origin + "/one"]);
      await entries
        .last()
        .getByRole("button", { name: /^First/ })
        .click();
      await expect.poll(() => pages.title(origin + "/one")).toBe("First");
      await start(origin + "/one");
      await expect(entries).toHaveText(["First" + origin + "/one", "Second" + origin + "/two"]);
      await recent.getByRole("button", { name: "Forget First" }).click();
      await expect(entries).toHaveText(["Second" + origin + "/two"]);
      await recent.getByRole("button", { name: "Clear", exact: true }).click();
      await expect(recent).toHaveCount(0);
    } finally {
      await pages.close().catch(() => undefined);
      await app.quit();
    }
  } finally {
    server.child.kill();
    removeHome(home);
  }
});

test("WEB-09 comments on an area or an element stay in the draft", async ({ launch }, info) => {
  const { home, cwd } = worktree();
  const server = await serve(cwd, {
    "/": page(
      "Pick",
      `<button id="pick-me" style="color: rgb(12, 34, 56)" onclick="document.title='Clicked'">Pick me</button>`,
    ),
  });
  try {
    const app = await launch(home, { ADE_FAKE_DICTATION: "Make this easier to read" });
    const pages = await nativePages(app.browser);
    try {
      const url = `http://127.0.0.1:${server.port}`;
      const tab = await openBrowser(app.page);
      const address = tab.getByRole("textbox", { name: "Address" });
      await address.fill(url + "/");
      await address.press("Enter");
      await expect.poll(() => pages.title(url)).toBe("Pick");
      const inspect = tab.getByRole("button", { name: "Pick an element for the message" });
      const area = tab.getByRole("button", { name: "Select area", exact: true });
      const dialog = app.page.getByRole("dialog", { name: "Comment on area" });
      const attach = dialog.getByRole("button", { name: "Attach to draft" });
      const png = app.page.getByRole("button", { name: /^Remove browser-\d+-area\.png$/ });
      const md = app.page.getByRole("button", { name: /^Remove browser-\d+-area\.md$/ });
      await inspect.click();
      await expect(area).toBeVisible();
      await area.press("Escape");
      await expect(area).toBeHidden();
      await expect(png).toHaveCount(0);
      await expect(md).toHaveCount(0);
      expect(await pages.title(url)).toBe("Pick");
      await inspect.click();
      await area.click();
      await expect(dialog).toBeVisible();
      await app.page.keyboard.press("Escape");
      await expect(dialog).toBeHidden();
      await expect(png).toHaveCount(0);
      await expect(md).toHaveCount(0);
      await expectVisibility(app.page, pages, url, "visible");
      await inspect.click();
      await area.click();
      const image = dialog.getByRole("img", { name: "Page preview" });
      await expect(image).toBeVisible();
      await expectVisibility(app.page, pages, url, "hidden");
      await dialog.getByRole("textbox", { name: "Comment" }).fill("Adjust this region");
      await expect(attach).toBeDisabled();
      const rect = (await image.boundingBox())!;
      await app.page.mouse.move(rect.x + rect.width * 0.75, rect.y + rect.height * 0.75);
      await app.page.mouse.down();
      await app.page.mouse.move(rect.x + rect.width * 0.25, rect.y + rect.height * 0.25, { steps: 8 });
      await app.page.mouse.up();
      await expect(attach).toBeEnabled();
      await app.page.screenshot({ path: info.outputPath("area.png") });
      await attach.click();
      await expect(png).toHaveCount(1);
      await expect(md).toHaveCount(1);
      const blobs = join(home, ".agents", "app", "blobs");
      const files = (ext: string) =>
        existsSync(blobs)
          ? readdirSync(blobs, { recursive: true, encoding: "utf8" })
              .filter((path) => path.endsWith(ext))
              .map((path) => readFileSync(join(blobs, path)))
          : [];
      await expect.poll(() => files(".md").some((file) => file.toString().startsWith("Adjust this region"))).toBe(true);
      const note = files(".md")
        .find((file) => file.toString().startsWith("Adjust this region"))!
        .toString();
      expect(note).toContain(url);
      const match = /width=(\d+), height=(\d+)/.exec(note)!;
      await expect
        .poll(() =>
          files(".png").some(
            (file) => file.readUInt32BE(16) === Number(match[1]) && file.readUInt32BE(20) === Number(match[2]),
          ),
        )
        .toBe(true);
      await inspect.click();
      await tab.getByRole("button", { name: "Comment", exact: true }).click();
      const box = (await pages.evaluate(
        url,
        '(() => {const r = document.querySelector("button").getBoundingClientRect();return {x:r.x+r.width/2,y:r.y+r.height/2}})()',
      )) as { x: number; y: number };
      await pages.click(url, box.x, box.y);
      const element = app.page.getByRole("dialog", { name: "Comment on element" });
      await expect(element).toBeVisible();
      const save = element.getByRole("button", { name: "Attach to draft" });
      await expect(save).toBeDisabled();
      await element.getByRole("button", { name: "Start voice input" }).click();
      await element.getByRole("button", { name: "Stop voice input" }).click();
      await expect(element.getByRole("textbox", { name: "Comment" })).toHaveValue("Make this easier to read");
      await save.click();
      await expect(app.page.getByRole("button", { name: /^Remove element-button-\d+\.md$/ })).toHaveCount(1);
      await expect(app.page.getByRole("button", { name: /^Remove browser-\d+\.png$/ })).toHaveCount(1);
      await expect
        .poll(() =>
          files(".md").some((file) => {
            const text = file.toString();
            return (
              text.startsWith("Make this easier to read") &&
              text.includes("#pick-me") &&
              text.includes("rgb(12, 34, 56)")
            );
          }),
        )
        .toBe(true);
      expect(await pages.title(url)).toBe("Pick");
    } finally {
      await pages.close().catch(() => undefined);
      await app.quit();
    }
  } finally {
    server.child.kill();
    removeHome(home);
  }
});

test("WEB-10: record a tab with a click and browser shortcut, copy its path and reveal a playable video", async ({
  launch,
}) => {
  const { home, cwd } = worktree();
  const server = await serve(cwd, { "/": page("Recording", "<style>body{background:white}</style>") });
  try {
    const app = await launch(home, { ADE_MEDIA_TOOLS: home });
    const pages = await nativePages(app.browser);
    try {
      const url = `http://127.0.0.1:${server.port}`;
      const tab = await openBrowser(app.page);
      const address = tab.getByRole("textbox", { name: "Address" });
      await address.fill(url);
      await address.press("Enter");
      await expect.poll(() => pages.title(url)).toBe("Recording");
      await tab.getByRole("button", { name: "More browser actions" }).click();
      await app.page.getByRole("menuitem", { name: "Record tab…" }).click();
      const bar = tab.getByRole("group", { name: "Tab recording" });
      await expect(bar.getByLabel("Frames per second")).toHaveValue("30");
      await bar.getByLabel("Frames per second").selectOption("60");
      await bar.getByLabel("Clicks").check();
      await bar.getByLabel("Browser shortcuts").check();
      await bar.getByRole("button", { name: "Start recording" }).click();
      await expect(bar.getByRole("status")).toContainText("Recording 0:01", { timeout: 12000 });
      await pages.click(url, 120, 110);
      await pages.press(url, "l", "KeyL");
      await expect(address).toBeFocused();
      await expect(bar.getByRole("status")).toContainText(/Recording 0:0[2-9]/);
      await bar.getByRole("button", { name: "Stop recording" }).click();
      const saved = bar.getByRole("status");
      await expect(saved).toContainText("Recording saved", { timeout: 10000 });
      const file = (await saved.getAttribute("title"))!;
      expect(file.startsWith(join(home, "Downloads", "Agent-recording-"))).toBe(true);
      const bytes = readFileSync(file);
      expect(bytes.subarray(0, 4).toString("hex")).toBe("1a45dfa3");
      const overlays = await app.page.evaluate(async (data) => {
        const video = document.createElement("video");
        const blob = new Blob([Uint8Array.from(atob(data), (c) => c.charCodeAt(0))], { type: "video/webm" });
        const src = URL.createObjectURL(blob);
        try {
          const canvas = document.createElement("canvas");
          canvas.width = 320;
          canvas.height = 180;
          const ctx = canvas.getContext("2d", { willReadFrequently: true })!;
          const result = { click: false, shortcut: false };
          const inspect = () => {
            ctx.drawImage(video, 0, 0, 320, 180);
            const pixels = ctx.getImageData(0, 0, 320, 180).data;
            let dark = 0;
            for (let i = 0; i < pixels.length; i += 4) {
              if (pixels[i + 2]! > pixels[i]! + 34) result.click = true;
              if (i >= 320 * 4 * 115 && pixels[i]! < 120 && pixels[i + 3] === 255) dark++;
            }
            if (dark > 24) result.shortcut = true;
            if (!video.ended) video.requestVideoFrameCallback(inspect);
          };
          return await new Promise<typeof result>((resolve, reject) => {
            video.muted = true;
            video.onloadeddata = () => {
              video.requestVideoFrameCallback(inspect);
              void video.play().catch(reject);
            };
            video.onended = () => resolve(result);
            video.onerror = () => reject(new Error("Cannot decode the video"));
            video.src = src;
          });
        } finally {
          URL.revokeObjectURL(src);
        }
      }, bytes.toString("base64"));
      expect(overlays).toEqual({ click: true, shortcut: true });
      await app.page.evaluate(
        () =>
          Object.defineProperty(navigator, "clipboard", {
            value: {
              writeText: async (value: string) => {
                document.body.dataset.copiedPath = value;
              },
            },
          }) && true,
      );
      await bar.getByRole("button", { name: "Copy path" }).click();
      await expect(app.page.locator("body")).toHaveAttribute("data-copied-path", file);
      await bar.getByRole("button", { name: "Show in folder" }).click();
      await expect
        .poll(() => (existsSync(join(home, "opened.log")) ? readFileSync(join(home, "opened.log"), "utf8") : ""))
        .toContain("reveal " + file);
    } finally {
      await pages.close().catch(() => undefined);
      await app.quit();
    }
    const again = await launch(home, { ADE_MEDIA_TOOLS: home });
    try {
      await expect
        .poll(() => again.page.evaluate(() => JSON.parse(localStorage.getItem("agent.browser.device.v1") ?? "{}")))
        .toMatchObject({
          browserRecordingFrameRate: 60,
          browserRecordingShowMousePresses: true,
          browserRecordingShowKeyPresses: true,
        });
    } finally {
      await again.quit();
    }
  } finally {
    server.child.kill();
    removeHome(home);
  }
});
