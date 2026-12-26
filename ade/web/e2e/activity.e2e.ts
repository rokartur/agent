import { execFileSync } from "node:child_process";
import { paintedTheme } from "./theme";
import AxeBuilder from "@axe-core/playwright";
import type { CDPSession, Locator, Page } from "@playwright/test";
import { appendFileSync, mkdirSync, statSync, truncateSync } from "node:fs";
import { join } from "node:path";
import {
  enableThreadWindows,
  expect,
  invoke,
  newHome,
  removeHome,
  pageTargets,
  readIndex,
  seedIndex,
  seedSession,
  test as base,
  withPopup,
} from "./app";

const test = base.extend<{ activityHome: string }>({
  // oxlint-disable-next-line no-empty-pattern
  activityHome: async ({}, use) => {
    const home = newHome();
    mkdirSync(join(home, "project"));
    try {
      await use(home);
    } finally {
      removeHome(home);
    }
  },
});
const session = (home: string, id: string, updated: number, more: Record<string, unknown> = {}) => ({
  id,
  title: id.toUpperCase(),
  cwd: join(home, "project"),
  updated,
  // An empty chat warms its agent. Never launch an installed provider for a test of the index and logs.
  command: [process.env.ADE_APP!, "--fake-agent"],
  ...more,
});
const records = (events: unknown[]) => events.map((event, seq) => ({ seq, at: 1_000 * (seq + 1), event }));
const unread = (home: string, id: string) =>
  readIndex(home)
    .filter((record) => record.id === id)
    .at(-1)?.unread ?? false;
async function openActivity(window: Page) {
  await window.getByRole("button", { name: /^Notifications(?:, \d+ waiting)?$/ }).click();
  await window.getByRole("button", { name: "Show activity" }).click();
  const page = window.getByRole("region", { name: "Activity" });
  await expect(page).toBeVisible();
  return page;
}

async function activityViewport(page: Page, cdp: CDPSession, width: number, height: number, deviceScaleFactor: number) {
  await cdp.send("Emulation.setDeviceMetricsOverride", {
    width,
    height,
    deviceScaleFactor,
    mobile: false,
    // Let CEF own the native surface size. Waiting for its resize can stall the CDP command.
    dontSetVisibleSize: true,
  });
  await expect
    .poll(() => page.evaluate(() => [innerWidth, innerHeight, devicePixelRatio]))
    .toEqual([width, height, deviceScaleFactor]);
}

async function checkAccessibility(page: Page) {
  const { violations } = await new AxeBuilder({ page })
    .include('section[aria-label="Activity"]')
    .setLegacyMode()
    .analyze();
  expect(violations).toEqual([]);
}

// Ports 0.1.138's the_bell_lists_a_turn_finished_elsewhere_and_mark_all_read_clears_it_from_the_bell_and_the_activity_page.
test("the bell lists a turn finished elsewhere, and mark all read clears it from the bell and the activity page", async ({
  launch,
  activityHome: home,
}) => {
  seedIndex(home, [session(home, "first", 1, { unread: true }), session(home, "second", 2)]);
  seedSession(
    home,
    "first",
    records([
      { type: "user", text: "go", attachments: [] },
      { type: "turn_start" },
      { type: "agent_text", text: "All done." },
      { type: "turn_end", stop_reason: "end_turn", tokens: null },
    ]),
  );
  const app = await launch(home);
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "second");
  await app.page.getByRole("button", { name: "Notifications, 1 waiting" }).click();
  await expect(app.page.getByRole("list", { name: "Waiting sessions" })).toContainText("FIRST");
  await app.page.getByRole("button", { name: "Show activity" }).click();

  const page = app.page.getByRole("region", { name: "Activity" });
  const first = page.getByRole("button", { name: /^FIRST\b/ });
  await expect(first).toHaveAccessibleName(/^FIRST .+ Finished in project All done\. Unread$/);
  await expect(page.getByRole("article", { name: "FIRST" })).toContainText("All done.");
  for (const colorScheme of ["light", "dark"] as const) {
    await paintedTheme(app.page, colorScheme);
    await checkAccessibility(app.page);
  }
  await page.getByRole("button", { name: "Mark all read" }).click();
  await expect(first).toHaveAccessibleName(/^FIRST .+ Finished in project All done\.$/);
  await expect(app.page.getByRole("button", { name: "Notifications", exact: true })).toBeVisible();
  expect(unread(home, "first")).toBe(false);
  await app.quit();
});

