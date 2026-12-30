import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, newHome, seedIndex, test } from "./app";

const command = [process.env.ADE_APP!, "--fake-agent"];
const panel = (page: Page) => page.locator('[data-dock="right"]');
const tabs = (page: Page) => panel(page).getByRole("tab");
const launcher = (page: Page) => page.getByRole("group", { name: "Open a surface" });

function repository(home: string) {
  const repo = join(home, "work");
  mkdirSync(repo, { recursive: true });
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=T", "-c", "user.email=t@example.com", ...args], { cwd: repo });
  git("init", "-qb", "main");
  writeFileSync(join(repo, "README.md"), "one\n");
  git("add", ".");
  git("commit", "-qm", "init");
  writeFileSync(join(repo, "README.md"), "two\n");
  return repo;
}

async function openPanel(page: Page) {
  const toggle = page.getByRole("button", { name: "Right panel", exact: true });
  await expect(toggle).toBeVisible();
  if ((await toggle.getAttribute("aria-pressed")) !== "true") await toggle.click();
  // The button's tooltip lies over the panel's toolbar while the pointer is on it.
  await page.mouse.move(500, 300);
  await expect(panel(page)).toBeVisible();
}

test("the empty panel opens a surface by its letter and by a click, and closes with its last tab", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [{ id: "a", title: "First", cwd: repository(home), updated: 1, command }]);
  const app = await launch(home, { SHELL: "/bin/sh" });
  const { page } = app;
  await openPanel(page);
  await expect(launcher(page)).toBeVisible();
  await expect(tabs(page)).toHaveCount(0);

  await page.keyboard.press("f");
  await expect(page.locator('[data-tab="files"]')).toHaveAttribute("aria-selected", "true");
  await page.locator('[data-tab="files"]').hover();
  await panel(page).getByRole("button", { name: "Close Files" }).click();
  await expect(panel(page)).toHaveCount(0);

  await openPanel(page);
  await launcher(page).getByRole("button", { name: "Subagents", exact: true }).click();
  await expect(page.locator('[data-tab="subagents:a"]')).toBeVisible();
  await page.keyboard.press("ControlOrMeta+w");
  await expect(panel(page)).toHaveCount(0);

  await openPanel(page);
  const composer = page.getByRole("textbox", { name: "Message", exact: true });
  await composer.click();
  await page.keyboard.type("bdf");
  await expect(composer).toHaveValue("bdf");
  await expect(tabs(page)).toHaveCount(0);
  await app.quit();
});

test("each thread keeps a panel of its own, also over a restart", async ({ launch }) => {
  const home = newHome();
  const cwd = repository(home);
  seedIndex(home, [
    { id: "a", title: "First", cwd, updated: 2, command },
    { id: "b", title: "Second", cwd, updated: 1, command },
  ]);
  const app = await launch(home, { SHELL: "/bin/sh" });
  const { page } = app;
  const chat = page.getByTestId("chat");
  const show = async (id: string) => {
    await page.locator(`[data-session="${id}"]`).click();
    await expect(chat).toHaveAttribute("data-thread", id);
  };
  await show("a");
  await openPanel(page);
  await page.keyboard.press("t");
  await expect(tabs(page)).toHaveCount(1);
  const terminal = panel(page).locator(".xterm-screen");
  await terminal.click();
  // The line as it is typed does not say kept-42, only what it prints does.
  await page.keyboard.type(process.platform === "win32" ? "echo kept^-42" : "echo kept-$((40+2))");
  await page.keyboard.press("Enter");
  await expect(terminal).toContainText("kept-42");

  await show("b");
  await expect(panel(page)).toHaveCount(0);
  await openPanel(page);
  await expect(launcher(page)).toBeVisible();
  await page.keyboard.press("d");
  await expect(page.locator('[data-tab="diff"]')).toBeVisible();
  await expect(tabs(page)).toHaveCount(1);

  await show("a");
  await expect(page.locator('[data-tab="diff"]')).toHaveCount(0);
  await expect(terminal).toContainText("kept-42");

  await page.reload();
  await expect(chat).toHaveAttribute("data-thread", "a");
  await expect(page.locator('[data-tab="diff"]')).toHaveCount(0);
  await show("b");
  await expect(page.locator('[data-tab="diff"]')).toBeVisible();
  await expect(tabs(page)).toHaveCount(1);
  await app.quit();
});

