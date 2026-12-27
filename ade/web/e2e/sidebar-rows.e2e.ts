// The sidebar's rows in the built app, one T3 Code 0.1.18 behaviour (6517) and its edge case per test: the menus of a
// draft and a thread, Copy, unpin and its Undo, the custom snooze, delete, the keyboard (F2, Shift+F10, focus that
// follows a row to another shelf), search with no result, drag and drop, the settle sweep and what a restart keeps.
// `sidebar-t3.e2e.ts` has the first gestures; `sidebar.e2e.ts` ADE's own picking, archive, chips and project menu.
import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Locator, Page } from "@playwright/test";
import { expect, newHome, readIndex, seedIndex, workspaceViewport } from "./app";
import {
  attentionTest as test,
  dragRow,
  listed,
  clipboard,
  seedPrefs,
  session,
  threeThreads,
  unfold,
} from "./sidebar-helpers";
import { paintedTheme } from "./theme";

/** A computed colour's alpha: 1 when opaque. */
const alpha = (color: string) => {
  const numbers = color.match(/[\d.]+/g)?.map(Number) ?? [];
  return numbers.length > 3 ? numbers[3]! : 1;
};

test("a draft's menu copies its project path and branch, opens project settings and disables Copy without a project (BAR-21, BAR-49)", async ({
  launch,
}) => {
  const home = newHome();
  const repo = join(home, "repo");
  mkdirSync(repo);
  execFileSync("git", ["init", "--quiet", "--initial-branch=feature/sidebar", repo]);
  // Core's "No project": the store's scratch folder. Any other folder is a project of its own.
  const scratch = join(home, ".agents", "app", "scratch");
  mkdirSync(scratch, { recursive: true });
  seedIndex(home, [
    { kind: "project", path: repo },
    session(repo, "a", 3),
    { ...session(repo, "p", 2), title: "", draft: "a draft in the project" },
    { ...session(scratch, "s", 1), title: "", draft: "a draft without one" },
  ]);
  const app = await launch(home);
  const { page } = app;
  const draft = (id: string) => page.locator(`[data-testid="sidebar-draft-row"][data-session="${id}"]`);
  await expect(draft("p")).toContainText("a draft in the project");
  await expect(draft("s")).toContainText("a draft without one");
  const menu = page.getByRole("menu");

  await draft("p").click({ button: "right" });
  await expect(menu).toBeVisible();
  await expect(menu.getByRole("menuitem")).toHaveText(["Copy", "Project settings", "Discard draft"]);
  await menu.getByRole("menuitem", { name: "Copy" }).hover();
  await page.getByRole("menuitem", { name: "Path", exact: true }).click();
  await expect.poll(() => clipboard(page)).toBe(repo);
  await draft("p").click({ button: "right" });
  await menu.getByRole("menuitem", { name: "Copy" }).hover();
  await page.getByRole("menuitem", { name: "Branch", exact: true }).click();
  await expect.poll(() => clipboard(page)).toBe("feature/sidebar");
  await page.evaluate(() => navigator.clipboard.writeText(""));
  await page.locator('[data-session="a"]').click({ button: "right" });
  await page.getByRole("menuitem", { name: "Copy other" }).hover();
  await page.getByRole("menuitem", { name: "Branch", exact: true }).click();
  await expect.poll(() => clipboard(page)).toBe("feature/sidebar");
  await draft("p").click({ button: "right" });
  await menu.getByRole("menuitem", { name: "Project settings" }).click();
  const project = page.getByRole("dialog", { name: "Project settings" });
  await expect(project).toContainText(repo);
  await page.keyboard.press("Escape");
  await expect(project).toHaveCount(0);

  // The app's private scratch folder is not a project path.
  await draft("s").click({ button: "right" });
  await expect(menu.getByRole("menuitem")).toHaveText(["Copy", "Discard draft"]);
  await expect(menu.getByRole("menuitem", { name: "Copy" })).toBeDisabled();
  await app.quit();
});