test("a session opened from the bell stops waiting", async ({ launch, activityHome: home }) => {
  seedIndex(home, [session(home, "first", 1, { unread: true }), session(home, "second", 2)]);
  const app = await launch(home);
  await app.page.getByRole("button", { name: "Notifications, 1 waiting" }).click();
  await app.page.getByRole("list", { name: "Waiting sessions" }).getByRole("button", { name: /FIRST/ }).click();
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "first");
  await expect(app.page.getByRole("button", { name: "Notifications", exact: true })).toBeVisible();
  await expect.poll(() => unread(home, "first")).toBe(false);
  await app.quit();
});

test("selected activity entries can be marked read or archived together", async ({ launch, activityHome: home }) => {
  seedIndex(home, [
    session(home, "first", 1, { unread: true, section: "pinned" }),
    session(home, "second", 2, { unread: true }),
    session(home, "chat", 3),
  ]);
  for (const id of ["first", "second"]) {
    seedSession(home, id, records([{ type: "turn_start" }, { type: "turn_end", stop_reason: "end_turn" }]));
  }
  const app = await launch(home);
  await expect(app.page.getByRole("button", { name: "Notifications, 2 waiting" })).toBeVisible();
  const page = await openActivity(app.page);
  const first = page.getByRole("button", { name: /^FIRST\b/ });
  const second = page.getByRole("button", { name: /^SECOND\b/ });
  await first.click();
  await second.click({ modifiers: ["Shift"] });
  await expect(page.getByText("2 selected")).toBeVisible();
  await expect(first).toHaveAttribute("aria-pressed", "true");
  await expect(second).toHaveAttribute("aria-pressed", "true");
  await page.getByRole("button", { name: "Mark read" }).click();
  await expect.poll(() => [unread(home, "first"), unread(home, "second")]).toEqual([false, false]);
  await first.click();
  await second.click({ modifiers: ["ControlOrMeta"] });
  await page.getByRole("button", { name: "Archive" }).click();
  await expect(page.getByText("No activity yet")).toBeVisible();
  const stored = () => readIndex(home).findLast((record) => record.id === "first")!;
  expect(stored().archived).toBe(true);
  await expect(page.getByRole("button", { name: "Undo" })).toBeVisible();
  await page.getByRole("button", { name: "Undo" }).click();
  await expect(first).toBeVisible();
  await expect(second).toBeVisible();
  expect(stored()).toMatchObject({ archived: false, section: "pinned", unread: false });
  await app.quit();
});

test("keyboard and filtered batches reach older activity without mounting the entire list", async ({
  launch,
  activityHome: home,
}) => {
  const rows = Array.from({ length: 121 }, (_, i) =>
    session(home, "job-" + String(i).padStart(3, "0"), i + 1, { unread: true }),
  );
  seedIndex(home, [...rows, session(home, "chat", 122)]);
  const app = await launch(home);
  await expect(app.page.getByRole("button", { name: "Notifications, 121 waiting" })).toBeVisible();
  const page = await openActivity(app.page);
  const list = page.getByRole("list", { name: "Activity list" });
  const top = list.getByRole("button", { name: /^JOB-120\b/ });
  const last = list.getByRole("button", { name: /^JOB-000\b/ });
  await expect(top).toBeVisible();
  expect(await list.getByRole("button").count()).toBeLessThan(rows.length);
  await top.press("End");
  await expect(last).toBeFocused();
  await expect(last).toBeInViewport();
  await last.press("Shift+Home");
  await expect(page.getByText("121 selected")).toBeVisible();
  await app.page.keyboard.press("Escape");
  await expect(page.getByText("121 selected")).toHaveCount(0);
  await app.page.keyboard.press("/");
  const query = page.getByRole("searchbox", { name: "Filter activity" });
  await expect(query).toBeFocused();
  await query.pressSequentially("job-04");
  await expect(query).toHaveValue("job-04");
  await query.press("ArrowDown");
  const filtered = list.getByRole("button", { name: /^JOB-049\b/ });
  await expect(filtered).toBeFocused();
  await filtered.press("j");
  await expect(list.getByRole("button", { name: /^JOB-048\b/ })).toBeFocused();
  await app.page.keyboard.press("k");
  await expect(filtered).toBeFocused();
  await filtered.press("ControlOrMeta+a");
  await expect(page.getByText("10 selected")).toBeVisible();
  await page.getByRole("button", { name: "Mark read", exact: true }).click();
  await expect
    .poll(() => [unread(home, "job-049"), unread(home, "job-040"), unread(home, "job-000")])
    .toEqual([false, false, true]);
  await expect(page.getByText("No matching activity")).toBeVisible();
  await query.fill("job-000");
  await query.press("Enter");
  await expect(last).toBeFocused();
  await last.press("Enter");
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "job-000");
  await app.quit();
});

