// The sidebar's T3 Code gestures in the built app: settle, snooze, pin, rename, keys, discarding a draft, the new
// session menu without a thread (WIN-27) and the project scope. `sidebar.e2e.ts` keeps ADE's own: picking, archive,
// filters and the project menu.
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import type { Locator } from "@playwright/test";
import { expect, invoke, newHome, readIndex, seedIndex, type Launch } from "./app";
import { storedBlobs } from "./media-fixtures";
import { attentionTest as test, byAttention } from "./sidebar-helpers";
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

test("Mod+Z takes back a settle, an archive and an unpin for five seconds, then leaves the key alone (BAR-33)", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [
    session(home, "a", 4),
    session(home, "b", 3),
    session(home, "c", 2),
    session(home, "p", 1, { section: "pinned" }),
  ]);
  const app = await launch(home);
  const { page } = app;
  const row = (id: string) => page.locator(`[data-session="${id}"]`);
  const notice = page.locator(".sb-undo");
  const field = page.getByTestId("chat").getByRole("textbox", { name: "Message", exact: true });
  await expect(row("a")).toBeVisible();
  const record = (id: string) =>
    readIndex(home)
      .filter((each) => each.id === id)
      .at(-1);

  // Settled with the composer in focus and a text in it: the fresh notice has the key, and the text stays.
  await field.fill("kept words");
  await row("b").hover();
  await row("b").getByRole("button", { name: "Settle thread" }).click();
  await expect(notice).toContainText("Settled,");
  await field.focus();
  await page.keyboard.press("ControlOrMeta+z");
  await expect(row("b")).toHaveAttribute("data-section", "active");
  await expect(notice).toHaveCount(0);
  await expect(field).toHaveValue("kept words");
  expect((record("b")?.sidebar as Record<string, unknown> | undefined)?.settledAt ?? null).toBeNull();

  // Typed since the notice: the key is the text's own undo, and the thread stays settled.
  await row("b").hover();
  await row("b").getByRole("button", { name: "Settle thread" }).click();
  await expect(notice).toContainText("Settled,");
  await field.focus();
  await page.keyboard.press("End");
  await page.keyboard.type("!");
  await expect(field).toHaveValue("kept words!");
  await page.keyboard.press("ControlOrMeta+z");
  await expect(field).not.toHaveValue("kept words!");
  await expect(notice).toBeVisible();
  // Out of the field it undoes the thread again.
  await row("c").focus();
  await page.keyboard.press("ControlOrMeta+z");
  await expect(row("b")).toHaveAttribute("data-section", "active");

  await row("c").click({ button: "right" });
  await page.getByRole("menuitem", { name: "Archive", exact: true }).click();
  await expect(notice).toContainText("Archived,");
  await expect(row("c")).toHaveCount(0);
  await page.keyboard.press("ControlOrMeta+z");
  await expect(row("c")).toBeVisible();
  expect(record("c")?.archived ?? false).toBe(false);

  await row("p").getByRole("button", { name: "Unpin thread" }).click();
  await expect(row("p")).toHaveAttribute("data-section", "active");
  await expect(notice).toContainText("Unpinned,");
  await page.keyboard.press("ControlOrMeta+z");
  await expect(row("p")).toHaveAttribute("data-section", "pinned");

  // The notice lasts five seconds; after them the key does nothing to the list.
  await row("p").getByRole("button", { name: "Unpin thread" }).click();
  await expect(notice).toBeVisible();
  const shown = Date.now();
  await expect(notice).toHaveCount(0, { timeout: 8_000 });
  const lasted = Date.now() - shown;
  expect(lasted, `the notice stood ${lasted} ms`).toBeGreaterThan(4_000);
  expect(lasted, `the notice stood ${lasted} ms`).toBeLessThan(6_500);
  await row("c").focus();
  await page.keyboard.press("ControlOrMeta+z");
  await page.waitForTimeout(500);
  await expect(row("p")).toHaveAttribute("data-section", "active");

  // A device filed the thread again before the undo: the newer change stays, and the sidebar says so.
  await row("a").hover();
  await row("a").getByRole("button", { name: "Settle thread" }).click();
  await expect(notice).toContainText("Settled,");
  await invoke(page, "file_sessions", { ids: ["a"], section: "pinned", archived: false });
  await page.keyboard.press("ControlOrMeta+z");
  await expect(page.getByText("The session changed since. Nothing was undone.")).toBeVisible();
  await expect(row("a")).toHaveAttribute("data-section", "pinned");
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
  const home = newHome();
  const app = await launch(home);
  const { page } = app;
  const chat = page.getByTestId("chat");
  await page.getByRole("button", { name: "Start without a project" }).click();
  await chat.getByRole("textbox", { name: "Message", exact: true }).fill("a draft to throw away");
  await chat
    .locator('input[type="file"]')
    .setInputFiles({ name: "notes.md", mimeType: "text/markdown", buffer: Buffer.from("A draft attachment") });
  await expect(chat.locator('[data-slot="attachment"]')).toHaveAttribute("data-state", "done");
  const files = () => storedBlobs(home, ".md");
  await expect.poll(files).toHaveLength(1);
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

  const discardedAt = Date.now();
  await draft.hover();
  await draft.getByRole("button", { name: "Discard draft" }).click();
  await expect(draft).toHaveCount(0);
  expect(files()).toHaveLength(1);
  const listed = async () => ((await invoke(page, "sessions")) as { id: string }[]).map((each) => each.id);
  await expect.poll(listed, { timeout: 20_000 }).not.toContain(drafted);
  expect(Date.now() - discardedAt).toBeGreaterThanOrEqual(5000);
  await expect.poll(files).toHaveLength(0);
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