test("Unpin offers Undo, which puts the thread back in its pinned place; with confirmation it asks first (BAR-25, BAR-33)", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [
    session(home, "a", 4),
    session(home, "p", 3, { section: "pinned", order: 1 }),
    session(home, "q", 2, { section: "pinned", order: 2 }),
    session(home, "b", 1),
  ]);
  const app = await launch(home);
  const { page } = app;
  const row = (id: string) => page.locator(`[data-session="${id}"]`);
  await expect(row("p")).toHaveAttribute("data-section", "pinned");
  const before = await listed(page);
  expect(before.slice(0, 2)).toEqual(["p", "q"]);
  await row("p").getByRole("button", { name: "Unpin thread" }).click();
  await expect(row("p")).toHaveAttribute("data-section", "active");
  const notice = page.getByRole("status", { name: "Unpinned 1 thread." });
  await expect(notice).toContainText("Unpinned,");
  await notice.getByRole("button", { name: "Undo" }).click();
  await expect(row("p")).toHaveAttribute("data-section", "pinned");
  await expect.poll(() => listed(page)).toEqual(before);
  await app.quit();

  seedPrefs(home, { confirmThreadUnpin: true });
  const again = await launch(home);
  const ask = again.page.getByRole("alertdialog");
  const pinned = again.page.locator('[data-session="q"]');
  await pinned.getByRole("button", { name: "Unpin thread" }).click();
  await expect(ask).toContainText('Unpin thread "Q"?');
  await ask.getByRole("button", { name: "Cancel" }).click();
  await expect(ask).toHaveCount(0);
  await expect(pinned).toHaveAttribute("data-section", "pinned");
  await pinned.getByRole("button", { name: "Unpin thread" }).click();
  await ask.getByRole("button", { name: "Unpin", exact: true }).click();
  await expect(pinned).toHaveAttribute("data-section", "active");
  await again.quit();
});

test("a custom snooze turns down a time in the past and snoozes until the one chosen; Indefinitely has no end (BAR-38)", async ({
  launch,
}) => {
  const { app, row } = await threeThreads(launch);
  const { page } = app;
  await row("b").hover();
  await row("b").getByRole("button", { name: "Snooze thread" }).click();
  await page.getByRole("menuitem", { name: "Custom…" }).click();
  const dialog = page.getByRole("dialog", { name: "Custom snooze" });
  await expect(dialog).toBeVisible();
  await dialog.getByLabel("Date").fill("2020-01-01");
  await dialog.getByRole("button", { name: "Snooze", exact: true }).click();
  await expect(dialog.getByRole("alert")).toBeVisible();
  await expect(row("b")).toHaveAttribute("data-section", "active");
  await dialog.getByRole("button", { name: "Duration" }).click();
  await dialog.getByLabel("Snooze for").fill("3");
  await dialog.getByRole("button", { name: "Snooze", exact: true }).click();
  await expect(dialog).toHaveCount(0);
  await unfold(page.getByTestId("sidebar-snoozed-shelf-toggle"));
  await expect(row("b")).toHaveAttribute("data-section", "snoozed");

  await row("c").hover();
  await row("c").getByRole("button", { name: "Snooze thread" }).click();
  await page.getByRole("menuitem", { name: /^Indefinitely/ }).click();
  await expect(row("c")).toHaveAttribute("data-section", "snoozed");
  await app.quit();
});

test("Delete asks first by default; Cancel changes nothing and Delete clears the thread for good (BAR-42)", async ({
  launch,
}) => {
  const { app, home, row } = await threeThreads(launch);
  const { page } = app;
  const records = () => readIndex(home).filter((record) => record.id === "c").length;
  const before = records();
  await row("c").click({ button: "right" });
  await page.getByRole("menuitem", { name: "Delete…" }).click();
  const ask = page.getByRole("alertdialog");
  await expect(ask).toContainText('Delete thread "C"?');
  await ask.getByRole("button", { name: "Cancel" }).click();
  await expect(ask).toHaveCount(0);
  await expect(row("c")).toBeVisible();
  expect(records()).toBe(before);
  await row("c").click({ button: "right" });
  await page.getByRole("menuitem", { name: "Delete…" }).click();
  await ask.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(row("c")).toHaveCount(0);
  // The index forgets it: core compacts the log without the thread.
  await expect.poll(records).toBe(0);
  await app.quit();
});

