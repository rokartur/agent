import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, invoke, newHome, seedIndex, seedSession } from "./app";
import {
  attentionTest as test,
  dragRow,
  lastRecord,
  listed,
  rowMenu,
  seedPrefs,
  seedSettings,
  session,
  sidebarOf,
  threeThreads,
  unfold,
} from "./sidebar-helpers";

const sidebar = (page: Page) => page.getByRole("complementary", { name: "Sessions" });
const row = (page: Page, id: string) => page.locator(`[data-session="${id}"]`);

test("BAR-01 the title bar's history works with the sidebar hidden and shown", async ({ launch }) => {
  const { app, row } = await threeThreads(launch);
  const { page } = app;
  const chat = page.getByTestId("chat");
  await row("b").click();
  await expect(chat).toHaveAttribute("data-thread", "b");
  await page.keyboard.press("ControlOrMeta+b");
  await expect(sidebar(page)).toBeHidden();
  const bar = page.locator(".window-titlebar");
  await bar.getByRole("button", { name: "Go back" }).click();
  await expect(chat).toHaveAttribute("data-thread", "a");
  await bar.getByRole("button", { name: "Go forward" }).click();
  await expect(chat).toHaveAttribute("data-thread", "b");
  await page.keyboard.press("ControlOrMeta+b");
  await expect(sidebar(page)).toBeVisible();
  await bar.getByRole("button", { name: "Go back" }).click();
  await expect(chat).toHaveAttribute("data-thread", "a");
  await app.quit();
});

test("BAR-02 drag to collapse, restore by click or drag and end the gesture outside the window", async ({ launch }) => {
  const { app } = await threeThreads(launch);
  const { page } = app;
  const rail = page.getByRole("button", { name: "Resize Sidebar" });
  const restore = page.getByRole("button", { name: "Restore sidebar" });
  const width = () => sidebar(page).evaluate((node) => node.clientWidth);
  await rail.hover();
  await page.mouse.down();
  await page.mouse.move(20, 320, { steps: 6 });
  await expect(sidebar(page)).toBeHidden();
  await page.mouse.up();
  await page.mouse.move(2, 320);
  await expect(restore).toBeVisible();
  await expect
    .poll(() => restore.evaluate((node) => getComputedStyle(node, "::before").backgroundColor))
    .not.toBe("rgba(0, 0, 0, 0)");
  await restore.click();
  await expect.poll(width).toBe(256);
  await page.keyboard.press("ControlOrMeta+b");
  await restore.hover();
  await page.mouse.down();
  await page.mouse.move(334, 300, { steps: 6 });
  await page.mouse.up();
  await expect.poll(width).toBe(330);
  await rail.hover();
  await page.mouse.down();
  await page.mouse.move(-30, 300);
  await page.mouse.up();
  await page.mouse.move(410, 290);
  await expect(sidebar(page)).toBeHidden();
  await restore.click();
  await page.mouse.move(430, 300);
  await expect.poll(width).toBe(330);
  await rail.hover();
  await page.mouse.down();
  await page.mouse.move(380, 320);
  await page.evaluate(() => window.dispatchEvent(new Event("blur")));
  await page.mouse.move(425, 340);
  await page.mouse.up();
  await expect.poll(width).toBe(330);
  await app.quit();
});

test("BAR-36 Never only exempts the selected thread and survives restart", async ({ launch }) => {
  const { app, home } = await threeThreads(launch);
  const open = async (page: Page) => {
    await page.getByRole("button", { name: /^Thread actions for / }).click();
    await page.getByRole("menuitem", { name: "Auto-settle behavior" }).hover();
    return page.getByText("Never", { exact: true });
  };
  await (await open(app.page)).click();
  await expect.poll(() => sidebarOf(home, "a").autoSettle).toBe("never");
  expect(sidebarOf(home, "b").autoSettle).toBeUndefined();
  await app.quit();
  const next = await launch(home);
  await expect(await open(next.page)).toBeVisible();
  await next.page.getByText("Follow settings", { exact: true }).click();
  await expect.poll(() => sidebarOf(home, "a").autoSettle).toBeUndefined();
  await next.quit();
});

