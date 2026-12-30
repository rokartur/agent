import { rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, newHome, seedIndex, test } from "./app";
import { serve } from "./browser-helpers";
import { memoryClipboard } from "./desktop-fixtures";
import type { Page } from "@playwright/test";

const store = () => {
  const home = newHome();
  const files = ["one.txt", "two.txt", "three.txt"].map((path, index) => {
    writeFileSync(join(home, path), "Contents of " + path);
    return { kind: "file", document: false, id: String(index + 1), session: "owner", path };
  });
  const group = (tabs: unknown[], active = 0) => ({ kind: "tabs", tabs, active });
  const layout = {
    left: null,
    bottom: null,
    center: group([{ kind: "chat" }]),
    right: {
      open: true,
      size: 720,
      node: group([{ kind: "diff" }, { kind: "files" }, ...files, { kind: "overview" }], 2),
    },
  };
  seedIndex(home, [
    { id: "owner", cwd: home, title: "Owner", command: [process.env.ADE_APP!, "--fake-agent"], updated: 1 },
    { kind: "layout", dock: { version: 2, layout } },
  ]);
  return home;
};

/** Room for all six tabs: of one that is cut off only the icon can be hit, which closes it. */
const widen = (page: Page) => page.setViewportSize({ width: 1440, height: 900 });

const tab = (page: Page, key: string) => page.locator(`[data-tab="${key}"]`);
const active = (page: Page, key: string) => expect(tab(page, key)).toHaveAttribute("aria-selected", "true");
const menu = async (page: Page, key: string, action: string) => {
  await expect(page.getByRole("menu")).toHaveCount(0);
  // The menu closes when anything scrolls, and the panels may still settle right after a start.
  await expect(async () => {
    await tab(page, key).click({ button: "right" });
    await page.getByRole("menuitem", { name: action, exact: true }).click({ timeout: 2000 });
  }).toPass({ timeout: 10_000 });
};

test("WIN-41,46,55: Shift selects a range without changing the displayed file; mod+w closes it and shift+mod+t restores it last first", async ({
  launch,
}) => {
  const app = await launch(store());
  const { page } = app;
  await widen(page);
  await active(page, "file:1");
  await tab(page, "file:3").click({ modifiers: ["Shift"] });
  await active(page, "file:1");
  await expect(page.locator('[data-tab][aria-selected="true"][data-tab^="file:"]')).toHaveCount(3);
  await page.keyboard.press("ControlOrMeta+w");
  await expect(page.locator('[data-tab^="file:"]')).toHaveCount(0);
  for (const key of ["file:3", "file:2", "file:1"]) {
    await page.keyboard.press("ControlOrMeta+Shift+t");
    await active(page, key);
  }
  await expect(page.locator('[data-tab^="file:"]')).toHaveCount(3);
  for (const key of ["files", "diff"]) {
    await tab(page, key).click();
    await page.keyboard.press("ControlOrMeta+w");
    await expect(tab(page, key)).toHaveCount(0);
  }
  await app.quit();
});

test("WIN-50,52: path applies to a file only; group close actions take every other tab", async ({ launch }) => {
  const home = store();
  const app = await launch(home);
  const { page } = app;
  const copied = await memoryClipboard(page);
  await menu(page, "file:2", "Copy path");
  await expect.poll(copied).toEqual([join(home, "two.txt")]);
  await menu(page, "file:2", "Close to the right");
  await expect(tab(page, "file:3")).toHaveCount(0);
  await expect(page.getByRole("menu")).toHaveCount(0);
  await tab(page, "diff").click({ button: "right" });
  await expect(page.getByRole("menuitem", { name: "Split right", exact: true })).toBeVisible();
  await expect(page.getByRole("menuitem", { name: "Copy path", exact: true })).toHaveCount(0);
  await page.keyboard.press("Escape");
  await menu(page, "file:1", "Close others");
  await expect(page.locator('[data-dock="right"] [data-tab]')).toHaveCount(1);
  await active(page, "file:1");
  await menu(page, "file:1", "Close all");
  await expect(page.locator('[data-dock="right"] [data-tab]')).toHaveCount(0);
  await expect(tab(page, "chat")).toBeVisible();
  await app.quit();
});