test("F2 renames the focused thread and Escape keeps its title without writing it (BAR-45)", async ({ launch }) => {
  const { app, home, row } = await threeThreads(launch);
  const records = () => readIndex(home).filter((record) => record.id === "b").length;
  const before = records();
  await row("b").focus();
  await app.page.keyboard.press("F2");
  const field = row("b").getByRole("textbox", { name: "Thread title" });
  await expect(field).toBeFocused();
  // Its type is compared with the web's by the scene `bar_rename`.
  expect((await field.boundingBox())!.height).toBe(20);
  const card = (await row("b").boundingBox())!;
  const input = (await field.boundingBox())!;
  expect(input.x - card.x).toBe(30);
  expect(input.y - card.y).toBe(6);
  // The status glyph before the field, the row's buttons after it.
  expect(card.width - input.width).toBe(92);
  await field.fill("Not kept");
  await field.dispatchEvent("keydown", { key: "Enter", isComposing: true });
  await expect(field).toBeFocused();
  expect(records()).toBe(before);
  await field.press("Escape");
  await expect(field).toHaveCount(0);
  await expect(row("b").locator(".sb-title")).toHaveText("B");
  expect(records()).toBe(before);
  await row("b").press("F2");
  await expect(field).toHaveValue("B");
  await field.fill("A deliberate name");
  await field.press("Enter");
  await expect.poll(() => readIndex(home).findLast((record) => record.id === "b")?.title).toBe("A deliberate name");
  await expect(row("b").locator(".sb-title")).toHaveText("A deliberate name");
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  await app.quit();
});

test("Shift+F10 opens the focused row's menu beside the row, not at the pointer (BAR-46)", async ({ launch }) => {
  const { app, row } = await threeThreads(launch);
  const { page } = app;
  // On a small display the window is lower, and the menu shifts up to show its last action, as the next test checks.
  await workspaceViewport(page, 1100);
  await page.mouse.move(await page.evaluate(() => innerWidth - 10), 32);
  await row("b").focus();
  await page.keyboard.press("Shift+F10");
  const menu = page.getByRole("menu");
  await expect(menu).toBeVisible();
  await expect(menu.getByRole("menuitem", { name: "Rename…" })).toBeVisible();
  await expect(menu.getByRole("menuitem", { name: "Regenerate title" })).toHaveCount(0);
  const card = (await row("b").boundingBox())!;
  await expect
    .poll(async () => {
      const box = (await menu.boundingBox())!;
      return Math.max(Math.abs(box.x - card.x), Math.abs(box.y - card.y - card.height));
    })
    .toBeLessThanOrEqual(0.5);
  await page.keyboard.press("Escape");
  await expect(menu).toHaveCount(0);
  await expect(row("b")).toBeFocused();
  await app.quit();
});

test("BAR-46: the compact menu shifts up to show the last action without scrolling", async ({ launch }) => {
  const { app, row } = await threeThreads(launch);
  const { page } = app;
  await workspaceViewport(page, 720);
  await page.keyboard.press("ControlOrMeta+b");
  await expect(row("c")).toBeVisible();
  await row("c").press("Shift+F10");
  const menu = page.getByRole("menu");
  await expect(menu.getByRole("menuitem", { name: "Delete…" })).toBeInViewport({ ratio: 1 });
  // The opening animation scales the menu from 96%. Its place is chosen before Agent says whether "Mark unread" and
  // "New thread on branch" (28 px each) apply, so without them its last edge is up to 56 px, and the few px of that
  // animation, above 620 - 4.
  await expect
    .poll(async () => {
      const box = (await menu.boundingBox())!;
      const gap = 616 - box.y - box.height;
      return gap >= -0.5 && gap <= 64;
    })
    .toBe(true);
  expect(await menu.evaluate((el) => el.scrollHeight - el.clientHeight)).toBe(0);
  await page.keyboard.press("Escape");
  await expect(row("c")).toBeFocused();
  await app.quit();
});

test("a row that moves to a folded shelf hands focus to the row now in its place (BAR-44)", async ({ launch }) => {
  const { app, row } = await threeThreads(launch);
  const { page } = app;
  await row("b").focus();
  await page.keyboard.press("Shift+F10");
  await page.getByRole("menu").getByRole("menuitem", { name: "Settle", exact: true }).press("Enter");
  await expect(row("b")).toHaveCount(0);
  await expect(row("c")).toBeFocused();
  await app.quit();
});