async function folders(page: Page, turn: "on" | "off") {
  await page.keyboard.press("ControlOrMeta+k");
  const palette = page.getByRole("dialog", { name: "Command palette" });
  await palette.getByPlaceholder("Run a command...").fill("boring sidebar");
  await palette.getByRole("option", { name: `Turn ${turn} boring sidebar` }).click();
  await expect(palette).toHaveCount(0);
}

test("BAR-55 BAR-56 project folders respect pins, shelves and long titles across palette and Labs changes", async ({
  launch,
}) => {
  const home = newHome();
  const one = join(home, "one"),
    two = join(home, "two");
  mkdirSync(one);
  mkdirSync(two);
  seedSettings(home, { pinned_projects: [two] });
  seedIndex(home, [
    { kind: "project", path: one },
    { kind: "project", path: two },
    session(one, "a", 7),
    session(two, "long", 3, { title: "LongTitle".repeat(26) }),
    session(two, "next", 2),
    session(one, "p", 4, { section: "pinned" }),
    session(two, "z", 1, { section: "snoozed" }),
    session(one, "s", 1, { section: "settled" }),
  ]);
  const app = await launch(home);
  const { page } = app;
  await expect(row(page, "p")).toHaveAttribute("data-section", "pinned");
  for (const shelf of ["snoozed", "settled"]) await unfold(page.getByTestId(`sidebar-${shelf}-shelf-toggle`));
  await folders(page, "on");
  const names = page.locator(".sb-folder-name");
  await expect(names).toHaveText(["two", "one"]);
  const folder = page.locator(".sb-folder-toggle").first();
  await folder.click();
  await expect(row(page, "long")).toHaveCount(0);
  await folder.click();
  await expect(row(page, "long")).toHaveClass(/sb-row-one/);
  await expect.poll(() => listed(page)).toEqual(["p", "long", "next", "a", "z", "s"]);
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("region", { name: "Settings", exact: true });
  await settings.locator('[data-settings-section="/settings/labs"]').click();
  await settings.getByRole("button", { name: "I understand" }).click();
  await expect(settings.getByRole("switch", { name: "Boring sidebar (group by project)" })).toBeChecked();
  await settings.getByRole("switch", { name: "Two-line folder rows" }).click();
  await page.keyboard.press("Escape");
  await expect(settings).toHaveCount(0);
  const long = row(page, "long");
  await expect(long).toHaveClass(/sb-row-two/);
  await expect
    .poll(() =>
      long.locator(".sb-title").evaluate((node) => node.clientHeight / parseFloat(getComputedStyle(node).lineHeight)),
    )
    .toBe(2);
  await expect
    .poll(
      async () =>
        (await row(page, "next").boundingBox())!.y -
        (await long.evaluate((node) => node.getBoundingClientRect().bottom)),
    )
    .toBeGreaterThanOrEqual(0);
  await folders(page, "off");
  await expect(names).toHaveCount(0);
  for (const [id, section] of [
    ["p", "pinned"],
    ["z", "snoozed"],
    ["s", "settled"],
    ["long", "active"],
  ] as const)
    await expect(row(page, id)).toHaveAttribute("data-section", section);
  await app.quit();
});

test("BAR-40 confirmation, cancellation and five seconds of Undo keep archived sessions out of search", async ({
  launch,
}) => {
  const { app, row } = await threeThreads(launch, { confirmThreadArchive: true });
  const { page } = app;
  const request = async () => {
    await row("b").click({ button: "right" });
    await page.getByRole("menuitem", { name: "Archive", exact: true }).click();
  };
  await request();
  const dialog = page.getByRole("alertdialog", { name: /Archive thread/ });
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(row("b")).toBeVisible();
  await request();
  const archive = dialog.getByRole("button", { name: "Archive", exact: true });
  await archive.click();
  await expect(row("b")).toHaveCount(0);
  const undo = page.getByRole("status").getByRole("button", { name: "Undo" });
  await undo.click();
  await expect(row("b")).toBeVisible();
  await request();
  const start = Date.now();
  await archive.click();
  await expect(undo).toBeVisible();
  await page.getByRole("searchbox", { name: "Search threads" }).fill("B");
  await expect(row("b")).toHaveCount(0);
  await expect(undo).toHaveCount(0, { timeout: 8500 });
  expect(Date.now() - start).toBeGreaterThanOrEqual(5000);
  await expect(row("b")).toHaveCount(0);
  await app.quit();
});

