import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "./app";
import { desktopHome, desktopState, FAST, front } from "./desktop-fixtures";

test("WIN-07: Paste as Text in a terminal waits for the paste event and never reads the clipboard itself", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "the fixture uses a POSIX shell");
  const home = desktopHome();
  const app = await launch(home, { ...FAST, SHELL: "/bin/sh", ADE_DESKTOP_FAKE_PASTE: "count" }, { inheritEnv: false });
  const { page } = app;
  await front(page, "a");
  await page.keyboard.press("ControlOrMeta+j");
  const input = page.locator("[data-terminal]:visible .xterm-helper-textarea");
  await expect(input).toBeFocused();
  const calls = await page.evaluateHandle(() => {
    const calls: string[] = [];
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: {
        readText: async () => {
          calls.push("readText");
          return "";
        },
        read: async () => {
          calls.push("read");
          return [];
        },
      },
    });
    window.addEventListener("agent:paste-as-text", () => calls.push("requested"), { capture: true });
    window.addEventListener("paste", () => calls.push("paste"), { capture: true });
    return calls;
  });
  const marker = join(home, "paste-proof");
  await page.keyboard.press("ControlOrMeta+Shift+v");
  await expect.poll(async () => (await desktopState(page)).text_pastes).toBe(1);
  expect(await calls.jsonValue()).toEqual(["requested"]);
  expect(existsSync(marker)).toBe(false);
  await input.evaluate((node) => {
    const clipboardData = new DataTransfer();
    clipboardData.setData("text/plain", "echo typed > paste-proof");
    node.dispatchEvent(new ClipboardEvent("paste", { bubbles: true, cancelable: true, clipboardData }));
  });
  await page.keyboard.press("Enter");
  await expect.poll(() => existsSync(marker) && readFileSync(marker, "utf8").trim()).toBe("typed");
  expect(await calls.jsonValue()).toEqual(["requested", "paste"]);
  await calls.dispose();
  await app.quit();
});