test("Copy link, Thread ID and Path copy this thread's; Branch is disabled without a branch (BAR-49)", async ({
  launch,
}) => {
  const { app, home, row } = await threeThreads(launch);
  const { page } = app;
  await row("b").click({ button: "right" });
  await page.getByRole("menuitem", { name: "Copy link" }).click();
  await expect.poll(() => clipboard(page)).toBe("agent://threads/b");
  await row("b").click({ button: "right" });
  await page.getByRole("menuitem", { name: "Copy other" }).hover();
  await expect(page.getByRole("menuitem", { name: "Branch", exact: true })).toBeDisabled();
  await page.getByRole("menuitem", { name: "Thread ID" }).click();
  await expect.poll(() => clipboard(page)).toBe("b");
  await row("b").click({ button: "right" });
  await page.getByRole("menuitem", { name: "Copy other" }).hover();
  await page.getByRole("menuitem", { name: "Path", exact: true }).click();
  await expect.poll(() => clipboard(page)).toBe(home);
  await app.quit();
});

test("a search with no match says No threads found, and its clear button empties the field (BAR-06)", async ({
  launch,
}) => {
  const { app, row } = await threeThreads(launch);
  const { page } = app;
  const search = page.getByRole("searchbox", { name: "Search threads" });
  const clear = page.getByRole("button", { name: "Clear thread search" });
  await expect(clear).toHaveCount(0);
  await search.fill("no thread is called this");
  await expect(row("a")).toHaveCount(0);
  await expect(page.getByRole("complementary", { name: "Sessions" }).getByRole("status")).toHaveText(
    "No threads found",
  );
  await clear.click();
  await expect(search).toHaveValue("");
  await expect(search).toBeFocused();
  await expect(clear).toHaveCount(0);
  await expect(row("a")).toBeVisible();
  await app.quit();
});

test("a restart keeps the project scope and the shelves as they were left (BAR-04, BAR-27)", async ({ launch }) => {
  const home = newHome();
  const one = join(home, "one");
  const two = join(home, "two");
  mkdirSync(one);
  mkdirSync(two);
  seedIndex(home, [session(one, "a", 3), session(two, "b", 2), session(one, "s", 1, { section: "settled" })]);
  const first = await launch(home);
  const row = (page: Page, id: string) => page.locator(`[data-session="${id}"]`);
  await expect(row(first.page, "b")).toBeVisible();
  await first.page.getByRole("button", { name: "Project scope", exact: true }).click();
  await first.page.getByRole("dialog", { name: "Projects" }).getByRole("option", { name: "one", exact: true }).click();
  await expect(row(first.page, "b")).toHaveCount(0);
  await unfold(first.page.getByTestId("sidebar-settled-shelf-toggle"));
  await expect(row(first.page, "s")).toBeVisible();
  await first.quit();

  const second = await launch(home);
  await expect(second.page.getByRole("button", { name: "Project scope: one" })).toBeVisible();
  await expect(row(second.page, "a")).toBeVisible();
  await expect(row(second.page, "b")).toHaveCount(0);
  await expect(second.page.getByTestId("sidebar-settled-shelf-toggle")).toHaveAttribute("aria-expanded", "true");
  await expect(row(second.page, "s")).toBeVisible();
  await second.quit();
});

test("a drag puts a thread above the row it lands on; a drop on its own place writes nothing (BAR-28)", async ({
  launch,
}) => {
  const { app, home, row } = await threeThreads(launch);
  const { page } = app;
  expect(await listed(page)).toEqual(["a", "b", "c"]);
  const records = () => readIndex(home).filter((record) => record.id === "b").length;
  const before = records();
  await dragRow(page, row("b"), row("b"));
  await page.waitForTimeout(500);
  expect(records()).toBe(before);
  expect(await listed(page)).toEqual(["a", "b", "c"]);
  await dragRow(page, row("c"), row("a"));
  await expect.poll(() => listed(page)).toEqual(["c", "a", "b"]);
  expect(
    readIndex(home)
      .filter((record) => record.id === "c")
      .at(-1),
  ).toHaveProperty("order");
  await app.quit();
});