test("BAR-03 the shell receives Ctrl+B while Cmd+B still hides the sidebar on macOS", async ({ launch }) => {
  test.skip(process.platform === "win32", "The terminal byte check uses POSIX stty and dd.");
  const home = newHome();
  seedIndex(home, [session(home, "terminal", 1)]);
  const app = await launch(home, { SHELL: "/bin/sh" }, { inheritEnv: false });
  const { page } = app;
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "terminal");
  await page.getByRole("button", { name: "New terminal" }).click();
  await page.locator("[data-terminal] .xterm").click();
  await page.keyboard.type("stty raw -echo; touch prefix-ready; dd bs=1 count=1 of=prefix 2>/dev/null; stty sane\n");
  await expect.poll(() => existsSync(join(home, "prefix-ready"))).toBe(true);
  await page.keyboard.press("Control+b");
  const prefix = join(home, "prefix");
  await expect.poll(() => (existsSync(prefix) ? [...readFileSync(prefix)] : [])).toEqual([2]);
  await expect(sidebar(page)).toBeVisible();
  if (process.platform === "darwin") {
    await page.keyboard.press("Meta+b");
    await expect(sidebar(page)).toBeHidden();
  }
  await app.quit();
});

test("BAR-36 only the idle thread following settings settles automatically", async ({ launch }) => {
  const home = newHome();
  seedPrefs(home, { sidebarAutoSettleAfterDays: 1, sidebarAutoSettleSince: 1 });
  seedIndex(home, [
    session(home, "a", Date.now()),
    session(home, "b", 2, { sidebar: { autoSettle: "never" } }),
    session(home, "c", 2),
  ]);
  const app = await launch(home);
  await expect.poll(() => sidebarOf(home, "c").autoSettled).toBe(true);
  await expect(row(app.page, "b")).toHaveAttribute("data-section", "active");
  expect(sidebarOf(home, "b").autoSettle).toBe("never");
  await app.quit();
});

test("BAR-09 hidden projects keep their sessions and accept a new one from the palette", async ({ launch }) => {
  const home = newHome();
  const one = join(home, "one"),
    two = join(home, "two");
  mkdirSync(one);
  mkdirSync(two);
  seedPrefs(home, { boringSidebarEnabled: true });
  seedIndex(home, [
    { kind: "project", path: one },
    { kind: "project", path: two },
    session(one, "a", 2),
    session(two, "b", 1),
  ]);
  const app = await launch(home);
  const { page } = app;
  const folder = page.getByRole("button", { name: /^two project\b/ });
  await expect(row(page, "b")).toBeVisible();
  await folder.click({ button: "right" });
  await page.getByRole("menuitem", { name: "Hide project", exact: true }).click();
  await expect(row(page, "b")).toHaveCount(0);
  expect(lastRecord(home, "b")?.cwd).toBe(two);
  await page.locator(".sidebar-tools").hover();
  await page.getByRole("button", { name: "Show hidden projects" }).click();
  const hidden = page.getByTestId("sidebar-hidden-shelf-toggle");
  if (await hidden.count()) await unfold(hidden);
  await expect(row(page, "b")).toBeVisible();
  await page.getByRole("button", { name: "Hide hidden projects" }).click();
  await expect(row(page, "b")).toHaveCount(0);
  await page.keyboard.press("ControlOrMeta+k");
  const palette = page.getByRole("dialog", { name: "Command palette" });
  await palette.getByPlaceholder("Run a command...").fill("New session");
  await palette.getByRole("option", { name: /^New session(?:$|\s+(?:⌘|Ctrl))/ }).click();
  const menu = page.getByRole("dialog", { name: "New session in…" });
  await menu.getByRole("option").filter({ hasText: two }).click();
  const chat = page.getByTestId("chat");
  await expect(chat).toHaveAttribute("data-thread", /^(?!a$|b$).+/);
  const id = (await chat.getAttribute("data-thread"))!;
  expect(lastRecord(home, id)?.cwd).toBe(two);
  expect(lastRecord(home, "b")?.cwd).toBe(two);
  await app.quit();
});

