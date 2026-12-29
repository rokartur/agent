// What the sidebar's suites share: sessions and device preferences seeded into a home, the rows the list shows, its
// shelves and menus, and the page's copies and drags. Not a suite itself (`playwright.config.ts` runs `*.e2e.ts`).
import { memoryClipboard } from "./desktop-fixtures";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import type { Locator, Page } from "@playwright/test";
import { expect, newHome, readIndex, seedIndex, test, type Launch } from "./app";

/** An index record of a session in `cwd`; `updated` orders the list, newest first. */
export const session = (cwd: string, id: string, updated: number, more: Record<string, unknown> = {}) => ({
  id,
  title: id.toUpperCase(),
  cwd,
  updated,
  command: [],
  ...more,
});

/** Lists the threads by attention, the view with the shelves and the groups. A start and a reload list by project. */
export const byAttention = (page: Page) => viewOption(page, "Group by project");

/** Flips one of the list's switches in the View options menu beside the search; the Changes panel has one too. */
export async function viewOption(page: Page, name: string) {
  await page
    .locator(".sidebar-header")
    .getByRole("button", { name: /^View options/ })
    .click();
  const option = page.getByRole("menuitemcheckbox", { name, exact: true });
  await option.click();
  // The menu fades out, and until it is gone `getByRole("menu")` finds two.
  await expect(option).toHaveCount(0);
  // The menu lay over the first rows, and the pointer would rest on one of them.
  await page.mouse.move(1, 1);
}

/** Opens a page from the footer's More pages menu. */
export async function morePage(page: Page, name: string) {
  await page.getByRole("button", { name: "More pages", exact: true }).click();
  await page.getByRole("menuitem", { name, exact: true }).click();
}

/** `test` for the suites about that view: every launch shows it. */
export const attentionTest = test.extend<{ launch: Launch }>({
  launch: async ({ launch }, use) => {
    await use(async (...args) => {
      const app = await launch(...args);
      await byAttention(app.page);
      return app;
    });
  },
});

/** Settings of the window store (`~/.agents/app/settings.json`), merged into what is there. */
export function seedSettings(home: string, settings: Record<string, unknown>) {
  const file = join(home, ".agents", "app", "settings.json");
  mkdirSync(dirname(file), { recursive: true });
  const saved = existsSync(file) ? (JSON.parse(readFileSync(file, "utf8")) as Record<string, unknown>) : {};
  writeFileSync(file, JSON.stringify({ ...saved, ...settings }));
}

/**
 * The device's sidebar preferences, as `sidebar_views_set_pref` keeps them: under `sidebar` in the window store's
 * `settings.json` (`~/.agents/settings.json` beside it is the CLI's). What the app saved there stays.
 */
export function seedPrefs(home: string, prefs: Record<string, unknown>) {
  const file = join(home, ".agents", "app", "settings.json");
  const saved = existsSync(file) ? (JSON.parse(readFileSync(file, "utf8")) as Record<string, unknown>) : {};
  seedSettings(home, { sidebar: { ...(saved.sidebar as Record<string, unknown> | undefined), ...prefs } });
}

/** Three idle threads in one folder, `a` the newest and open. */
export async function threeThreads(launch: Launch, prefs?: Record<string, unknown>, home = newHome()) {
  seedIndex(home, [session(home, "a", 3), session(home, "b", 2), session(home, "c", 1)]);
  if (prefs) seedPrefs(home, prefs);
  const app = await launch(home);
  const row = (id: string) => app.page.locator(`[data-session="${id}"]`);
  await expect(row("a")).toBeVisible();
  return { app, home, row };
}

/** The sessions the list shows, top to bottom. */
export const listed = (page: Page) =>
  page.locator("[data-session]").evaluateAll((rows) => rows.map((row) => row.getAttribute("data-session")));

/** The list's items by key (`row:<id>`, `group:<id>`, `folder:<path>`, `shelf:<name>`), top to bottom. */
export const itemKeys = (page: Page) =>
  page.locator("[data-item-key]").evaluateAll((items) =>
    items
      .map((item) => [item.getAttribute("data-item-key"), item.getBoundingClientRect().top] as const)
      .sort((a, b) => a[1] - b[1])
      .map(([key]) => key),
  );

/** The last state the index holds for session `id`. */
export const lastRecord = (home: string, id: string) =>
  readIndex(home)
    .filter((record) => record.id === id)
    .at(-1);

/** The thread's `sidebar` extension in the index: group, settle, snooze, auto-settle. */
export const sidebarOf = (home: string, id: string) => (lastRecord(home, id)?.sidebar ?? {}) as Record<string, unknown>;

/** Opens a shelf that starts folded, so its rows show. */
export async function unfold(shelf: Locator) {
  await expect(shelf).toBeVisible();
  if ((await shelf.getAttribute("aria-expanded")) === "false") await shelf.click();
}

/** Right-clicks the row of session `id` and picks `path`: a submenu's label, then its item. */
export async function rowMenu(page: Page, id: string, ...path: string[]) {
  await page.locator(`[data-session="${id}"]`).click({ button: "right" });
  await pick(page, ...path);
}

/** Picks `path` in an open menu: every label but the last opens a submenu. */
export async function pick(page: Page, ...path: string[]) {
  for (const [index, label] of path.entries()) {
    const item = page.getByRole("menuitem", { name: label, exact: true });
    if (index < path.length - 1) await item.hover();
    else await item.click();
  }
}

/** What the clipboard holds now. */
export const clipboard = (page: Page) => page.evaluate(() => navigator.clipboard.readText());

/** What Copy puts on the clipboard, without the system's. */
export const recordCopies = memoryClipboard;

/** Drags one row onto the middle of another with the pointer. */
export async function dragRow(page: Page, from: Locator, to: Locator) {
  await from.hover();
  await page.mouse.down();
  const start = (await from.boundingBox())!;
  await page.mouse.move(start.x + start.width / 2 + 6, start.y + start.height / 2, { steps: 2 });
  // The list draws its Pinned and Active boundaries for the drag, and a gap over each row on the way: both move `to`.
  for (let aim = 0; aim < 2; aim++) {
    await page.waitForTimeout(150);
    const target = (await to.boundingBox())!;
    await page.mouse.move(target.x + target.width / 2, target.y + target.height / 2, { steps: 4 });
  }
  await page.mouse.up();
}
