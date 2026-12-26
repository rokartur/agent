// Several browser tabs in one panel, in the built app (plans/ade-t3-evidence/browser-tabs.md, BTAB-*; rows WIN-51,
// WEB-01, WEB-03, WEB-04): where a tab says it is, its sound, a copy of it and the keys it takes from the window. Every
// page comes from a fixture server on 127.0.0.1 in the test's own home under /tmp/ade-t3-6517-browser2-*; nothing
// leaves this computer, and the only profile read is the one the test's own app makes there. The native page is
// reached over the app's DevTools port (browser-helpers.ts); what the native view reported is read from the tab's
// `data-browser-*` attributes.

import { mkdirSync, realpathSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import type { Page } from "@playwright/test";
import { expect, seedIndex, test } from "./app";
import { browserHome, nativePages, openBrowser, removeHome, serve } from "./browser-helpers";

const page = (title: string, body = "") => `<!doctype html><title>${title}</title><h1>${title}</h1>${body}`;

/**
 * A looping tone the page plays when told to: one second of 440 Hz at a thousandth of full scale, so the Studio's
 * speakers stay quiet while Chromium still decodes sound.
 */
const TONE = `<audio id="tone" loop></audio><script>
  const rate = 8000, count = rate, wav = new DataView(new ArrayBuffer(44 + count * 2));
  const text = (at, value) => [...value].forEach((letter, index) => wav.setUint8(at + index, letter.charCodeAt(0)));
  text(0, "RIFF"); wav.setUint32(4, 36 + count * 2, true); text(8, "WAVE"); text(12, "fmt ");
  wav.setUint32(16, 16, true); wav.setUint16(20, 1, true); wav.setUint16(22, 1, true); wav.setUint32(24, rate, true);
  wav.setUint32(28, rate * 2, true); wav.setUint16(32, 2, true); wav.setUint16(34, 16, true); text(36, "data");
  wav.setUint32(40, count * 2, true);
  for (let at = 0; at < count; at++) wav.setInt16(44 + at * 2, Math.sin((at / rate) * 2 * Math.PI * 440) * 32, true);
  document.getElementById("tone").src = URL.createObjectURL(new Blob([wav.buffer], { type: "audio/wav" }));
</script>`;
const PLAY = `document.getElementById("tone").play().then(() => true)`;
const tone = (script: string) => `(() => { const tone = document.getElementById("tone"); ${script} })()`;

/** A home with two sessions in a worktree of their own, where the fixture server runs; "web" opens first. */
function worktree() {
  const home = browserHome();
  const cwd = join(home, "worktree");
  mkdirSync(cwd);
  const command = [process.env.ADE_APP!, "--fake-agent"];
  seedIndex(home, [
    { id: "web", title: "Website", cwd, command, updated: 2 },
    { id: "other", title: "Other work", cwd, command, updated: 1 },
  ]);
  return { home, cwd };
}

/** The tab in front, by what its component reports of its native view. */
const front = (app: Page) => app.locator("[data-browser-tab]:visible");
const open = async (app: Page, address: string) => {
  const field = front(app).getByRole("textbox", { name: "Address" });
  await field.fill(address);
  await field.press("Enter");
};
const menu = async (app: Page, tab: string, item: string) => {
  // A menu that has just closed is still leaving the page, and one opened over it would show every item twice.
  await expect(app.getByRole("menu")).toHaveCount(0);
  await app.locator(`[data-tab="${tab}"]`).click({ button: "right" });
  await app.getByRole("menuitem", { name: item, exact: true }).click();
};

test("a tab says where it is, as a new tab would open it again (BTAB-01, WEB-01)", async ({ launch }) => {
  const { home, cwd } = worktree();
  const server = await serve(cwd, { "/": page("Tabs home"), "/next": page("Second page") });
  const file = join(cwd, "local page.html");
  writeFileSync(file, page("Local file"));
  try {
    const app = await launch(home);
    const pages = await nativePages(app.browser);
    try {
      const url = `http://localhost:${server.port}`;
      const targets = async () => (await pages.targets()).length;
      const before = await targets();
      const renderers = await pages.renderers();
      expect(renderers).toBeGreaterThan(0);
      // WEB-01: the default key opens the browser, and its start page has no native page, starts no process for one
      // and says nothing of one.
      await app.page.keyboard.press("ControlOrMeta+Shift+J");
      const tab = front(app.page);
      await expect(tab).toHaveCount(1);
      await expect(tab.getByText("Open a page")).toBeVisible();
      await expect(tab).not.toHaveAttribute("data-browser-location");
      await expect(tab).not.toHaveAttribute("data-browser-muted");
      expect(await targets()).toBe(before);
      expect(await pages.renderers()).toBe(renderers);

      await open(app.page, `localhost:${server.port}`);
      await expect.poll(() => pages.title(url)).toBe("Tabs home");
      await expect(tab).toHaveAttribute("data-browser-location", `${url}/`);
      expect(await targets()).toBe(before + 1);
      expect(await pages.renderers()).toBeGreaterThan(renderers);

      // The page moves itself: the address changes without a new document.
      await pages.evaluate(url, `history.pushState({}, "", "/pushed?x=1")`);
      await expect(tab).toHaveAttribute("data-browser-location", `${url}/pushed?x=1`);
      await pages.evaluate(url, `location.hash = "part"`);
      await expect(tab).toHaveAttribute("data-browser-location", `${url}/pushed?x=1#part`);

      await open(app.page, `${url}/next`);
      await expect.poll(() => pages.title(url)).toBe("Second page");
      await expect(tab).toHaveAttribute("data-browser-location", `${url}/next`);

      // A page that does not answer: the address to try again, not the one before it.
      const closed = "http://127.0.0.1:9/gone";
      await open(app.page, closed);
      await expect(tab.getByText("This page can't be reached")).toBeVisible();
      await expect(tab).toHaveAttribute("data-browser-location", closed);

      // A local file is served from an address of this tab's own; what a new tab opens is the file, by its real path.
      const local = pathToFileURL(realpathSync(file)).href;
      await open(app.page, file);
      await expect(tab).toHaveAttribute("data-browser-location", local);
      await expect(tab.getByRole("textbox", { name: "Address" })).toHaveValue(local);

      await tab.getByRole("button", { name: "More browser actions" }).click();
      await app.page.getByRole("menuitem", { name: "Start page" }).click();
      await expect(tab.getByText("Open a page")).toBeVisible();
      await expect(tab).not.toHaveAttribute("data-browser-location");
      await expect.poll(targets).toBe(before);
    } finally {
      await pages.close().catch(() => undefined);
      await app.quit();
    }
  } finally {
    server.child.kill();
    removeHome(home);
  }
});

test("a tab's sound is muted by the browser itself and stays so (WIN-51, WEB-04, BTAB-02, BTAB-08)", async ({
  launch,
}) => {
  const { home, cwd } = worktree();
  const server = await serve(cwd, { "/": page("Sound", TONE), "/next": page("More sound", TONE) });
  try {
    const app = await launch(home);
    const pages = await nativePages(app.browser);
    try {
      const url = `http://localhost:${server.port}`;
      await openBrowser(app.page);
      const tab = front(app.page);
      await open(app.page, url);
      await expect.poll(() => pages.title(url)).toBe("Sound");
      await expect(tab).toHaveAttribute("data-browser-muted", "false");
      await expect(tab).toHaveAttribute("data-browser-audible", "false");
      const view = await tab.getAttribute("data-browser-tab");

      // BTAB-08: the page plays, and the tab in the strip gets its speaker.
      expect(await pages.evaluate(url, PLAY)).toBe(true);
      await expect(tab).toHaveAttribute("data-browser-audible", "true");
      await app.page.getByRole("button", { name: "Mute Sound", exact: true }).click();
      await expect(tab).toHaveAttribute("data-browser-muted", "true");
      await expect(app.page.getByRole("button", { name: "Unmute Sound", exact: true })).toBeVisible();
      // Muting is the browser's, not the page's: the element plays on at full volume, unheard.
      expect(await pages.evaluate(url, tone("return !tone.paused && !tone.muted && tone.volume === 1;"))).toBe(true);
      await expect(tab).toHaveAttribute("data-browser-audible", "true");

      // WIN-51: another session and back. The tab is the window's: the same native view, still muted, still playing.
      await app.page.locator('[data-session="other"]').click();
      await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "other");
      await app.page.locator('[data-session="web"]').click();
      await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "web");
      const again = app.page.locator(`[data-browser-tab="${view}"]`);
      await expect(again).toHaveAttribute("data-browser-muted", "true");
      // The tone loops every second, and its time is 0 at the turn.
      await expect.poll(() => pages.evaluate(url, tone("return !tone.paused && tone.currentTime > 0;"))).toBe(true);

      // What the page does to its own element is its own: the speaker follows it, the mute does not.
      await pages.evaluate(url, tone("tone.muted = true;"));
      await expect(again).toHaveAttribute("data-browser-audible", "false");
      await pages.evaluate(url, tone("tone.muted = false; tone.volume = 0;"));
      await expect(again).toHaveAttribute("data-browser-audible", "false");
      await pages.evaluate(url, tone("tone.volume = 1;"));
      await expect(again).toHaveAttribute("data-browser-audible", "true");
      await pages.evaluate(url, tone("tone.pause();"));
      await expect(again).toHaveAttribute("data-browser-audible", "false");
      await expect(again).toHaveAttribute("data-browser-muted", "true");

      // BTAB-02: another page and a reload are still silent, and a new document says nothing until it plays.
      await open(app.page, `${url}/next`);
      await expect.poll(() => pages.title(url)).toBe("More sound");
      await expect(again).toHaveAttribute("data-browser-muted", "true");
      await expect(again).toHaveAttribute("data-browser-audible", "false");
      expect(await pages.evaluate(url, PLAY)).toBe(true);
      await expect(again).toHaveAttribute("data-browser-audible", "true");
      await again.getByRole("button", { name: "Reload" }).click();
      await expect(again).toHaveAttribute("data-browser-audible", "false");
      await expect(again).toHaveAttribute("data-browser-muted", "true");

      // The tab's menu names what it would do, and turns the sound back on.
      await menu(app.page, "browser", "Unmute tab");
      await expect(again).toHaveAttribute("data-browser-muted", "false");
      await app.page.locator('[data-tab="browser"]').click({ button: "right" });
      await expect(app.page.getByRole("menuitem", { name: "Mute tab", exact: true })).toBeVisible();
      await app.page.keyboard.press("Escape");
    } finally {
      await pages.close().catch(() => undefined);
      await app.quit();
    }
  } finally {
    server.child.kill();
    removeHome(home);
  }
});