test("BAR-66 tag filters only affect the list, not the jumper or search", async ({ launch }) => {
  const home = newHome();
  seedPrefs(home, { hideTaggedThreads: true, hiddenThreadTags: ["bot"] });
  seedIndex(home, [
    session(home, "a", 3),
    session(home, "b", 2, { title: "Invisible maple", sidebar: { tags: ["bot", "later"] } }),
    session(home, "c", 1, { title: "Visible cedar", sidebar: { tags: ["later"] } }),
  ]);
  seedSession(home, "b", [{ seq: 1, at: 1, event: { type: "user", text: "Look for golden leaves", attachments: [] } }]);
  const app = await launch(home);
  const { page } = app;
  await expect.poll(() => listed(page)).toEqual(["a", "c"]);
  const search = page.getByRole("searchbox", { name: "Search threads" });
  await search.fill("maple");
  await expect(row(page, "b")).toBeVisible();
  await search.fill("");
  await expect(row(page, "b")).toHaveCount(0);
  await page.keyboard.press("ControlOrMeta+k");
  await page.keyboard.type("Jump to session");
  await page.keyboard.press("Enter");
  await page.getByPlaceholder("Jump to a session...").fill("maple");
  await expect(page.getByRole("option", { name: /Invisible maple/ })).toBeVisible();
  await page.keyboard.press("Escape");
  await page.keyboard.press("ControlOrMeta+Alt+f");
  await page.getByPlaceholder("Search the sessions...").fill("golden leaves");
  await page.getByRole("option", { name: /Invisible maple/ }).click();
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "b");
  await expect(page.getByTestId("chat")).toContainText("golden leaves");
  await app.quit();
  seedPrefs(home, { hideTaggedThreads: true, hiddenThreadTags: [] });
  const next = await launch(home);
  await expect.poll(() => listed(next.page)).toEqual(["a"]);
  await next.quit();
});

test("BAR-64 dropping files opens the target draft and skips archived rows", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [
    session(home, "a", 3),
    session(home, "b", 2, { draft: "existing text" }),
    session(home, "c", 1, { archived: true }),
  ]);
  const app = await launch(home);
  const { page } = app;
  const chat = page.getByTestId("chat");
  await expect(chat).toHaveAttribute("data-thread", "a");
  const drop = (id: string) =>
    row(page, id).evaluate((target) => {
      const data = new DataTransfer();
      for (const name of ["first.txt", "second.md"]) data.items.add(new File([name], name, { type: "text/plain" }));
      for (const type of ["dragenter", "dragover", "drop"])
        target.dispatchEvent(new DragEvent(type, { bubbles: true, cancelable: true, dataTransfer: data }));
    });
  await page.locator(".sidebar-tools").hover();
  await page.getByRole("button", { name: "Show archived", exact: true }).click();
  await expect(row(page, "c")).toBeVisible();
  await drop("c");
  await drop("b");
  await expect(chat).toHaveAttribute("data-thread", "b");
  await expect(chat.getByRole("textbox", { name: "Message", exact: true })).toHaveValue("existing text");
  await expect(chat.locator('[data-slot="attachment"][data-state="done"]')).toHaveCount(2);
  const files = lastRecord(home, "b")?.draft_attachments as string[];
  expect(files.map((path) => readFileSync(path, "utf8"))).toEqual(["first.txt", "second.md"]);
  await expect(invoke(page, "sidebar_views_attach", { id: "c", paths: files })).rejects.toThrow(
    /archived and read-only/,
  );
  expect(lastRecord(home, "c")?.draft_attachments ?? []).toEqual([]);
  await app.quit();
});