test("a narrow window goes back from the reply to its filter and selected row", async ({
  launch,
  activityHome: home,
}) => {
  const title = "A".repeat(220);
  seedIndex(home, [session(home, "long", 1, { title, unread: true }), session(home, "chat", 2)]);
  seedSession(
    home,
    "long",
    records([
      { type: "agent_text", text: "A distinctive reply" },
      { type: "turn_end", stop_reason: "end_turn" },
    ]),
  );
  const app = await launch(home);
  const page = await openActivity(app.page);
  const cdp = await app.page.context().newCDPSession(app.page);
  await activityViewport(app.page, cdp, 460, 680, 1);
  const query = page.getByRole("searchbox", { name: "Filter activity" });
  await expect(query).toBeVisible();
  await query.fill("distinctive");
  const item = page.getByRole("button", { name: new RegExp("^" + title) });
  await item.press("Space");
  await expect(page.getByRole("article", { name: title })).toContainText("A distinctive reply");
  await expect(page.getByRole("button", { name: "Open session" })).toBeInViewport();
  expect(await page.evaluate((element) => element.scrollWidth <= element.clientWidth)).toBe(true);
  await page.getByRole("button", { name: "Back to the list" }).press("Enter");
  await expect(item).toBeFocused();
  await expect(query).toHaveValue("distinctive");
  // Match the T3 inbox split above the 48rem breakpoint, including both width limits.
  const article = page.getByRole("article", { name: title });
  for (const [width, split] of [
    [768, 340],
    [1100, 462],
    [1680, 620],
  ]) {
    await activityViewport(app.page, cdp, width, 780, 1);
    await expect(article).toBeVisible();
    await expect.poll(() => article.evaluate((element) => element.getBoundingClientRect().x)).toBe(split);
    await expect(item).toBeInViewport();
    await expect(page.getByRole("button", { name: "Open session" })).toBeInViewport();
    expect(await page.evaluate((element) => element.scrollWidth <= element.clientWidth)).toBe(true);
  }
  await cdp.detach();
  await app.quit();
});

async function rejectWrite(home: string, page: Locator, button: Locator) {
  const index = join(home, ".agents", "app", "index.log");
  const { size } = statSync(index);
  // An unrelated append invalidates this writer's view. Remove just our test byte before retrying.
  appendFileSync(index, Buffer.from([1]));
  await button.click();
  await expect(page.getByRole("alert")).toContainText("changed elsewhere");
  expect(statSync(index).size).toBe(size + 1);
  truncateSync(index, size);
}

test("a failed activity update keeps the selection and allows another attempt", async ({
  launch,
  activityHome: home,
}) => {
  seedIndex(home, [session(home, "one", 1, { unread: true }), session(home, "chat", 2)]);
  const app = await launch(home);
  const page = await openActivity(app.page);
  const entry = page.getByRole("button", { name: /^ONE\b/ });
  await entry.click({ modifiers: ["ControlOrMeta"] });
  const mark = page.getByRole("button", { name: "Mark read", exact: true });
  await rejectWrite(home, page, mark);
  await expect(entry).toHaveAttribute("aria-pressed", "true");
  await mark.click();
  await expect.poll(() => unread(home, "one")).toBe(false);
  await expect(page.getByRole("alert")).toHaveCount(0);
  await app.quit();
});