test("a copy of a tab is a tab of its own, at the same page and as silent (BTAB-04, BTAB-05, WIN-51)", async ({
  launch,
}) => {
  const { home, cwd } = worktree();
  const server = await serve(cwd, { "/": page("Original", TONE), "/next": page("Second page") });
  try {
    const app = await launch(home);
    const pages = await nativePages(app.browser);
    try {
      const url = `http://localhost:${server.port}`;
      const shown = async () => (await pages.targets()).filter((target) => target.url.startsWith(url)).length;
      await openBrowser(app.page);
      await open(app.page, `${url}/#kept`);
      await expect.poll(() => pages.title(url)).toBe("Original");
      const first = await front(app.page).getAttribute("data-browser-tab");
      const original = app.page.locator(`[data-browser-tab="${first}"]`);
      await menu(app.page, "browser", "Mute tab");
      await expect(original).toHaveAttribute("data-browser-muted", "true");

      await menu(app.page, "browser", "Duplicate");
      const copies = app.page.locator('[data-tab^="browser:"]');
      await expect(copies).toHaveCount(1);
      // The copy is in front with a native view of its own, at the page the first one is at, silent from its first
      // moment: the mute went with the call that made the view.
      const copy = front(app.page);
      await expect(copy).toHaveAttribute("data-browser-location", `${url}/#kept`);
      await expect(copy).toHaveAttribute("data-browser-muted", "true");
      expect(await copy.getAttribute("data-browser-tab")).not.toBe(first);
      await expect.poll(shown).toBe(2);
      // BTAB-04: the first tab is behind, alive and unmoved.
      await expect(original).toBeHidden();
      await expect(original).toHaveAttribute("data-browser-location", `${url}/#kept`);
      // No id repeats in the window's document with two tabs in it.
      const repeated = await app.page.evaluate(() => {
        const ids = [...document.querySelectorAll("[id]")].map((element) => element.id);
        return ids.filter((id, index) => ids.indexOf(id) !== index);
      });
      expect(repeated).toEqual([]);

      // Each goes its own way: the copy to another page and loud again, the first where it was and silent.
      await open(app.page, `${url}/next`);
      await expect(copy).toHaveAttribute("data-browser-location", `${url}/next`);
      // The longer title moves the strip, which closes a menu that is open then.
      await expect(copies).toContainText("Second page");
      const key = await copies.getAttribute("data-tab");
      await menu(app.page, key!, "Unmute tab");
      await expect(copy).toHaveAttribute("data-browser-muted", "false");
      await expect(original).toHaveAttribute("data-browser-location", `${url}/#kept`);
      await expect(original).toHaveAttribute("data-browser-muted", "true");

      // Closing the copy closes its page alone.
      await menu(app.page, key!, "Close");
      await expect(copies).toHaveCount(0);
      await expect.poll(shown).toBe(1);
      await expect(original).toBeVisible();
      await expect.poll(() => pages.title(url)).toBe("Original");
      await expect(original).toHaveAttribute("data-browser-muted", "true");
    } finally {
      await pages.close().catch(() => undefined);
      await app.quit();
    }
  } finally {
    server.child.kill();
    removeHome(home);
  }
});

