import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, newHome, poppedTab, seedIndex, test, withPopup } from "./app";

// Writes every byte the terminal sends to `keys`. The protocol goes on with the file `on` and off with `off`.
const PROGRAM =
  "stty raw -echo; (until [ -e on ]; do sleep 0.05; done; printf '\\033[>3u\\033[?u'; until [ -e off ]; do sleep 0.05; done; printf '\\033[<u\\033[?u') & touch ready; cat > keys";

test("TERM-09: a program that asks for the kitty keyboard gets every chord, and typing, pasting and shortcuts stay", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "Uses a POSIX shell and stty");
  const mac = process.platform === "darwin";
  const home = newHome();
  seedIndex(home, [{ id: "keys", title: "Keys", cwd: home, updated: 1, command: [] }]);
  const app = await launch(home, { SHELL: "/bin/sh" }, { inheritEnv: false });
  const { page } = app;
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "keys");
  await page.keyboard.press("ControlOrMeta+j");
  await expect(page.locator("[data-terminal]:visible .xterm-helper-textarea")).toBeFocused();
  await page.keyboard.type(PROGRAM + "\n");
  await expect.poll(() => existsSync(join(home, "ready"))).toBe(true);
  let sent = "";
  const expectSent = async (bytes: string) => {
    sent += bytes;
    await expect.poll(() => existsSync(join(home, "keys")) && readFileSync(join(home, "keys"), "utf8")).toBe(sent);
  };
  const press = async (key: string, bytes: string) => {
    await page.keyboard.press(key);
    await expectSent(bytes);
  };

  await press("Shift+Enter", "\r");
  await press("Control+i", "\t");
  writeFileSync(join(home, "on"), "");
  await expectSent("\x1b[?3u");
  await press("Shift+Enter", "\x1b[13;2u");
  await press("Enter", "\r");
  await press("Control+i", "\x1b[105;5u\x1b[105;5:3u");
  await press("Tab", "\t");
  await press("Escape", "\x1b[27u\x1b[27;1:3u");
  await press("a", "a\x1b[97;1:3u");
  await page.keyboard.down("ArrowUp");
  await page.keyboard.down("ArrowUp");
  await page.keyboard.up("ArrowUp");
  await expectSent("\x1b[A\x1b[1;1:2A\x1b[1;1:3A");

  const input = await page.context().newCDPSession(page);
  await input.send("Input.imeSetComposition", { text: "´", selectionStart: 1, selectionEnd: 1 });
  await input.send("Input.insertText", { text: "é" });
  await input.send("Input.imeSetComposition", { text: "하", selectionStart: 1, selectionEnd: 1 });
  await input.send("Input.insertText", { text: "한" });
  await input.detach();
  await expectSent("é한");
  if (mac) {
    // Option types on a Mac: Option+S on the Polish layout.
    await page.keyboard.insertText("ś");
    await expectSent("ś");
    await page.evaluate(() => navigator.clipboard.writeText("wklejone"));
    await press("Meta+v", "wklejone");
    // The page scrolls and nothing reaches the program, which the next key shows.
    await page.keyboard.press("Shift+PageUp");
    await press("Tab", "\t");
  }

  // The view in a window of its own speaks the protocol its program already asked for.
  await page.keyboard.press("Control+Shift+Backquote");
  const target = await poppedTab(app.port, "terminal", 2);
  const before = readFileSync(join(home, "keys"), "utf8");
  await withPopup(app.port, target, async (popup) => {
    // No click: before the terminal fills its new window, one lands beside it and takes the focus away.
    await expect(popup.locator("[data-terminal] .xterm-helper-textarea")).toBeFocused();
    await popup.keyboard.press("Shift+Enter");
    sent = before;
    await expectSent("\x1b[13;2u");
  });
  await expect(page.locator("[data-terminal]:visible")).toHaveCount(1);

  sent = readFileSync(join(home, "keys"), "utf8");
  writeFileSync(join(home, "off"), "");
  await expectSent("\x1b[?0u");
  await page.locator("[data-terminal]").click();
  await press("Shift+Enter", "\r");
  expect(await app.quit()).toBe(0);
});
