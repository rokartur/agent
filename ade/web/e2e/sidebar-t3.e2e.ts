// The sidebar's T3 Code gestures in the built app: settle, snooze, pin, rename, keys, discarding a draft, the new
// session menu without a thread (WIN-27) and the project scope. `sidebar.e2e.ts` keeps ADE's own: picking, archive,
// filters and the project menu.
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import type { Locator } from "@playwright/test";
import { expect, invoke, newHome, readIndex, seedIndex, test, type Launch } from "./app";
import { paintedTheme } from "./theme";

const session = (cwd: string, id: string, updated: number, more: Record<string, unknown> = {}) => ({
  id,
  title: id.toUpperCase(),
  cwd,
  updated,
  command: [],
  ...more,
});

/** Three idle threads in one folder, `a` the newest and open. */
async function threeThreads(launch: Launch) {
  const home = newHome();
  seedIndex(home, [session(home, "a", 3), session(home, "b", 2), session(home, "c", 1)]);
  const app = await launch(home);
  const row = (id: string) => app.page.locator(`[data-session="${id}"]`);
  await expect(row("a")).toBeVisible();
  return { app, home, row };
}

/** Opens a shelf that starts folded, so its rows show. */
async function unfold(shelf: Locator) {
  await expect(shelf).toBeVisible();
  if ((await shelf.getAttribute("aria-expanded")) === "false") await shelf.click();
}

test("Settle files a thread under the Settled shelf and Undo brings it back (BAR-30, BAR-33)", async ({ launch }) => {
  const { app, row } = await threeThreads(launch);
  await row("b").hover();
  await row("b").getByRole("button", { name: "Settle thread" }).click();
  const shelf = app.page.getByTestId("sidebar-settled-shelf-toggle");
  await expect(shelf).toContainText("1");
  await unfold(shelf);
  await expect(row("b")).toHaveAttribute("data-section", "settled");
  await app.page.getByRole("status").getByRole("button", { name: "Undo" }).click();
  await expect(row("b")).toHaveAttribute("data-section", "active");
  await app.quit();
});

test("the clock snoozes a thread into the Snoozed shelf and Wake returns it (BAR-37, BAR-39)", async ({ launch }) => {
  const { app, row } = await threeThreads(launch);
  await row("b").hover();
  await row("b").getByRole("button", { name: "Snooze thread" }).click();
  const menu = app.page.getByRole("menu");
  await expect(menu).toBeVisible();
  await menu.getByRole("menuitem").first().click();
  await unfold(app.page.getByTestId("sidebar-snoozed-shelf-toggle"));
  await expect(row("b")).toHaveAttribute("data-section", "snoozed");
  await row("b").hover();
  await row("b").getByRole("button", { name: "Wake thread now" }).click();
  await expect(row("b")).toHaveAttribute("data-section", "active");
  await app.quit();
});

test("Pin from the context menu lifts a thread to the top and its pin unpins it (BAR-23)", async ({ launch }) => {
  const { app, row } = await threeThreads(launch);
  await row("c").click({ button: "right" });
  await app.page.getByRole("menuitem", { name: "Pin", exact: true }).click();
  await expect(row("c")).toHaveAttribute("data-section", "pinned");
  await expect(app.page.locator("[data-session]").first()).toHaveAttribute("data-session", "c");
  await row("c").getByRole("button", { name: "Unpin thread" }).click();
  await expect(row("c")).toHaveAttribute("data-section", "active");
  // A plain click opens the thread and no menu.
  await row("c").click();
  await expect(app.page.getByRole("menu")).toHaveCount(0);
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "c");
  await app.quit();
});

test("a double click renames a thread in place, and Escape keeps the old title (BAR-45)", async ({ launch }) => {
  const { app, home, row } = await threeThreads(launch);
  await row("b").locator(".sb-title").dblclick();
  const field = row("b").getByRole("textbox", { name: "Thread title" });
  await field.fill("Throwaway");
  await field.press("Escape");
  await expect(row("b")).toContainText("B");
  await row("b").locator(".sb-title").dblclick();
  await row("b").getByRole("textbox", { name: "Thread title" }).fill("Renamed");
  await row("b").getByRole("textbox", { name: "Thread title" }).press("Enter");
  await expect(row("b")).toContainText("Renamed");
  await expect
    .poll(() =>
      readIndex(home)
        .filter((record) => record.id === "b")
        .at(-1),
    )
    .toMatchObject({ title: "Renamed" });
  await app.quit();
});

