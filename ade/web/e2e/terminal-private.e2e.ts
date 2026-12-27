import { existsSync } from "node:fs";
import { join } from "node:path";
import { expect, openExisting, test } from "./serve-fixture";

test("TERM-04: a private CLI session leaves no terminal output on the disk", async ({ shared }) => {
  test.skip(process.platform === "win32", "Uses a POSIX login shell");
  shared.startCLI({ noSession: true });
  const server = await shared.attach();
  expect(server.observer.lines.find((line) => line.session)?.private).toBe(true);
  // fish puts a title of its own over "printed" at the next prompt.
  shared.env.SHELL = "/bin/sh";
  const app = await shared.open();
  const { page } = app;
  await openExisting(page, server.session, "Running");
  await expect(page.getByRole("button", { name: "Thread actions for Private session" })).toBeVisible();
  const shell = page.locator("[data-terminal]:visible .xterm-helper-textarea");
  await page.keyboard.press("ControlOrMeta+j");
  await expect(shell).toBeFocused();
  await page.keyboard.type("printf 'keep-%s\\n' sample; seq 1 200; printf '\\033]2;printed\\a'\n");
  await expect(page.locator('[data-tab^="terminal:"]')).toHaveText("printed");
  await page.keyboard.press("ControlOrMeta+j");
  await expect(shell).toHaveCount(0);
  await page.keyboard.press("ControlOrMeta+j");
  await expect(shell).toBeFocused();
  await page.keyboard.press(process.platform === "darwin" ? "Meta+f" : "Control+Shift+f");
  await page.getByRole("textbox", { name: "Find in terminal" }).fill("keep-sample");
  await expect(page.getByRole("search")).toContainText("1 of 1");
  expect(existsSync(join(shared.home, ".agents", "app", "terminal-tabs"))).toBe(false);
  expect(await app.quit()).toBe(0);
});