test("with the keyboard in the tab, reload and zoom are the tab's and not the window's (BTAB-06, WEB-03)", async ({
  launch,
}) => {
  const { home, cwd } = worktree();
  const server = await serve(cwd, { "/": page("Keys") });
  try {
    const app = await launch(home);
    const pages = await nativePages(app.browser);
    try {
      const url = `http://localhost:${server.port}`;
      await openBrowser(app.page);
      const tab = front(app.page);
      await open(app.page, url);
      await expect.poll(() => pages.title(url)).toBe("Keys");
      const address = tab.getByRole("textbox", { name: "Address" });
      // The window's document carries a mark a reload would lose, and has a width a zoom would change.
      await app.page.evaluate(() => Object.assign(window, { adeKeysMark: true }));
      const marked = () => app.page.evaluate(() => (window as { adeKeysMark?: boolean }).adeKeysMark === true);
      const width = () => app.page.evaluate(() => window.innerWidth);
      /** When the page's document began; `otherwise` while a reload has the page between two documents. */
      const loaded = (otherwise: number) =>
        (pages.evaluate(url, "performance.timeOrigin") as Promise<number>).catch(() => otherwise);
      const ratio = () => pages.evaluate(url, "devicePixelRatio") as Promise<number>;
      const [wide, scale, first] = [await width(), await ratio(), await loaded(0)];
      expect(first).toBeGreaterThan(0);

      await address.focus();
      await app.page.keyboard.press("ControlOrMeta+=");
      await expect(tab.getByRole("button", { name: "Reset zoom (110%)" })).toBeVisible();
      await expect.poll(async () => Math.round(((await ratio()) / scale) * 100)).toBe(110);
      expect(await width()).toBe(wide);
      await address.focus();
      await app.page.keyboard.press("ControlOrMeta+-");
      await expect.poll(async () => Math.round(((await ratio()) / scale) * 100)).toBe(100);
      await address.focus();
      await app.page.keyboard.press("ControlOrMeta+-");
      await expect(tab.getByRole("button", { name: "Reset zoom (90%)" })).toBeVisible();
      await address.focus();
      await app.page.keyboard.press("ControlOrMeta+0");
      await expect.poll(async () => Math.round(((await ratio()) / scale) * 100)).toBe(100);
      expect(await width()).toBe(wide);

      await address.focus();
      await app.page.keyboard.press("ControlOrMeta+r");
      await expect.poll(() => loaded(first)).not.toBe(first);
      const second = await loaded(0);
      expect(second).toBeGreaterThan(first);
      await address.focus();
      await app.page.keyboard.press("ControlOrMeta+Shift+r");
      await expect.poll(() => loaded(second)).not.toBe(second);
      expect(await marked()).toBe(true);
      expect(await width()).toBe(wide);
    } finally {
      await pages.close().catch(() => undefined);
      await app.quit();
    }
  } finally {
    server.child.kill();
    removeHome(home);
  }
});