test("a rejected archive does not offer Undo, and a rejected Undo can be retried", async ({
  launch,
  activityHome: home,
}) => {
  seedIndex(home, [session(home, "one", 1, { unread: true, section: "pinned" }), session(home, "chat", 2)]);
  const app = await launch(home);
  const page = await openActivity(app.page);
  const entry = page.getByRole("button", { name: /^ONE\b/ });
  const archive = page.getByRole("button", { name: "Archive", exact: true });
  const undo = page.getByRole("button", { name: "Undo" });
  const stored = () => readIndex(home).findLast((record) => record.id === "one")!;
  await entry.click({ modifiers: ["ControlOrMeta"] });
  await rejectWrite(home, page, archive);
  await expect(undo).toHaveCount(0);
  await expect(entry).toHaveAttribute("aria-pressed", "true");
  expect(stored().archived).toBeFalsy();
  await archive.click();
  await expect(undo).toBeEnabled();
  await expect(entry).toHaveCount(0);
  await expect(page.getByRole("alert")).toHaveCount(0);
  await rejectWrite(home, page, undo);
  await expect(undo).toBeEnabled();
  await expect(entry).toHaveCount(0);
  expect(stored().archived).toBe(true);
  await undo.click();
  await expect(entry).toBeVisible();
  await expect(undo).toHaveCount(0);
  await expect(page.getByRole("alert")).toHaveCount(0);
  expect(stored()).toMatchObject({ archived: false, section: "pinned", unread: true });
  await app.quit();
});

test("activity kind and order combine with search, and bulk actions respect hidden entries", async ({
  launch,
  activityHome: home,
}) => {
  seedIndex(home, [
    session(home, "alpha", 1, { unread: true }),
    session(home, "bravo", 2, { failed: true }),
    session(home, "charlie", 3, { failed: true, unread: true }),
    session(home, "chat", 4),
  ]);
  for (const [index, id] of ["alpha", "bravo", "charlie"].entries()) {
    seedSession(home, id, [
      { seq: 0, at: 1_000 * (index + 1), event: { type: "turn_end", stop_reason: index ? "error" : "end_turn" } },
    ]);
  }
  const app = await launch(home);
  const page = await openActivity(app.page);
  const buttons = page.getByRole("list", { name: "Activity list" }).getByRole("button");
  await expect(buttons).toHaveText([/CHARLIE/, /BRAVO/, /ALPHA/]);
  await expect(page.getByRole("combobox", { name: "Activity kind" })).toBeVisible();
  await page.getByRole("combobox", { name: "Activity kind" }).click();
  await app.page.getByRole("option", { name: "Failed" }).click();
  await expect(buttons).toHaveText([/CHARLIE/, /BRAVO/]);
  await page.getByRole("combobox", { name: "Order" }).click();
  const query = page.getByRole("searchbox", { name: "Filter activity" });
  // On to the search while the list still fades: its end must not take the keyboard back.
  await app.page.getByRole("option", { name: "Oldest first" }).click();
  await query.focus();
  await expect(app.page.getByRole("listbox")).toHaveCount(0);
  await expect(query).toBeFocused();
  await expect(buttons).toHaveText([/BRAVO/, /CHARLIE/]);
  await query.fill("alpha");
  await expect(page.getByText("No matching activity")).toBeVisible();
  await query.press("Escape");
  await expect(buttons).toHaveText([/BRAVO/, /CHARLIE/]);
  await buttons.first().click({ modifiers: ["ControlOrMeta"] });
  await page.getByRole("button", { name: "Mark unread", exact: true }).click();
  await expect(buttons.first()).toHaveAccessibleName(/^BRAVO .+ Failed in project .*Unread$/);
  await page.getByRole("button", { name: "Mark matches read" }).click();
  await expect.poll(() => ["alpha", "bravo", "charlie"].map((id) => unread(home, id))).toEqual([true, false, false]);
  await app.quit();
});