test("BAR-48 the row, title, command palette and thread.toggleRead switch the same completed turn", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [session(home, "a", 2), session(home, "b", 1)]);
  seedSession(home, "a", [
    { seq: 1, at: 1, event: { type: "user", text: "A question", attachments: [] } },
    { seq: 2, at: 2, event: { type: "turn_start" } },
    { seq: 3, at: 3, event: { type: "agent_text", text: "A reply" } },
    { seq: 4, at: 4, event: { type: "turn_end", stop_reason: "end_turn" } },
  ]);
  writeFileSync(
    join(home, ".agents", "app", "keybindings.json"),
    JSON.stringify({ "thread.toggleRead": "secondary-shift-u" }),
  );
  const app = await launch(home);
  const { page } = app;
  const unread = () => lastRecord(home, "a")?.unread ?? false;
  // A menu opens with what the page knows, which comes after the record.
  const shown = row(page, "a").locator('[data-status="done"]');
  await expect(page.getByTestId("chat")).toContainText("A reply");
  await rowMenu(page, "a", "Mark unread");
  await expect.poll(unread).toBe(true);
  await expect(shown).toBeVisible();
  const header = page.getByRole("button", { name: /^Thread actions for / });
  await header.click();
  await page.getByRole("menuitem", { name: "Mark read", exact: true }).click();
  await expect.poll(unread).toBe(false);
  await page.keyboard.press("ControlOrMeta+Shift+u");
  await expect.poll(unread).toBe(true);
  await page.keyboard.press("ControlOrMeta+Shift+u");
  await expect.poll(unread).toBe(false);
  await page.keyboard.press("ControlOrMeta+k");
  await page.getByPlaceholder("Run a command...").fill("Mark thread read or unread");
  await page.getByRole("option", { name: /Mark thread read or unread/ }).click();
  await expect.poll(unread).toBe(true);
  await expect(shown).toBeVisible();
  await rowMenu(page, "a", "Mark read");
  await expect.poll(unread).toBe(false);
  await app.quit();
});

test("BAR-48 the latest turn decides, including a quiet schedule, interruption and a scheduled reply", async ({
  launch,
}) => {
  const home = newHome();
  const ids = ["cancelled", "interrupted", "quiet", "answered", "unfinished", "empty"];
  seedIndex(
    home,
    ids.map((id, i) => session(home, id, ids.length - i)),
  );
  writeFileSync(
    join(home, ".agents", "app", "keybindings.json"),
    JSON.stringify({ "thread.toggleRead": "secondary-shift-u" }),
  );
  for (const id of ids.slice(0, -1)) {
    const schedule = ["quiet", "answered"].includes(id);
    const events = [
      { type: "turn_start" },
      { type: "agent_text", text: "An earlier reply" },
      { type: "turn_end", stop_reason: "end_turn" },
      ...(schedule ? [{ type: "woke", kind: "schedule", text: "daily", context: false }] : []),
      { type: "user", text: "Run again", attachments: [] },
      { type: "turn_start" },
      { type: "agent_text", text: id === "quiet" ? "  " : "A later reply" },
      ...(id === "unfinished" ? [] : [{ type: "turn_end", stop_reason: schedule ? "end_turn" : id }]),
    ];
    seedSession(
      home,
      id,
      events.map((event, i) => ({ event, seq: i + 1, at: i + 1 })),
    );
  }
  const app = await launch(home);
  const { page } = app;
  const mark = page.getByRole("menuitem", { name: "Mark unread", exact: true });
  for (const id of ids) {
    await row(page, id).click({ button: "right" });
    await expect(page.getByRole("menuitem", { name: "Rename…", exact: true })).toBeVisible();
    if (id === "answered") await expect(mark).toBeVisible();
    else {
      await expect(mark).toHaveCount(0);
      expect(await invoke(page, "can_mark_unread", { id })).toBe(false);
    }
    await page.keyboard.press("Escape");
  }
  await page.getByRole("button", { name: /^Thread actions for / }).click();
  await expect(page.getByRole("menuitem", { name: "Find in thread" })).toBeVisible();
  await expect(mark).toHaveCount(0);
  await page.keyboard.press("Escape");
  await page.keyboard.press("ControlOrMeta+Shift+u");
  await page.keyboard.press("ControlOrMeta+k");
  await page.getByPlaceholder("Run a command...").fill("Mark thread read or unread");
  await expect(page.getByRole("option", { name: /Mark thread read or unread/ })).toContainText(
    "This session has no messages to mark unread.",
  );
  await page.keyboard.press("Escape");
  await invoke(page, "set_unread", { ids, unread: true });
  expect(ids.filter((id) => lastRecord(home, id)?.unread)).toEqual(["answered"]);
  await app.quit();
});