test("WIN-54: split by shortcut keeps the current editor alive beside its sibling", async ({ launch }) => {
  const app = await launch(store());
  const { page } = app;
  const first = page.locator('[data-tab-content="file:1"] .cm-content');
  await expect(first).toContainText("Contents of one.txt");
  await first.click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.type(" new draft");
  await tab(page, "file:1").click();
  await page.keyboard.press("ControlOrMeta+Backslash");
  await expect(page.locator('[data-dock="right"] [data-group]')).toHaveCount(2);
  await expect(first).toContainText("new draft");
  await app.quit();
});

test("WIN-41: reopening a deleted file offers a way back in the same project", async ({ launch }) => {
  const home = store();
  const app = await launch(home);
  const { page } = app;
  await active(page, "file:1");
  await menu(page, "file:1", "Close");
  await expect(tab(page, "file:1")).toHaveCount(0);
  rmSync(join(home, "one.txt"));
  await page.keyboard.press("ControlOrMeta+Shift+t");
  await active(page, "file:1");
  const content = page.locator('[data-tab-content="file:1"]');
  await expect(content.getByRole("alert")).toBeVisible();
  await menu(page, "file:1", "Close");
  await tab(page, "file:2").click();
  await expect(page.locator('[data-tab-content="file:2"] .cm-content')).toContainText("Contents of two.txt");
  await app.quit();
});

test("WEB-06: the profile picker creates an isolated tab and Duplicate keeps its profile", async ({ launch }) => {
  const home = store();
  const server = await serve(home, { "/": "<title>Isolated view</title>" });
  try {
    const app = await launch(home);
    const { page } = app;
    await active(page, "file:1");
    await page.getByRole("button", { name: "Add panel surface" }).click();
    await page.getByRole("menuitem", { name: "Browser", exact: true }).hover();
    await page.getByRole("menuitem", { name: "Incognito", exact: true }).click();
    const browser = page.locator("[data-browser-tab]:visible");
    const address = browser.getByRole("textbox", { name: "Address" });
    await address.fill("http://127.0.0.1:" + server.port + "/");
    await address.press("Enter");
    await expect(browser).toHaveAttribute("data-browser-profile", "incognito");
    const source = page.locator('[data-tab^="browser:"][aria-selected="true"]');
    await expect(source).toContainText("Isolated view");
    await expect(browser.getByRole("button", { name: "Reload", exact: true })).toBeEnabled();
    const original = (await source.getAttribute("data-tab"))!;
    await menu(page, original, "Duplicate");
    await expect(page.locator('[data-tab^="browser:"]')).toHaveCount(2);
    await expect(tab(page, original)).toHaveAttribute("aria-selected", "false");
    await expect(tab(page, original)).toContainText("Isolated view");
    await expect(source).toContainText("Isolated view");
    await expect(browser).toHaveAttribute("data-browser-profile", "incognito");
    await app.quit();
  } finally {
    server.child.kill();
  }
});

test("WIN-55: close others keeps the active editor, and only the chat cannot be closed", async ({ launch }) => {
  const home = store();
  writeFileSync(
    join(home, ".agents", "app", "keybindings.json"),
    JSON.stringify({ "ade::CloseOtherTabs": "secondary-shift-u" }),
  );
  const app = await launch(home);
  const { page } = app;
  await tab(page, "file:2").click();
  await page.keyboard.press("ControlOrMeta+Shift+KeyU");
  await expect(page.locator('[data-dock="right"] [data-tab]')).toHaveCount(1);
  await active(page, "file:2");
  for (const key of ["chat", "file:2"]) {
    await tab(page, key).click();
    await page.keyboard.press("ControlOrMeta+w");
  }
  await expect(tab(page, "file:2")).toHaveCount(0);
  await expect(page.getByTestId("chat")).toBeVisible();
  await app.quit();
});