test("Activity preserves its accessible controls with reduced motion at each reference window size", async ({
  launch,
  activityHome: home,
}) => {
  const rows = [
    [
      "Keep focus in the command palette",
      "Focus now returns to the selected command after you close its preview.\n\n- Arrow keys move through the results.\n- Escape returns to the search field.\n- Enter runs the selected command.\n\nAll 12 keyboard tests passed.",
    ],
    ["Review settings labels", "Updated the descriptions for notifications and keyboard shortcuts."],
    ["Run the export tests", "The export is missing the last row when the final field is empty."],
    ["Remember the sidebar width", "The sidebar restores its width when you reopen the project."],
    ["Check the empty state", "The project picker now opens directly from the first screen."],
    ["Update release notes", "Added the changes to session search and saved drafts."],
    ["Restore terminal tabs", "Each tab now keeps its title and working directory."],
    ["Fix the light theme", "The selected row and its focus ring now have distinct colors."],
    ["Document shortcuts", "Added examples for opening recent sessions."],
    ["Compare the two layouts", "The narrow view keeps the selected item visible."],
    ["Review the search index", "Results include archived sessions only when requested."],
  ] as const;
  const now = Date.now();
  const sessions = rows.map(([title, text], index) => {
    const id = "entry-" + index;
    const at = now - (3 + 5 * index) * 60_000;
    seedSession(home, id, [
      { seq: 0, at: at - 100, event: { type: "agent_text", text } },
      { seq: 1, at, event: { type: "turn_end", stop_reason: index === 2 ? "error" : "end_turn" } },
    ]);
    return session(home, id, at, { title, failed: index === 2, unread: index < 3 });
  });
  seedIndex(home, [...sessions, session(home, "chat", now)]);
  const app = await launch(home);
  const region = await openActivity(app.page);
  const first = region.getByRole("button", { name: /^Keep focus in the command palette/ });
  await expect(first).toBeVisible();
  const cdp = await app.page.context().newCDPSession(app.page);
  const shots = process.env.ADE_ACTIVITY_SHOTS;
  if (shots) mkdirSync(shots, { recursive: true });
  for (const [size, width, height] of [
    ["compact", 720, 620],
    ["default", 1100, 780],
    ["wide", 1440, 900],
  ] as const) {
    await activityViewport(app.page, cdp, width, height, 2);
    const article = region.getByRole("article", { name: rows[0][0] });
    for (const colorScheme of ["light", "dark"] as const) {
      await paintedTheme(app.page, colorScheme);
      await expect(first).toBeInViewport();
      if (size === "compact") await expect(article).toHaveCount(0);
      else {
        await expect(article).toContainText("All 12 keyboard tests passed.");
        await expect
          .poll(() => article.evaluate((element) => element.getBoundingClientRect().x))
          .toBeCloseTo(width * 0.42, 1);
      }
      const accessibility = async (reducedMotion: "no-preference" | "reduce") => {
        await app.page.emulateMedia({ colorScheme, reducedMotion });
        await expect
          .poll(() => app.page.evaluate(() => matchMedia("(prefers-reduced-motion: reduce)").matches))
          .toBe(reducedMotion === "reduce");
        await checkAccessibility(app.page);
        return region.ariaSnapshot();
      };
      const checkView = async (part: string) => {
        // Keep the pointer clear of list rows and actions when changing the viewport.
        await app.page.mouse.move(width - 1, height - 1);
        const regular = await accessibility("no-preference");
        expect(await accessibility("reduce")).toBe(regular);
        expect(await region.evaluate((element) => element.scrollWidth <= element.clientWidth)).toBe(true);
        if (!shots) return;
        const path = join(shots, `activity-${size}-${colorScheme}${part}.png`);
        const png = await app.page.screenshot({ path, scale: "css", animations: "disabled", caret: "hide" });
        expect([png.readUInt32BE(16), png.readUInt32BE(20)]).toEqual([width, height]);
      };
      await checkView("");
      if (size === "compact") {
        await first.press("Space");
        await expect(article).toContainText("All 12 keyboard tests passed.");
        await expect(region.getByRole("button", { name: "Open session" })).toBeInViewport();
        await checkView("-detail");
        await region.getByRole("button", { name: "Back to the list" }).press("Enter");
        await expect(first).toBeFocused();
      }
    }
  }
  await cdp.detach();
  await app.quit();
});