test("CHAT-64 BAR-41 archived sessions reject changes until restored from Settings", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [
    session(home, "active", 2),
    session(home, "saved", 1, { archived: true, draft: "keep this", command: [process.env.ADE_APP!, "--fake-agent"] }),
  ]);
  seedSession(home, "saved", [{ seq: 1, at: 1, event: { type: "user", text: "Archived prompt", attachments: [] } }]);
  const app = await launch(home);
  const { page } = app;
  const id = "saved";
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "active");
  await expect(invoke(page, "save_draft", { id, draft: "replace" })).rejects.toThrow(/archived and read-only/);
  await expect(invoke(page, "send_prompt", { id, text: "do not send", attachments: [] })).rejects.toThrow(
    /archived and read-only/,
  );
  for (const action of ["queue", "steer", "command"]) {
    await expect(invoke(page, "session_action", { id, action, text: "/help" })).rejects.toThrow(
      /archived and read-only/,
    );
  }
  expect(lastRecord(home, id)).toMatchObject({ archived: true, draft: "keep this" });
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("region", { name: "Settings", exact: true });
  await settings.locator('[data-settings-section="/settings/archive"]').click();
  const archive = settings.getByRole("list", { name: "Archived sessions" });
  await expect(archive.getByRole("listitem")).toHaveCount(1);
  await archive.getByRole("button", { name: "Preview", exact: true }).click();
  const preview = archive.getByRole("region", { name: "Archived conversation" });
  await expect(preview.getByText("Archived prompt", { exact: true })).toBeVisible();
  await expect(preview.getByRole("status").filter({ hasText: "archived and read-only" })).toBeVisible();
  await expect(preview.getByRole("textbox", { name: "Message" })).toHaveCount(0);
  await archive.getByText("SAVED", { exact: true }).click({ button: "right" });
  await page.getByRole("menuitem", { name: "Unarchive", exact: true }).click();
  await expect(settings.getByText("No archived sessions.")).toBeVisible();
  expect(lastRecord(home, id)?.archived ?? false).toBe(false);
  await page.keyboard.press("Escape");
  await row(page, id).click();
  await expect(page.getByTestId("chat").getByRole("textbox", { name: "Message", exact: true })).toHaveValue(
    "keep this",
  );
  await app.quit();
});

test("BAR-51 each bulk action has one Undo that restores the selection's previous states", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, "a", 3), session(home, "b", 2, { unread: true }), session(home, "c", 1)]);
  seedSession(home, "b", [
    { seq: 1, at: 1, event: { type: "turn_start" } },
    { seq: 2, at: 2, event: { type: "agent_text", text: "A reply" } },
    { seq: 3, at: 3, event: { type: "turn_end", stop_reason: "end_turn" } },
  ]);
  seedPrefs(home, { confirmThreadArchive: false });
  const app = await launch(home);
  const { page } = app;
  const toolbar = page.getByRole("toolbar", { name: "Selected sessions" });
  const undo = page.getByRole("status").getByRole("button", { name: "Undo", exact: true });
  const states = () =>
    ["b", "c"].map((id) => {
      const saved = lastRecord(home, id);
      return [saved?.section ?? "active", saved?.unread ?? false, saved?.archived ?? false];
    });
  const initial = [
    ["active", true, false],
    ["active", false, false],
  ];
  for (const [action, section] of [
    ["Pin selected", "pinned"],
    ["Settle selected", "settled"],
    ["Snooze selected", "snoozed"],
    ["Mark read", "active"],
    ["Archive", "active"],
  ] as const) {
    await row(page, "b").click({ modifiers: ["ControlOrMeta"] });
    await row(page, "c").click({ modifiers: ["Shift"] });
    await row(page, "a").click({ modifiers: ["ControlOrMeta"] });
    await expect(toolbar).toContainText("2 selected");
    await toolbar.getByRole("button", { name: action, exact: true }).click();
    if (action === "Snooze selected") {
      const dialog = page.getByRole("dialog", { name: "Custom snooze" });
      await dialog.getByRole("button", { name: "Duration" }).click();
      await dialog.getByLabel("Snooze for").fill("3");
      await dialog.getByRole("button", { name: "Snooze", exact: true }).click();
    }
    await expect.poll(states).toEqual([
      [section, action !== "Mark read", action === "Archive"],
      [section, false, action === "Archive"],
    ]);
    await expect(undo).toHaveCount(1);
    await undo.click();
    await expect.poll(states).toEqual(initial);
    await expect(undo).toHaveCount(0);
  }
  await app.quit();
});