test("WIN-53: step and return to the recent editor without resetting its scroll or draft", async ({ launch }) => {
  const home = store();
  writeFileSync(join(home, "one.txt"), Array.from({ length: 500 }, (_, i) => "Row " + i).join("\n"));
  const app = await launch(home);
  const { page } = app;
  await widen(page);
  const editor = page.locator('[data-tab-content="file:1"] .cm-content');
  const scroller = page.locator('[data-tab-content="file:1"] .overflow-auto:has(> .cm-editor)');
  const scroll = () => scroller.evaluate((node) => node.scrollTop);
  // Set a known starting offset before editing. A wheel event may finish
  // before the test has attached its scrollend listener in another process.
  await scroller.evaluate((node) => node.scrollTo({ top: 1000, behavior: "instant" }));
  await expect.poll(scroll).toBe(1000);
  await scroller.click();
  await page.keyboard.type(" new draft");
  await expect(editor).toContainText("new draft");
  await tab(page, "file:1").click();
  const top = await scroll();
  await page.keyboard.press("ControlOrMeta+Shift+BracketRight");
  await active(page, "file:2");
  await page.keyboard.press("ControlOrMeta+Shift+BracketLeft");
  await active(page, "file:1");
  await tab(page, "file:3").click();
  await page.keyboard.press("Control+Tab");
  await active(page, "file:1");
  await expect(editor).toContainText("new draft");
  await expect.poll(scroll).toBe(top);
  await app.quit();
});

test("WIN-54: split down and drag to the edge preserve both editors", async ({ launch }) => {
  const home = store();
  writeFileSync(
    join(home, ".agents", "app", "keybindings.json"),
    JSON.stringify({ "ade::SplitDown": "secondary-shift-u" }),
  );
  const app = await launch(home);
  const { page } = app;
  await widen(page);
  const editor = (id: number) => page.locator('[data-tab-content="file:' + id + '"] .cm-content');
  for (const id of [1, 2]) {
    await tab(page, "file:" + id).click();
    await editor(id).click();
    await page.keyboard.type("draft" + id);
  }
  await tab(page, "file:2").click();
  await page.keyboard.press("ControlOrMeta+Shift+KeyU");
  const groups = page.locator('[data-dock="right"] [data-group]');
  await expect(groups).toHaveCount(2);
  await tab(page, "file:1").click();
  const source = (await tab(page, "file:1").boundingBox())!;
  const dest = (await groups
    .filter({ has: tab(page, "file:2") })
    .locator('[data-tab-content="file:2"]')
    .boundingBox())!;
  expect(dest.y).toBeGreaterThan(source.y);
  // By its name: the icon is the button that closes it.
  await page.mouse.move(source.x + source.width - 12, source.y + 10);
  await page.mouse.down();
  await page.mouse.move(dest.x + dest.width - 10, dest.y + dest.height / 2, { steps: 14 });
  await page.mouse.up();
  await expect(groups).toHaveCount(3);
  for (const id of [1, 2]) {
    await expect(editor(id)).toBeVisible();
    await expect(editor(id)).toContainText("draft" + id);
  }
  await app.quit();
});

test("WIN-52: Close selected tabs leaves the next file open and Close removes just that file", async ({ launch }) => {
  const app = await launch(store());
  const { page } = app;
  await active(page, "file:1");
  await tab(page, "file:2").click({ modifiers: ["Shift"] });
  await menu(page, "file:2", "Close selected tabs");
  await expect(page.locator('[data-tab^="file:"]')).toHaveCount(1);
  await menu(page, "file:3", "Close");
  await expect(page.locator('[data-tab^="file:"]')).toHaveCount(0);
  for (const key of ["files", "diff", "chat"]) await expect(tab(page, key)).toHaveCount(1);
  await app.quit();
});