test("the mouse's thumb buttons go back and forward, over the page and over the tab's bar (WEB-03)", async ({
  launch,
}) => {
  const { home, cwd } = worktree();
  const server = await serve(cwd, { "/": page("One"), "/two": page("Two"), "/three": page("Three") });
  try {
    const app = await launch(home);
    const pages = await nativePages(app.browser);
    try {
      const url = `http://localhost:${server.port}`;
      await openBrowser(app.page);
      const tab = front(app.page);
      await open(app.page, url);
      await expect.poll(() => pages.title(url)).toBe("One");
      await open(app.page, `${url}/two`);
      await expect.poll(() => pages.title(url)).toBe("Two");
      await open(app.page, `${url}/three`);
      await expect.poll(() => pages.title(url)).toBe("Three");

      // Over the page, the press is the page's browser's own.
      await pages.thumb(url, "back");
      await expect.poll(() => pages.title(url)).toBe("Two");
      await expect(tab).toHaveAttribute("data-browser-location", `${url}/two`);
      await pages.thumb(url, "forward");
      await expect.poll(() => pages.title(url)).toBe("Three");

      // Over the tab's own bar the window gets the press, and hands it to the tab's page: the app's own history,
      // which Chromium would step, stays where it is.
      const path = await app.page.evaluate(() => location.href);
      const bar = tab.getByRole("textbox", { name: "Address" });
      const thumb = (button: number) =>
        bar.evaluate((element, button) => {
          const press = (type: string) =>
            element.dispatchEvent(new MouseEvent(type, { button, bubbles: true, cancelable: true }));
          return [press("mousedown"), press("mouseup")];
        }, button);
      // Both presses are taken: the field does not get the focus, and the window does not navigate.
      expect(await thumb(3)).toEqual([false, false]);
      await expect.poll(() => pages.title(url)).toBe("Two");
      await expect(bar).not.toBeFocused();
      expect(await thumb(3)).toEqual([false, false]);
      await expect.poll(() => pages.title(url)).toBe("One");
      // Nowhere further back: the press is still the tab's, and nothing moves.
      await expect(tab.getByRole("button", { name: "Back", exact: true })).toBeDisabled();
      expect(await thumb(3)).toEqual([false, false]);
      expect(await thumb(4)).toEqual([false, false]);
      await expect.poll(() => pages.title(url)).toBe("Two");
      expect(await app.page.evaluate(() => location.href)).toBe(path);
    } finally {
      await pages.close().catch(() => undefined);
      await app.quit();
    }
  } finally {
    server.child.kill();
    removeHome(home);
  }
});