test("BAR-51 an incomplete batch keeps the remaining rows selected for retry", async ({ launch }) => {
  const home = newHome();
  seedIndex(
    home,
    ["a", "b", "c", "d"].map((id, index) => session(home, id, 4 - index)),
  );
  const app = await launch(home);
  const { page } = app;
  const toolbar = page.getByRole("toolbar", { name: "Selected sessions" });
  await row(page, "b").click({ modifiers: ["ControlOrMeta"] });
  await row(page, "d").click({ modifiers: ["Shift"] });
  await row(page, "a").click({ modifiers: ["ControlOrMeta"] });
  await expect(toolbar).toContainText("3 selected");
  // A second client deletes one session after the selection was made.
  await invoke(page, "sidebar_views_delete", { ids: ["c"] });
  const pin = toolbar.getByRole("button", { name: "Pin selected" });
  await pin.click();
  await expect(page.getByRole("alert").filter({ hasText: "Review the selection" })).toBeVisible();
  await expect(toolbar).toContainText("2 selected");
  const undo = page.getByRole("status").getByRole("button", { name: "Undo", exact: true });
  await expect(undo).toHaveCount(0);
  for (const id of ["b", "d"]) expect(lastRecord(home, id)?.section ?? "active").toBe("active");
  await pin.click();
  await expect(undo).toBeVisible();
  for (const id of ["b", "d"]) expect(lastRecord(home, id)?.section).toBe("pinned");
  await undo.click();
  await app.quit();
});

test("BAR-35 only the last closed PR settles a thread, even with a linked issue", async ({ launch }) => {
  test.skip(process.platform === "win32", "The fake gh uses a POSIX shell.");
  const home = newHome();
  execFileSync("git", ["init", "-q", "-b", "main"], { cwd: home });
  execFileSync("git", ["remote", "add", "origin", "https://github.com/me/api.git"], { cwd: home });
  writeFileSync(
    join(home, "gh"),
    `#!/bin/sh
[ "$2" = "view" ] || exit 1
case "$3" in
  7) state=MERGED ;;
  8) state=OPEN ;;
  9) state=CLOSED ;;
  *) exit 1 ;;
esac
echo '{"number":'$3',"state":"'$state'","title":"Example"}'
`,
    { mode: 0o755 },
  );
  seedPrefs(home, {
    sidebarAutoSettleAfterDays: 1,
    sidebarAutoSettleSince: 1,
    sidebarAutoSettleKeepPullRequests: true,
    sidebarAutoSettleOnMerge: true,
  });
  seedIndex(home, [
    session(home, "a", Date.now()),
    session(home, "open", 2, {
      links: [
        ["pr", 7],
        ["pr", 8],
      ],
    }),
    session(home, "unknown", 2, {
      links: [
        ["pr", 7],
        ["pr", 10],
      ],
    }),
    session(home, "done", Date.now() - 1000, {
      links: [
        ["pr", 7],
        ["pr", 9],
        ["issue", 8],
      ],
    }),
  ]);
  const app = await launch(home, { PATH: home + ":" + process.env.PATH });
  await expect.poll(() => sidebarOf(home, "done").autoSettled).toBe(true);
  for (const id of ["open", "unknown"]) await expect(row(app.page, id)).toHaveAttribute("data-section", "active");
  await app.quit();
});