test("WIN-49: Keep open pins the preview while a second file takes its place in Files", async ({ launch }) => {
  const home = store();
  writeFileSync(join(home, "pin.txt"), "Pinned contents");
  writeFileSync(join(home, "next.txt"), "Replacement contents");
  const app = await launch(home);
  const { page } = app;
  await tab(page, "files").click();
  const files = page.getByTestId("files");
  await files.getByRole("treeitem", { name: /pin\.txt/ }).click();
  await expect(files.locator(".cm-content")).toContainText("Pinned contents");
  await menu(page, "files", "Keep open");
  const pinned = page.locator('[data-tab^="file:"]').filter({ hasText: "pin.txt" });
  await expect(pinned).toHaveAttribute("aria-selected", "true");
  await tab(page, "files").click();
  await files.getByRole("treeitem", { name: /next\.txt/ }).click();
  await expect(files.locator(".cm-content")).toContainText("Replacement contents");
  await pinned.click();
  const key = await pinned.getAttribute("data-tab");
  await expect(page.locator(`[data-tab-content="${key}"] .cm-content`)).toContainText("Pinned contents");
  await app.quit();
});

test("WIN-41, WIN-49: a renamed device and a fresh browser reopen in reverse order at the saved URL", async ({
  launch,
}) => {
  const home = store();
  const server = await serve(home, {
    "/saved": `<script>document.title = sessionStorage.seen ? 'Reused session' : 'Fresh session'; sessionStorage.seen = 'yes';</script>`,
  });
  try {
    const app = await launch(home, { AGENT_FEATURE_FLAGS: "phones" });
    const { page } = app;
    await active(page, "file:1");
    const add = page.getByRole("button", { name: "Add panel surface" });
    await add.click();
    await page.getByRole("menuitem", { name: "Device", exact: true }).click();
    await menu(page, "device", "Rename");
    const input = page.getByRole("textbox", { name: "Device tab name" });
    await input.fill("Test screen");
    await input.press("Enter");
    await expect(tab(page, "device")).toContainText("Test screen");
    await tab(page, "device").click();
    await page.keyboard.press("ControlOrMeta+w");
    await expect(tab(page, "device")).toHaveCount(0);
    await add.click();
    await page.getByRole("menuitem", { name: "Browser", exact: true }).hover();
    await page.getByRole("menuitem", { name: "Incognito", exact: true }).click();
    const browser = page.locator("[data-browser-tab]:visible");
    const address = browser.getByRole("textbox", { name: "Address" });
    const url = "http://127.0.0.1:" + server.port + "/saved#here";
    await address.fill(url);
    await address.press("Enter");
    const source = page.locator('[data-tab^="browser:"][aria-selected="true"]');
    await expect(source).toContainText("Fresh session");
    await expect(browser).toHaveAttribute("data-browser-location", url);
    await menu(page, (await source.getAttribute("data-tab"))!, "Close");
    await expect(browser).toHaveCount(0);
    await page.keyboard.press("ControlOrMeta+Shift+t");
    await expect(browser).toHaveAttribute("data-browser-profile", "incognito");
    await expect(browser).toHaveAttribute("data-browser-location", url);
    await expect(source).toContainText("Fresh session");
    await expect(tab(page, "device")).toHaveCount(0);
    await source.click();
    await page.keyboard.press("ControlOrMeta+Shift+t");
    await active(page, "device");
    await expect(tab(page, "device")).toContainText("Test screen");
    await app.quit();
  } finally {
    server.child.kill();
  }
});

test("WIN-45: Terminal from the panel menu opens a shell in the right dock for the active conversation", async ({
  launch,
}) => {
  const app = await launch(store(), process.platform === "win32" ? {} : { SHELL: "/bin/sh" }, { inheritEnv: false });
  const { page } = app;
  await active(page, "file:1");
  await page.keyboard.press("ControlOrMeta+t");
  await page.getByRole("menuitem", { name: "Terminal", exact: true }).click();
  const tab = page.locator('[data-dock="right"] [data-tab^="terminal:owner-"]');
  await expect(tab).toHaveAttribute("aria-selected", "true");
  const shell = page.locator('[data-terminal^="owner-"]:visible');
  await shell.click();
  await expect(shell.locator(".xterm-helper-textarea")).toBeFocused();
  if (process.platform !== "win32") {
    await page.keyboard.type("printf '\\033]2;panel shell\\a'\n");
    await expect(tab).toHaveText("panel shell");
  }
  await app.quit();
});