test("cards stand 55 px apart, each a title over what the thread waits for or its project (BAR-26, BAR-63)", async ({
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
      below: meta.textContent?.trim() ?? "",
      // Sort by attention is on, so ADE's row of switches (36 px) stands between the list and the footer.
      listToFooter: Math.round(footer.top - list.bottom),
      shelfToFooter: Math.round(footer.top - shelf.bottom),
      shelfInset: [Math.round(shelf.left - left), Math.round(left + scroller.clientWidth - shelf.right)],
    };
  });
  expect(geometry.pitch).toEqual([55, 55]);
  expect(geometry.card).toBe(50);
  expect(geometry.title).toEqual([6, "14px", "20px"]);
  expect(geometry.meta).toEqual([28, 16]);
  expect(geometry.below).not.toBe("");
  expect(geometry.listToFooter).toBe(36);
  expect(geometry.shelfToFooter).toBe(44);
  expect(geometry.shelfInset).toEqual([10, 10]);
  await app.quit();
});

test("BAR-44 Left folds and Right expands children without moving focus or toggling twice", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, "root", 3), session(home, "child", 2, { parent: "root" }), session(home, "last", 1)]);
  const app = await launch(home);
  const parent = app.page.locator('[data-session="root"]');
  const child = app.page.locator('[data-session="child"]');
  await expect(child).toBeVisible();
  await parent.focus();
  for (const key of ["ArrowLeft", "ArrowRight"]) {
    await parent.press(key);
    await expect(child).toHaveCount(key === "ArrowLeft" ? 0 : 1);
    await expect(parent).toBeFocused();
    await parent.press(key);
    await parent.press("ArrowDown");
    await expect(
      app.page.locator(key === "ArrowLeft" ? '[data-session="last"]' : '[data-session="child"]'),
    ).toBeFocused();
    await app.page.keyboard.press("ArrowUp");
    await expect(parent).toBeFocused();
  }
  await app.quit();
});

test("BAR-20 sending a draft moves its only row below the other drafts", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [
    session(home, "sent", 5),
    ...["one", "two"].map((id, i) =>
      session(home, id, 3 - i, {
        title: "",
        draft: "Send draft " + id,
        command: [process.env.ADE_APP!, "--fake-agent"],
      }),
    ),
  ]);
  const app = await launch(home);
  const { page } = app;
  const rows = page.locator("[data-session]");
  const order = () => rows.evaluateAll((list) => list.map((node) => node.getAttribute("data-session")));
  const drafts = page.getByTestId("sidebar-draft-row");
  await expect(drafts).toHaveCount(2);
  expect((await order()).at(-1)).toBe("sent");
  await drafts.filter({ hasText: "Send draft one" }).click();
  const field = page.getByRole("textbox", { name: "Message", exact: true });
  await expect(field).toHaveValue("Send draft one");
  await field.press("Enter");
  await expect(page.locator('[data-row="user"]')).toContainText("Send draft one");
  await expect(drafts).toHaveCount(1);
  await expect(drafts).toHaveAttribute("data-session", "two");
  await expect(page.locator('[data-session="one"]')).toHaveCount(1);
  expect((await order())[0]).toBe("two");
  await app.quit();
});

test("BAR-27: pull request cards follow device style and both shelves keep their expansion", async ({ launch }) => {
  const home = newHome(),
    now = Date.now();
  seedIndex(home, [
    session(home, "focus", now),
    session(home, "watched", now - 1, { wake: { number: 44, branch: "topic", waiting: "checks", label: "repo#44" } }),
    session(home, "filed", now - 2, { section: "settled" }),
    session(home, "later", now - 3, {
      section: "snoozed",
      sidebar: { snoozedUntil: new Date(now + 3600000).toISOString() },
    }),
  ]);
  const { page, quit } = await launch(home);
  try {
    const row = page.locator('[data-session="watched"]'),
      card = row.getByTestId("sidebar-pr-card");
    await unfold(page.getByTestId("sidebar-working-shelf-toggle"));
    await expect(row).toBeVisible();
    await expect(card).toHaveCount(0);
    const shelves = ["settled", "snoozed"].map((name) => page.getByTestId("sidebar-" + name + "-shelf-toggle"));
    for (const shelf of shelves) await unfold(shelf);
    const style = async (value: boolean) => {
      await invoke(page, "sidebar_views_set_pref", { key: "pullRequestCards", value });
      await page.reload();
      await byAttention(page);
      await expect(row).toBeVisible();
    };
    await style(true);
    for (const shelf of shelves) await expect(shelf).toHaveAttribute("aria-expanded", "true");
    for (const part of ["repo#44", "topic", "checks"]) await expect(card).toContainText(part);
    for (const shelf of shelves) await shelf.click();
    await style(false);
    for (const shelf of shelves) await expect(shelf).toHaveAttribute("aria-expanded", "false");
    await expect(card).toHaveCount(0);
    await page.locator(".sidebar-tools").hover();
    await page.getByRole("button", { name: "Group by project", exact: true }).click();
    await expect(row).toBeVisible();
  } finally {
    await quit();
  }
});