test("a press on Settle swept over the rows below settles them all; Escape drops the sweep (BAR-32)", async ({
  launch,
}) => {
  const { app, row } = await threeThreads(launch);
  const { page } = app;
  const centre = async (target: Locator) => {
    const box = (await target.boundingBox())!;
    return [box.x + box.width / 2, box.y + box.height / 2] as const;
  };
  await row("a").hover();
  const button = row("a").getByRole("button", { name: "Settle thread" });
  await page.mouse.move(...(await centre(button)));
  await page.mouse.down();
  await page.mouse.move(...(await centre(row("b"))), { steps: 4 });
  await page.mouse.move(...(await centre(row("c"))), { steps: 4 });
  await expect(page.locator('[data-sweeping="true"]')).toHaveCount(3);
  await page.keyboard.press("Escape");
  await page.mouse.up();
  await expect(page.locator('[data-sweeping="true"]')).toHaveCount(0);
  expect(await listed(page)).toEqual(["a", "b", "c"]);

  await row("a").hover();
  await page.mouse.move(...(await centre(button)));
  await page.mouse.down();
  await page.mouse.move(...(await centre(row("b"))), { steps: 4 });
  await page.mouse.move(...(await centre(row("c"))), { steps: 4 });
  await page.mouse.up();
  const shelf = page.getByTestId("sidebar-settled-shelf-toggle");
  await expect(shelf).toContainText("3");
  await expect(page.getByRole("status", { name: "Settled 3 threads." })).toContainText("Settled 3,");
  await app.quit();
});

test("from light to dark the open, hovered and picked rows take T3's dark tones, not white (SES-01's report)", async ({
  launch,
}) => {
  const { app, row } = await threeThreads(launch);
  const { page } = app;
  const background = (id: string) => row(id).evaluate((card) => getComputedStyle(card).backgroundColor);
  await paintedTheme(page, "light");
  await expect(row("a")).toHaveAttribute("aria-current", "true");
  expect(await background("a")).toBe("rgb(255, 255, 255)");

  await paintedTheme(page, "dark");
  // T3's `[data-app-sidebar]` in dark: the open row at 11 % of the foreground, a hovered one at 8 %, a picked one at 7 %.
  expect(alpha(await background("a"))).toBeCloseTo(0.11, 2);
  await row("b").hover();
  await expect.poll(async () => alpha(await background("b"))).toBeCloseTo(0.08, 2);
  await row("c").click({ modifiers: [process.platform === "darwin" ? "Meta" : "Control"] });
  await expect(row("c")).toHaveAttribute("aria-pressed", "true");
  await page.mouse.move(await page.evaluate(() => innerWidth - 10), 32);
  await expect.poll(async () => alpha(await background("c"))).toBeCloseTo(0.07, 2);
  // The title keeps the window's foreground, light on the dark card.
  const title = await row("a")
    .locator(".sb-title")
    .evaluate((text) => getComputedStyle(text).color);
  const foreground = await page.evaluate(() => {
    const probe = document.body.appendChild(document.createElement("span"));
    probe.style.color = "var(--foreground)";
    const color = getComputedStyle(probe).color;
    probe.remove();
    return color;
  });
  expect(title).toBe(foreground);
  await app.quit();
});

test("BAR-44 keyboard focus follows a thread moving from Active to Pinned", async ({ launch }) => {
  const { app, row } = await threeThreads(launch);
  await row("b").focus();
  await app.page.keyboard.press("Shift+F10");
  await app.page.getByRole("menuitem", { name: "Pin", exact: true }).press("Enter");
  await expect(row("b")).toHaveAttribute("data-section", "pinned");
  await expect(row("b")).toBeFocused();
  await app.quit();
});