test("the bell opens the oldest and newest waiting sessions and marks the remaining results read", async ({
  launch,
  activityHome: home,
}) => {
  const rows = Array.from({ length: 104 }, (_, index) => session(home, "job-" + index, index + 1, { unread: true }));
  seedIndex(home, [...rows, session(home, "current", 108)]);
  const app = await launch(home);
  const { page } = app;
  const waiting = page.getByRole("list", { name: "Waiting sessions" });
  const badge: number[] = [];
  // Observe only the public numeric setting on the running app's own IPC. Nothing is replaced or intercepted.
  page.on("response", (response) => {
    const url = new URL(response.url());
    if (url.pathname !== "/set_badge" || (url.hostname !== "ipc.localhost" && url.protocol !== "ipc:")) return;
    const request = response.request();
    if (request.method() !== "POST" || !response.ok()) return;
    const value = request.postDataJSON()?.count;
    if (Number.isSafeInteger(value)) badge.push(value);
  });
  const show = async (count: number) => {
    const bell = page.getByRole("button", { name: `Notifications, ${count} waiting` });
    await expect(bell).toHaveText("9+");
    await bell.click();
    await expect(waiting.getByRole("button")).toHaveCount(count);
    if (count === 104 && process.env.ADE_ACTIVITY_SHOTS) {
      mkdirSync(process.env.ADE_ACTIVITY_SHOTS, { recursive: true });
      for (const scheme of ["light", "dark"] as const) {
        await paintedTheme(page, scheme);
        await waiting.getByRole("button", { name: "JOB-0 Finished", exact: true }).scrollIntoViewIfNeeded();
        await expect(waiting.getByRole("button", { name: "JOB-0 Finished", exact: true })).toBeInViewport();
        await page.screenshot({
          path: join(process.env.ADE_ACTIVITY_SHOTS, `bell-104-${scheme}.png`),
          scale: "css",
          animations: "disabled",
          caret: "hide",
        });
      }
    }
  };
  for (const [id, count] of [
    ["job-0", 104],
    ["job-103", 103],
  ] as const) {
    await show(count);
    await waiting.getByRole("button", { name: id.toUpperCase() + " Finished", exact: true }).click();
    await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", id);
    await expect(waiting).toHaveCount(0);
    await expect.poll(() => unread(home, id)).toBe(false);
    await expect.poll(() => badge.at(-1)).toBe(count - 1);
  }
  await show(102);
  await page.getByRole("button", { name: "Mark all read" }).click();
  await expect(page.getByRole("button", { name: "Notifications", exact: true })).toBeVisible();
  expect(unread(home, "job-1")).toBe(false);
  expect(unread(home, "job-102")).toBe(false);
  await expect.poll(() => badge.at(-1)).toBe(0);
  await app.quit();
});

test("a new worktree has an empty preview and rewind retires the old reply from the list and search", async ({
  launch,
  activityHome: home,
}) => {
  const worktree = join(home, ".agents", "app", "worktrees", "branch");
  mkdirSync(worktree, { recursive: true });
  seedIndex(home, [
    session(home, "tree", 4000, { cwd: worktree, project: join(home, "project") }),
    session(home, "edited", 5000),
    session(home, "chat", 6000),
  ]);
  seedSession(
    home,
    "edited",
    records([
      { type: "agent_text", text: "Kept reply." },
      { type: "turn_end", stop_reason: "end_turn" },
      { type: "agent_text", text: "Retired reply." },
      { type: "turn_end", stop_reason: "end_turn" },
      { type: "rewind", from: 2 },
    ]),
  );
  for (let attempt = 0; attempt < 2; attempt++) {
    const app = await launch(home);
    const page = await openActivity(app.page);
    const tree = page.getByRole("button", { name: /^TREE\b/ });
    await expect(tree).toContainText("New worktree");
    await tree.click();
    await expect(page.getByRole("article", { name: "TREE" })).toContainText("No reply yet.");
    await page.getByRole("button", { name: /^EDITED\b/ }).click();
    await expect(page.getByRole("article", { name: "EDITED" })).toContainText("Kept reply.");
    await expect(page).not.toContainText("Retired reply.");
    const search = page.getByRole("searchbox", { name: "Filter activity" });
    await search.fill("retired");
    await expect(page.getByText("No matching activity")).toBeVisible();
    await search.fill("kept");
    await expect(page.getByRole("button", { name: /^EDITED\b/ })).toBeVisible();
    await page.getByRole("button", { name: "Done" }).click();
    await app.quit();
  }
});

