import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "./app";
import { desktopHome, FAST, front } from "./desktop-fixtures";

test("WIN-07: Paste as Text types the clipboard's line into the terminal and does not run it", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "the fixture uses a POSIX shell");
  const home = desktopHome();
  const app = await launch(home, { ...FAST, SHELL: "/bin/sh" }, { inheritEnv: false });
  const { page } = app;
  await front(page, "a");
  await page.keyboard.press("ControlOrMeta+j");
  const input = page.locator("[data-terminal]:visible .xterm-helper-textarea");
  await expect(input).toBeFocused();
  const marker = join(home, "paste-proof");
  await page.evaluate(() => navigator.clipboard.writeText("echo typed > paste-proof"));
  await page.keyboard.press("ControlOrMeta+Shift+v");
  // The line is typed, not run.
  await expect(page.locator("[data-terminal]:visible")).toContainText("echo typed > paste-proof");
  expect(existsSync(marker)).toBe(false);
  await page.keyboard.press("Enter");
  await expect.poll(() => existsSync(marker) && readFileSync(marker, "utf8").trim()).toBe("typed");
  await app.quit();
});