test("the arrow keys walk the rows and Enter opens one (BAR-44)", async ({ launch }) => {
  const { app, row } = await threeThreads(launch);
  await row("a").focus();
  await app.page.keyboard.press("ArrowDown");
  await expect(row("b")).toBeFocused();
  await app.page.keyboard.press("ArrowDown");
  await expect(row("c")).toBeFocused();
  await app.page.keyboard.press("ArrowUp");
  await expect(row("b")).toBeFocused();
  await app.page.keyboard.press("Enter");
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "b");
  await app.quit();
});

test("a discarded draft waits out its Undo, then its session is deleted (BAR-20, BAR-22)", async ({ launch }) => {
  const app = await launch(newHome());
  const { page } = app;
  const chat = page.getByTestId("chat");
  await page.getByRole("button", { name: "Start without a project" }).click();
  await chat.getByRole("textbox", { name: "Message", exact: true }).fill("a draft to throw away");
  const drafted = (await chat.getAttribute("data-thread"))!;
  await page.getByRole("button", { name: "New thread", exact: true }).click();
  await expect(chat).not.toHaveAttribute("data-thread", drafted);
  const draft = page.getByTestId("sidebar-draft-row");
  await expect(draft).toHaveAttribute("data-session", drafted);
  await expect(draft).toContainText("a draft to throw away");

  await draft.hover();
  await draft.getByRole("button", { name: "Discard draft" }).click();
  await expect(draft).toHaveCount(0);
  await page.getByRole("status").getByRole("button", { name: "Undo" }).click();
  await expect(draft).toHaveAttribute("data-session", drafted);

  await draft.hover();
  await draft.getByRole("button", { name: "Discard draft" }).click();
  await expect(draft).toHaveCount(0);
  const listed = async () => ((await invoke(page, "sessions")) as { id: string }[]).map((each) => each.id);
  await expect.poll(listed, { timeout: 20_000 }).not.toContain(drafted);
  await app.quit();
});

test("New thread with no thread open asks for the project; Escape starts nothing (WIN-27)", async ({ launch }) => {
  const home = newHome();
  const repo = join(home, "repo");
  mkdirSync(repo);
  seedIndex(home, [{ kind: "project", path: repo }]);
  const app = await launch(home);
  const { page } = app;
  const sessions = () => readIndex(home).filter((record) => record.kind === undefined);
  const create = page
    .getByRole("complementary", { name: "Sessions" })
    .getByRole("button", { name: "New thread", exact: true });
  await expect(create).toBeEnabled();
  await create.click();
  const menu = page.getByRole("dialog", { name: "New session in…" });
  await expect(menu).toBeVisible();
  await expect(menu.getByRole("option", { name: /No project/ })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(menu).toBeHidden();
  expect(sessions()).toEqual([]);

  await create.click();
  await menu.getByRole("option").filter({ hasText: repo }).click();
  await expect(menu).toBeHidden();
  await expect.poll(() => sessions().at(-1)?.cwd).toBe(repo);
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", sessions().at(-1)!.id as string);
  await app.quit();
});

test("the project scope lists one project's threads until All projects (BAR-04)", async ({ launch }) => {
  const home = newHome();
  const one = join(home, "one");
  const two = join(home, "two");
  mkdirSync(one);
  mkdirSync(two);
  seedIndex(home, [session(one, "a", 2), session(two, "b", 1)]);
  const app = await launch(home);
  const { page } = app;
  const row = (id: string) => page.locator(`[data-session="${id}"]`);
  await expect(row("b")).toBeVisible();
  await page.getByRole("button", { name: "Project scope", exact: true }).click();
  const scope = page.getByRole("dialog", { name: "Projects" });
  await scope.getByRole("option", { name: "one", exact: true }).click();
  await expect(row("b")).toHaveCount(0);
  await expect(row("a")).toBeVisible();
  const trigger = page.getByRole("button", { name: "Project scope: one" });
  await expect(trigger).toBeVisible();
  await trigger.click();
  await scope.getByRole("option", { name: "All projects", exact: true }).click();
  await expect(row("b")).toBeVisible();
  await app.quit();
});

test("with a draft, an open thread and a fresh one the list keeps its height and stops moving (nav14)", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [session(home, "a", 2), session(home, "s", 1, { section: "settled" })]);
  const app = await launch(home);
  const { page } = app;
  const chat = page.getByTestId("chat");
  const create = page.getByRole("button", { name: "New thread", exact: true });
  await expect(chat).toHaveAttribute("data-thread", "a");
  // An untitled thread with an unsent prompt becomes the draft above the list.
  await create.click();
  await expect(chat).not.toHaveAttribute("data-thread", "a");
  await chat.getByRole("textbox", { name: "Message", exact: true }).fill("a draft above the list");
  // A fresh conversation opens beside it, as /clear starts one. The draft's text is BAR-20's check, below.
  await create.click();
  await expect(page.getByTestId("sidebar-draft-row")).toHaveAttribute("data-section", "drafts");
  // Reduced motion leaves a 0.01 ms transition on every property: the list's geometry must not take one.
  await paintedTheme(page, "light");
  const geometry = () =>
    page.evaluate(() => {
      const list = document.querySelector<HTMLElement>(".sb-list")!;
      const inner = list.querySelector<HTMLElement>(".sb-list-inner")!;
      const shelf = list.querySelector<HTMLElement>('[data-item-key="shelf:settled"]')!;
      const top = list.getBoundingClientRect().top;
      return {
        viewport: list.clientHeight,
        // The bots' heading scrolls with the list, over it.
        height: Math.round(inner.getBoundingClientRect().bottom - top),
        shelf: Math.round(shelf.getBoundingClientRect().bottom - top),
      };
    });
  const first = await geometry();
  // Short content: the spacer gives the rest of the viewport, and the Settled shelf sits at its bottom.
  expect(first.height).toBe(first.viewport);
  expect(first.shelf).toBeLessThanOrEqual(first.viewport);
  expect(first.shelf).toBeGreaterThan(first.viewport - 48);
  await page.waitForTimeout(1500);
  expect(await geometry()).toEqual(first);
  await paintedTheme(page, "dark");
  expect(await geometry()).toEqual(first);
  await app.quit();
});

