import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import {
  enableThreadWindows,
  expect,
  newHome,
  poppedTab,
  readIndex,
  seedDocked as seedIndex,
  test,
  withPopup,
} from "./app";
import type { Page } from "@playwright/test";

function windowRepo(home: string) {
  const cwd = join(home, "repo");
  mkdirSync(cwd);
  execFileSync("git", ["init", "-q", "-b", "main"], { cwd });
  return cwd;
}

const session = (cwd: string, id: string, title: string, updated: number) => ({
  id,
  title,
  cwd,
  updated,
  command: [],
});
const tabs = (active: number, children: unknown[]) => ({
  panel_name: "TabPanel",
  info: { tabs: { active_index: active } },
  children,
});
const panel = (name: string, state: unknown = null) => ({ panel_name: name, info: { panel: state }, children: [] });

/** A layout as Agent 0.1.138 and older write it: the chat and a lane side by side, the diff, files and overview on the right. */
const oldLayout = {
  kind: "layout",
  id: null,
  dock: {
    version: 1,
    center: {
      panel_name: "StackPanel",
      info: { stack: { sizes: [600, 600], axis: 0 } },
      children: [tabs(0, [panel("Chat")]), tabs(0, [panel("Lane", { session: "second" })])],
    },
    right_dock: {
      panel: tabs(0, [panel("Diff"), panel("Files"), panel("Overview")]),
      placement: "Right",
      size: 360,
      open: true,
    },
    bottom_dock: { panel: tabs(0, []), placement: "Bottom", size: 240, open: false },
  },
};

const lastLayout = (home: string) =>
  readIndex(home).findLast((record) => record.kind === "layout")?.dock as
    | { version: number; layout?: unknown }
    | undefined;
const box = async (page: Page, selector: string) => (await page.locator(selector).boundingBox())!;
const inDock = (page: Page, key: string) =>
  page.evaluate(
    (key) => document.querySelector(`[data-tab="${key}"]`)?.closest("[data-dock]")?.getAttribute("data-dock") ?? null,
    key,
  );

test("a layout Agent 0.1.138 wrote opens, and a lane comes back after a restart with its session", async ({
  launch,
}) => {
  const home = newHome();
  const cwd = windowRepo(home);
  seedIndex(home, [session(cwd, "first", "First", 2), session(cwd, "second", "Second", 1), oldLayout]);
  const index = join(home, ".agents", "app", "index.log");
  const before = readFileSync(index);
  let app = await launch(home);
  const lane = app.page.locator('[data-tab="lane:second"]');
  await expect(lane).toHaveText("Second");
  expect((await box(app.page, '[data-tab="lane:second"]')).x).toBeGreaterThan(
    (await box(app.page, '[data-tab="chat"]')).x,
  );
  expect(await inDock(app.page, "overview")).toBe("right");
  // Beside the sidebar the panes still fit the window: CI's macOS runner opens it 1024 px wide.
  const overflow = await app.page.evaluate(() =>
    Math.max(
      ...[...document.querySelectorAll("section[data-group]")].map((group) => group.getBoundingClientRect().right),
    ),
  );
  expect(overflow).toBeLessThanOrEqual(await app.page.evaluate(() => innerWidth));

  // Under the chat now, by dragging its tab to the bottom edge of the chat's group.
  const chatGroup = await box(app.page, 'section[data-group]:has([data-tab="chat"])');
  const from = await box(app.page, '[data-tab="lane:second"]');
  await app.page.mouse.move(from.x + from.width / 2, from.y + from.height / 2);
  await app.page.mouse.down();
  await app.page.mouse.move(chatGroup.x + chatGroup.width / 2, chatGroup.y + chatGroup.height - 12, { steps: 8 });
  await app.page.mouse.up();
  const below = async (page: Page) => {
    const [chat, moved] = [await box(page, '[data-tab="chat"]'), await box(page, '[data-tab="lane:second"]')];
    return moved.y > chat.y + chat.height && Math.abs(moved.x - chat.x) < 4;
  };
  await expect.poll(() => below(app.page)).toBe(true);
  // A press on the tab saved its activation before the drop; the quit below must come after the drop's save.
  await expect.poll(() => JSON.stringify(lastLayout(home))).toContain('"axis":"column"');
  expect(readFileSync(index + ".pre-migration").subarray(0, before.length)).toEqual(before);

  expect(await app.quit()).toBe(0);
  app = await launch(home);
  await expect(app.page.locator('[data-tab="lane:second"]')).toHaveText("Second");
  await expect.poll(() => below(app.page)).toBe(true);
  await app.quit();
});

test("WIN-59: closing the window immediately after an edit retains the draft", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(windowRepo(home), "first", "First", 1)]);
  const app = await launch(home);
  const message = (page: Page) => page.getByTestId("chat").getByRole("textbox", { name: "Message", exact: true });
  await enableThreadWindows(app.page);
  await message(app.page).fill("before");
  await app.page.locator('[data-tab="chat"]').click({ button: "right" });
  await app.page.getByRole("menuitem", { name: "Pop out" }).click();
  const id = await poppedTab(app.port, 2);
  await withPopup(app.port, id, async (popup) => {
    await expect(message(popup)).toHaveValue("before");
    // Hold the autosave until destruction without pausing IPC timers in the main window.
    await popup.evaluate(() => {
      const schedule = window.setTimeout.bind(window);
      window.setTimeout = ((fn: TimerHandler, delay?: number, ...args: unknown[]) =>
        schedule(fn, delay === 120 ? 60000 : delay, ...args)) as typeof window.setTimeout;
    });
    await message(popup).fill("after");
  });
  await expect(message(app.page)).toHaveValue("after");
  await app.quit();
});