test("BAR-05 hiding the only environment of a project remembers its scope and filters drafts and search", async ({
  launch,
}) => {
  const home = newHome();
  const local = join(home, "local");
  const remote = join(home, "orchard");
  mkdirSync(local);
  mkdirSync(remote);
  // Only metadata is needed. No real host is contacted.
  const agent = (host: string) => [join(home, "absent-agent"), "serve", "--on", host];
  const command = agent("pear");
  const records = [
    session(local, "a", 9),
    session(remote, "b", 8, { command, title: "Harvest log" }),
    session(remote, "d", 7, { command, title: "", draft: "Harvest draft" }),
  ];
  seedIndex(home, records);
  const { page, quit } = await launch(home);
  const scope = (p: Page) => p.getByRole("button", { name: /^Project scope/ });
  await scope(page).click();
  await page.getByRole("option", { name: "orchard", exact: true }).click();
  await expect.poll(() => listed(page)).toEqual(["d", "b"]);
  await scope(page).click();
  await page.getByRole("button", { name: "All environments" }).click();
  // The box follows the saved setting, so it may turn a moment after the click, which `uncheck()` does not wait for.
  await page.getByRole("checkbox", { name: "pear" }).click();
  await expect(page.getByRole("checkbox", { name: "pear" })).not.toBeChecked();
  await expect(scope(page)).toHaveAccessibleName("Project scope · Local");
  await page.keyboard.press("Escape");
  await expect.poll(() => listed(page)).toEqual(["a"]);
  const search = page.getByRole("searchbox", { name: "Search threads" });
  await search.fill("Harvest");
  await expect(page.getByRole("complementary", { name: "Sessions" }).getByRole("status")).toHaveText(
    "No threads found",
  );
  await expect.poll(() => listed(page)).toEqual([]);
  await search.fill("");
  await quit();
  seedIndex(home, [...records, session(local, "c", 5, { command: agent("plum") })]);
  const next = await launch(home);
  await expect.poll(() => listed(next.page)).toEqual(["a", "c"]);
  await scope(next.page).click();
  await expect(next.page.getByRole("checkbox", { name: "plum" })).toBeChecked();
  await next.page.getByRole("checkbox", { name: "pear" }).click();
  await expect(next.page.getByRole("checkbox", { name: "pear" })).toBeChecked();
  await expect(scope(next.page)).toHaveAccessibleName("Project scope: orchard");
  await next.page.keyboard.press("Escape");
  await expect.poll(() => listed(next.page)).toEqual(["d", "b"]);
  await next.quit();
});

test("BAR-07 pinning a project requires all its machines and survives restart outside folder mode", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "The fake host list uses a POSIX shell.");
  const home = newHome();
  const first = join(home, "apple"),
    shared = join(home, "pear");
  mkdirSync(first);
  mkdirSync(shared);
  const remote = (name: string) => ({ command: [join(home, "agent"), "serve", "--on", name] });
  seedIndex(home, [
    session(first, "a", 4),
    session(shared, "b", 3),
    session(shared, "c", 2, remote("east")),
    session(shared, "d", 1, remote("west")),
  ]);
  const env = { PATH: home + ":" + process.env.PATH };
  writeFileSync(
    join(home, "agent"),
    `#!/bin/sh
[ "$*" = "connect --hosts" ] || exit 1
echo "east online"
if test -f "$HOME/ready"; then echo "west online"; else echo "west offline"; fi
`,
    { mode: 0o755 },
  );
  const scope = (p: Page) => p.getByRole("button", { name: "Project scope", exact: true });
  const option = (p: Page) => p.getByRole("option", { name: "pear", exact: true });
  const order = (p: Page) => p.locator('[role="option"] .sb-scope-name').filter({ hasText: /^(apple|pear)$/ });
  const { page, quit } = await launch(home, env);
  await scope(page).click();
  await expect(order(page)).toHaveText(["apple", "pear"]);
  await option(page).hover();
  const pin = option(page).getByRole("button", { name: "Pin project", exact: true });
  await pin.click();
  await expect(page.getByText("Connect every machine for this project before changing its pin.")).toBeAttached();
  await expect(order(page)).toHaveText(["apple", "pear"]);
  writeFileSync(join(home, "ready"), "");
  await pin.click();
  await expect(order(page)).toHaveText(["pear", "apple"]);
  await page.keyboard.press("Escape");
  await quit();
  const next = await launch(home, env);
  await scope(next.page).click();
  await expect(order(next.page)).toHaveText(["pear", "apple"]);
  await option(next.page).hover();
  await option(next.page).getByRole("button", { name: "Unpin project" }).click();
  await expect(order(next.page)).toHaveText(["apple", "pear"]);
  await next.quit();
});