test("BAR-26 the same result glyph appears on the row, hover card and bell", async ({ launch, activityHome: home }) => {
  seedIndex(home, [
    session(home, "done", 1, { unread: true }),
    session(home, "failed", 2, { unread: true, failed: true }),
    session(home, "idle", 3),
  ]);
  const app = await launch(home);
  const { page } = app;
  const glyph = async (target: Locator, status: string) => {
    const icon = target.locator(`.sb-glyph[data-status="${status}"]`);
    await expect(icon).toBeVisible();
    return icon.evaluate((element) => [element.outerHTML, getComputedStyle(element.firstElementChild!).color]);
  };
  const expected = new Map<string, string[]>();
  for (const id of ["idle", "failed", "done"]) {
    const row = page.locator(`[data-session="${id}"]`);
    const value = await glyph(row, id);
    expected.set(id, value);
    await row.locator(".sb-title").hover();
    expect(await glyph(page.locator(`[data-card="${id}"]`), id)).toEqual(value);
  }
  await page.getByRole("button", { name: "Notifications, 2 waiting" }).click();
  const waiting = page.getByRole("list", { name: "Waiting sessions" });
  for (const id of ["failed", "done"]) {
    const entry = waiting.getByRole("button").filter({ hasText: id.toUpperCase() });
    expect(await glyph(entry, id)).toEqual(expected.get(id));
    await expect(entry).toContainText(id === "failed" ? "Failed" : "Finished");
  }
  await app.quit();
});

test("NTF-01 NTF-02 NTF-04: mode off leaves the bell and independent in-app alerts, muting keeps the count", async ({
  launch,
  activityHome: home,
}) => {
  const rows = ["first", "second", "third", "active"].map((id, i) => session(home, id, i + 1));
  seedIndex(home, rows);
  const app = await launch(home, { ADE_FAKE_CHUNKS: "3", ADE_FAKE_RATE: "1000" });
  const { page } = app;
  const setting = (name: string, value: unknown) =>
    invoke(page, "set_setting", { project: null, path: ["notifications", name], value });
  const send = (id: string) => invoke(page, "send_prompt", { id, text: "Check this", attachments: [] });
  const bell = (n: number) => page.getByRole("button", { name: `Notifications, ${n} waiting` });
  const open = page.getByRole("button", { name: "Open session", exact: true });
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "active");
  await setting("notificationMode", "off");
  await setting("inAppNotificationsEnabled", true);
  await send("first");
  await expect(bell(1)).toBeVisible();
  await expect(page.locator("[data-background-announcement]")).toContainText("FIRST: Finished");
  await expect(open).toHaveCount(1);
  await open.click();
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "first");
  await expect(page.getByRole("button", { name: "Notifications", exact: true })).toBeVisible();
  await setting("inAppNotificationsEnabled", false);
  await send("second");
  await expect(bell(1)).toBeVisible();
  await expect(open).toHaveCount(0);
  expect(await invoke(page, "notify", { session: "second", needsYou: false })).toBe(false);
  await setting("inAppNotificationsEnabled", true);
  await setting("mutedProjects", [rows[2]!.cwd]);
  await send("third");
  await expect(bell(2)).toBeVisible();
  expect(await invoke(page, "notify", { session: "third", needsYou: true })).toBe(false);
  await expect(open).toHaveCount(0);
  await app.quit();
});