test("the diff keeps its layout, wrapping and file tree in one row above the files", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [{ id: "a", title: "First", cwd: repository(home), updated: 1, command }]);
  const app = await launch(home, { SHELL: "/bin/sh" });
  const { page } = app;
  await openPanel(page);
  await page.keyboard.press("d");
  const diff = page.getByTestId("diff");
  await expect(diff).toContainText("README.md");
  await diff.getByRole("button", { name: "Split diff view" }).click();
  await expect(diff.getByRole("button", { name: "Split diff view" })).toHaveAttribute("aria-pressed", "true");
  await diff.getByRole("button", { name: "Enable diff line wrapping" }).click();
  await expect(diff.getByRole("button", { name: "Disable diff line wrapping" })).toBeVisible();
  const files = diff.getByRole("button", { name: "Stage all", exact: true });
  await expect(files).toHaveCount(0);
  await diff.getByRole("button", { name: "Show file tree" }).click();
  await expect(files).toBeVisible();
  await diff.getByRole("button", { name: "Hide file tree" }).click();
  await expect(files).toHaveCount(0);
  await app.quit();
});

test("the commit bar's controls are as high as each other and commit the chosen files", async ({ launch }) => {
  const home = newHome();
  const repo = repository(home);
  execFileSync("git", ["switch", "-qc", "feature"], { cwd: repo });
  execFileSync("git", ["config", "user.name", "T"], { cwd: repo });
  execFileSync("git", ["config", "user.email", "t@example.com"], { cwd: repo });
  seedIndex(home, [{ id: "a", title: "First", cwd: repo, updated: 1, command }]);
  const app = await launch(home, { SHELL: "/bin/sh" });
  const { page } = app;
  await openPanel(page);
  await page.keyboard.press("d");
  const bar = page.getByTestId("review-commit-bar");
  const message = bar.getByRole("textbox", { name: "Commit message" });
  const scope = bar.getByRole("combobox", { name: "Commit scope" });
  const commit = bar.getByRole("button", { name: "Commit all (1)" });
  await expect(commit).toBeVisible();
  const heights = [bar.locator("[data-field]"), scope, commit].map(async (part) => (await part.boundingBox())!.height);
  expect(await Promise.all(heights)).toEqual([32, 32, 32]);

  await scope.click();
  await page.getByRole("option", { name: "Selected files (0)" }).click();
  await bar.getByRole("checkbox", { name: "README.md" }).click();
  await message.fill("Say two");
  await bar.getByRole("button", { name: "Commit selected (1)" }).click();
  await expect(page.getByTestId("review-commit-success")).toContainText("Say two");
  expect(execFileSync("git", ["log", "-1", "--format=%s"], { cwd: repo, encoding: "utf8" }).trim()).toBe("Say two");
  await app.quit();
});

test("a tab opened past the end of the strip is shown whole, with the plus after it", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [{ id: "a", title: "First", cwd: repository(home), updated: 1, command }]);
  const app = await launch(home, { SHELL: "/bin/sh" });
  const { page } = app;
  await openPanel(page);
  const add = page.getByRole("button", { name: "Add panel surface" });
  for (const name of ["Files", "Diff", "Linked items", "Subagents", "Browser"]) {
    await add.click();
    await page.getByRole("menuitem", { name, exact: true }).click();
  }
  await expect(tabs(page)).toHaveCount(5);
  const end = async () => {
    const [plus, left] = [
      await add.boundingBox(),
      await page.getByRole("button", { name: "Scroll tabs left" }).boundingBox(),
    ];
    return plus && left ? left.x - (plus.x + plus.width) : -1;
  };
  await expect.poll(end).toBeGreaterThanOrEqual(0);
  await app.quit();
});

test("a pull request is linked by hand from the linked items", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [{ id: "a", title: "First", cwd: repository(home), updated: 1, command }]);
  const app = await launch(home, { SHELL: "/bin/sh" });
  const { page } = app;
  await openPanel(page);
  await page.keyboard.press("l");
  const surface = page.locator('[data-tab-content="linked_items:a"]');
  await expect(surface).toContainText("No linked pull requests");
  await surface.getByRole("button", { name: "Link pull request" }).click();
  const dialog = page.getByRole("dialog", { name: "Link pull request" });
  const link = dialog.getByRole("button", { name: "Link", exact: true });
  await expect(link).toBeDisabled();
  await page.keyboard.type("main");
  await expect(dialog).toContainText("Use a pull request URL, 123, or #123.");
  await expect(link).toBeDisabled();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.type("#7");
  await link.click();
  await expect(dialog).toHaveCount(0);
  await expect(surface.locator('[data-link="pr-7"]')).toBeVisible();
  await app.quit();
});