test("BAR-53 Move to project keeps history and links, leaves files and starts the next turn in the new folder", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "The agent launcher records its cwd with pwd.");
  const home = newHome();
  const from = join(home, "source");
  const to = join(home, "destination");
  mkdirSync(from);
  mkdirSync(to);
  writeFileSync(join(from, "notes"), "local");
  const launcher = join(home, "record-cwd");
  writeFileSync(
    launcher,
    `#!/bin/sh
pwd -P >> "$HOME/agent-folders"
exec "${process.env.ADE_APP}" --fake-agent
`,
    { mode: 0o755 },
  );
  const links = [["issue", 17]];
  seedPrefs(home, { threadGroupsEnabled: true });
  seedIndex(home, [session(from, "a", 3, { command: [launcher], links }), session(to, "b", 1)]);
  const app = await launch(home);
  const { page } = app;
  const chat = page.getByTestId("chat");
  const send = async (prompt: string, count: number) => {
    const field = chat.getByRole("textbox", { name: "Message" });
    await field.fill(prompt);
    await field.press("Enter");
    await expect(chat.getByText("chunk 0 chunk 1 chunk 2")).toHaveCount(count);
    await expect.poll(() => lastRecord(home, "a")?.working).toBe(false);
  };
  await send("Before move", 1);
  await rowMenu(page, "a", "Organize", "Move to project…");
  const dialog = page.getByRole("dialog", { name: "Move to project" });
  await dialog.getByRole("radio", { name: /destination/ }).click();
  await dialog.getByRole("button", { name: "Move", exact: true }).click();
  await expect.poll(() => lastRecord(home, "a")).toMatchObject({ cwd: to, links });
  await send("After move", 2);
  await expect(chat.locator('[data-row="user"]').first()).toContainText("Before move");
  expect(
    readFileSync(join(home, "agent-folders"), "utf8")
      .trim()
      .split("\n")
      .map((folder) => folder.split("/").at(-1)),
  ).toEqual(["source", "destination"]);
  expect(readFileSync(join(from, "notes"), "utf8")).toBe("local");
  expect(existsSync(join(to, "notes"))).toBe(false);
  await app.quit();
});

test("BAR-12 BAR-57 folder dates, manual order across restart and dropping a thread on another project", async ({
  launch,
}) => {
  const home = newHome();
  const one = join(home, "one");
  const two = join(home, "two");
  mkdirSync(one);
  mkdirSync(two);
  const created = (n: number) => (1700000000000 + n).toString(16);
  const oldest = created(1),
    middle = created(2),
    newest = created(3);
  seedIndex(home, [session(one, oldest, 9), session(one, middle, 7), session(two, newest, 5)]);
  const app = await launch(home);
  const { page } = app;
  await folders(page, "on");
  const names = page.locator(".sb-folder-name");
  await expect(names).toHaveText(["one", "two"]);
  await expect.poll(() => listed(page)).toEqual([oldest, middle, newest]);
  async function sort(project: string) {
    await page.keyboard.press("ControlOrMeta+Comma");
    const settings = page.getByRole("region", { name: "Settings", exact: true });
    await settings.locator('[data-settings-section="/settings/projects"]').click();
    await settings.getByRole("combobox", { name: "Project order" }).selectOption(project);
    await settings.getByRole("combobox", { name: "Thread order" }).selectOption("created_at");
    await page.keyboard.press("Escape");
  }
  await sort("created_at");
  await expect(names).toHaveText(["two", "one"]);
  await expect.poll(() => listed(page)).toEqual([newest, middle, oldest]);
  await sort("manual");
  await expect(names).toHaveText(["one", "two"]);
  const folder = (page: Page, name: string) => page.locator(".sb-folder").filter({ hasText: name });
  await expect(folder(page, "two")).toHaveAttribute("draggable", "true");
  await dragRow(page, folder(page, "two"), folder(page, "one"));
  await expect(names).toHaveText(["two", "one"]);
  await app.quit();
  const next = await launch(home);
  await expect(next.page.locator(".sb-folder-name")).toHaveText(["two", "one"]);
  await expect.poll(() => listed(next.page)).toEqual([newest, middle, oldest]);
  const dialog = next.page.getByRole("dialog", { name: "Move to project" });
  await dragRow(next.page, row(next.page, middle), folder(next.page, "one"));
  await expect(dialog).toHaveCount(0);
  expect(lastRecord(home, middle)?.cwd).toBe(one);
  await dragRow(next.page, row(next.page, middle), folder(next.page, "two"));
  await expect(dialog.getByRole("radio", { name: /two/ })).toHaveAttribute("aria-checked", "true");
  await dialog.getByRole("button", { name: "Move", exact: true }).click();
  await expect.poll(() => lastRecord(home, middle)?.cwd).toBe(two);
  await next.quit();
});