test("NAV-05: each finished turn of a hidden session is new text in the live region, also with the same words", async ({
  launch,
  activityHome: home,
}) => {
  seedIndex(home, [session(home, "hidden", 1), session(home, "active", 2)]);
  const app = await launch(home, { ADE_FAKE_CHUNKS: "3", ADE_FAKE_RATE: "1000" });
  const { page } = app;
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "active");
  const region = page.locator("[data-background-announcement]");
  await region.evaluate((element) => {
    const added: string[] = [];
    Object.assign(window, { added });
    new MutationObserver((changes) => {
      for (const { addedNodes } of changes)
        for (const node of addedNodes) if (node instanceof HTMLElement) added.push(node.textContent ?? "");
    }).observe(element, { childList: true });
  });
  const added = () => page.evaluate(() => (window as unknown as { added: string[] }).added);
  const finished = "HIDDEN: Finished";
  const repeated = finished + "\u00a0";
  for (const words of [[finished], [finished, repeated], [finished, repeated, finished]]) {
    await invoke(page, "send_prompt", { id: "hidden", text: "Check this", attachments: [] });
    await expect.poll(added).toEqual(words);
  }
  await app.quit();
});

for (const change of ["move", "delete", "lane", "popup"] as const) {
  test(`NTF-05: clicking a notification after a session ${change} resolves its current destination`, async ({
    launch,
    activityHome: home,
  }) => {
    seedIndex(home, [session(home, "target", 1), session(home, "active", 2)]);
    const app = await launch(home, { ADE_FAKE_CHUNKS: "3", ADE_FAKE_RATE: "1000" });
    const { page } = app;
    try {
      const chat = page.getByTestId("chat");
      await expect(chat).toHaveAttribute("data-thread", "active");
      const setting = (name: string, value: unknown) =>
        invoke(page, "set_setting", { project: null, path: ["notifications", name], value });
      await setting("notificationMode", "off");
      await setting("inAppNotificationsEnabled", true);
      await invoke(page, "send_prompt", { id: "target", text: "Check this", attachments: [] });
      const open = page.getByRole("button", { name: "Open session", exact: true });
      await expect(open).toBeVisible();
      if (change === "popup") {
        await enableThreadWindows(page);
        await page.locator('[data-session="target"]').click({ button: "right" });
        await page.getByRole("menuitem", { name: "Pop out into window" }).click();
        const popupId = async () => (await pageTargets(app.port)).find(({ url }) => url.includes("#/pop-out?"))?.id;
        await expect.poll(popupId).toBeTruthy();
        await withPopup(
          app.port,
          (await popupId())!,
          async (popup) => {
            await expect(popup.locator('[data-thread="target"]').first()).toBeVisible();
            const helper = process.platform === "darwin" && process.env.ADE_TEST_NATIVE_MENU;
            const minimized = () => {
              const states = JSON.parse(
                execFileSync(String(helper), [String(app.process.pid), "windows"], { encoding: "utf8", timeout: 5000 }),
              ) as { minimized: boolean }[];
              return states.filter((item) => item.minimized).length;
            };
            if (helper) {
              execFileSync(helper, [String(app.process.pid), "minimize-focused"], { timeout: 5000 });
              await expect.poll(minimized).toBe(1);
            } else {
              await page.bringToFront();
            }
            await open.click();
            if (helper) await expect.poll(minimized).toBe(0);
            await expect.poll(() => popup.evaluate(() => document.hasFocus())).toBe(true);
            await expect(chat).toHaveAttribute("data-thread", "active");
            await popup.getByRole("button", { name: "Return to main window", exact: true }).click();
          },
          false,
        );
      } else if (change === "lane") {
        await page.locator('[data-session="target"]').click({ button: "right" });
        await page.getByRole("menuitem", { name: "Open in new lane" }).click();
        const lane = page.getByTestId("lane-target");
        await expect(lane).toBeVisible();
        const message = (panel: Locator) => panel.getByRole("textbox", { name: "Message", exact: true });
        await message(chat).fill("main draft");
        await open.click();
        await expect(message(lane)).toBeFocused();
        await expect(chat).toHaveAttribute("data-thread", "active");
        await expect(message(chat)).toHaveValue("main draft");
      } else if (change === "move") {
        await invoke(page, "file_sessions", { ids: ["target"], section: "pinned", archived: false });
        await open.click();
        await expect(chat).toHaveAttribute("data-thread", "target");
      } else {
        await invoke(page, "sidebar_views_delete", { ids: ["target"] });
        await open.click();
        await expect(page.getByText("This session is no longer available.", { exact: true })).toBeVisible();
        await expect(chat).toHaveAttribute("data-thread", "active");
      }
    } finally {
      await app.quit();
    }
  });
}
