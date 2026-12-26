import { existsSync, mkdirSync, readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, newHome, seedIndex, test } from "./app";

const mod = process.platform === "darwin" ? "Meta+" : "Control+Shift+";

async function screenText(page: Page) {
  await page.locator("[data-terminal]:visible").click();
  await page.keyboard.press(mod + "a");
  await page.keyboard.press(mod + "c");
  return page.evaluate(() => navigator.clipboard.readText());
}

test("TERM-04: a terminal shows its old output after a quit and after a crash, above a new shell in the same folder", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "Uses a POSIX login shell");
  const home = newHome();
  const cwd = join(home, "work");
  mkdirSync(cwd);
  seedIndex(home, [{ id: "first", title: "First", cwd, updated: 1, command: [] }]);
  const kept = join(home, ".agents", "app", "terminal-tabs");
  const open = async () => {
    const app = await launch(home, { SHELL: "/bin/sh" }, { inheritEnv: false });
    await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "first");
    return app;
  };
  const pid = async (page: Page, file: string) => {
    await page.locator("[data-terminal]:visible").click();
    await page.keyboard.type(`echo $$ > ${file}\n`);
    await expect.poll(() => existsSync(join(cwd, file)) && readFileSync(join(cwd, file), "utf8")).toMatch(/^\d+\n$/);
    return readFileSync(join(cwd, file), "utf8");
  };

  let app = await open();
  await app.page.keyboard.press("ControlOrMeta+j");
  const terminal = app.page.locator("[data-terminal]:visible");
  await expect(terminal.locator(".xterm-helper-textarea")).toBeFocused();
  const id = await terminal.getAttribute("data-terminal");
  await app.page.keyboard.type("printf 'before-%s\\n\\033]52;c;b2xk\\a\\033]2;old title\\a' quit\n");
  await expect(app.page.locator('[data-tab^="terminal:"]')).toHaveText("old title");
  const first = await pid(app.page, "first");
  await expect.poll(() => app.page.evaluate(() => navigator.clipboard.readText())).toBe("old");
  expect(readdirSync(kept)).toEqual([`${id}.log`]);
  expect(statSync(join(kept, `${id}.log`)).mode & 0o777).toBe(0o600);
  expect(statSync(kept).mode & 0o777).toBe(0o700);
  expect(await app.quit()).toBe(0);

  app = await open();
  await expect(app.page.locator("[data-terminal]:visible")).toHaveAttribute("data-terminal", id!);
  await app.page.evaluate(() => navigator.clipboard.writeText("untouched"));
  expect(await pid(app.page, "second")).not.toBe(first);
  expect(await app.page.evaluate(() => navigator.clipboard.readText())).toBe("untouched");
  await expect(app.page.locator('[data-tab^="terminal:"]')).not.toHaveText("old title");
  const text = await screenText(app.page);
  expect(text.match(/before-quit/g)).toHaveLength(1);
  expect(text.indexOf("Restored after a restart")).toBeGreaterThan(text.indexOf("before-quit"));
  expect(text.indexOf("> second")).toBeGreaterThan(text.indexOf("Restored after a restart"));

  // A full-screen program dies with the app: its screen, mouse reports and keys must not reach the next shell.
  await app.page.keyboard.type(
    "printf 'before-%s\\n\\033[?1049h\\033[?1003h\\033[?1006h\\033[>1uFU%s\\033]2;busy\\a' crash LL; cat\n",
  );
  await expect(app.page.locator('[data-tab^="terminal:"]')).toHaveText("busy");
  const died = new Promise((resolve) => app.process.once("exit", resolve));
  app.process.kill("SIGKILL");
  await died;

  app = await open();
  const shell = app.page.locator("[data-terminal]:visible");
  await expect(shell).toHaveAttribute("data-terminal", id!);
  await shell.hover();
  await shell.click();
  await app.page.keyboard.type("echo still-typed > third");
  await app.page.keyboard.press("Shift+Enter");
  await expect
    .poll(() => existsSync(join(cwd, "third")) && readFileSync(join(cwd, "third"), "utf8"))
    .toBe("still-typed\n");
  const again = await screenText(app.page);
  expect(again).toContain("before-quit");
  expect(again).toContain("before-crash");
  expect(again).not.toContain("FULL");

  await app.page.locator('[data-tab^="terminal:"]').click({ button: "right" });
  await app.page.getByRole("menuitem", { name: "Close", exact: true }).click();
  const dialog = app.page.getByRole("dialog", { name: "Close this terminal?" });
  await dialog.getByRole("button", { name: "Close terminal" }).click();
  await expect.poll(() => readdirSync(kept)).toEqual([]);
  expect(await app.quit()).toBe(0);
});

test("TERM-04: ConPTY's start leaves the restored output on the screen", async ({ launch }) => {
  test.skip(process.platform !== "win32", "The test above covers a POSIX shell");
  const home = newHome();
  seedIndex(home, [{ id: "first", title: "First", cwd: home, updated: 1, command: [] }]);
  // cmd.exe drops the caret, so only the output of the command matches.
  const run = async (page: Page, words: string) => {
    await page.locator("[data-terminal]:visible").click();
    await page.keyboard.type(`echo ${words.replace("-", "-^")}\n`);
    await expect.poll(() => screenText(page)).toContain(words);
  };
  let app = await launch(home);
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "first");
  await app.page.keyboard.press("ControlOrMeta+j");
  await expect(app.page.locator("[data-terminal]:visible .xterm-helper-textarea")).toBeFocused();
  await run(app.page, "before-quit");
  expect(await app.quit()).toBe(0);

  app = await launch(home);
  await run(app.page, "after-start");
  const text = await screenText(app.page);
  const order = ["before-quit", "Restored after a restart", "after-start"].map((part) => text.indexOf(part));
  expect(order[0]).toBeGreaterThan(-1);
  expect(order).toEqual(order.toSorted((a, b) => a - b));
  expect(await app.quit()).toBe(0);
});