test("a card stands where T3 Code's does: 83 px apart, the title 4 px under the top line, this machine below (BAR-26, BAR-63)", async ({
  launch,
}) => {
  const { app } = await threeThreads(launch);
  const { page } = app;
  await paintedTheme(page, "light");
  const geometry = await page.evaluate(() => {
    const box = (element: Element | null) => element!.getBoundingClientRect();
    const cards = [...document.querySelectorAll('[data-testid="sidebar-row-card"]')];
    const card = cards[0]!;
    const top = box(card).top;
    const title = card.querySelector(".sb-title")!;
    const meta = card.querySelector(".sb-meta")!;
    const scroller = document.querySelector(".sb-list")!;
    const list = box(scroller);
    // A stable scrollbar gutter occupies layout space on Linux. Measure from the scrollport, as on macOS
    // with overlay scrollbars, and check both sides against the same 10 px inset.
    const left = list.left + scroller.clientLeft;
    const footer = box(document.querySelector(".sidebar-tools"));
    const shelf = box(document.querySelector('[data-testid="sidebar-settled-shelf-toggle"]'));
    return {
      pitch: cards.slice(1).map((next, index) => Math.round(box(next).top - box(cards[index]!).top)),
      card: Math.round(box(card).height),
      title: [Math.round(box(title).top - top), getComputedStyle(title).fontSize, getComputedStyle(title).lineHeight],
      meta: [Math.round(box(meta).top - top), Math.round(box(meta).height)],
      machine: card.querySelector(".sb-environment")?.textContent?.trim() ?? "",
      // ADE's own switches take no room: the list reaches the footer and Settled sits 8 px above it, 2 px inside.
      listToFooter: Math.round(footer.top - list.bottom),
      shelfToFooter: Math.round(footer.top - shelf.bottom),
      shelfInset: [Math.round(shelf.left - left), Math.round(left + scroller.clientWidth - shelf.right)],
    };
  });
  expect(geometry.pitch).toEqual([83, 83]);
  expect(geometry.card).toBe(78);
  expect(geometry.title).toEqual([32, "14px", "20px"]);
  expect(geometry.meta).toEqual([54, 16]);
  expect(geometry.machine).not.toBe("");
  expect(geometry.listToFooter).toBe(0);
  expect(geometry.shelfToFooter).toBe(8);
  expect(geometry.shelfInset).toEqual([10, 10]);
  await app.quit();
});
