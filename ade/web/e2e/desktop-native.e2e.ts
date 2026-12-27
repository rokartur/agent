import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "./app";
import { desktopHome, desktopState, FAST, front } from "./desktop-fixtures";

type WindowState = { minimized: boolean; fullscreen: boolean; width: number; height: number };

test("WIN-03 native macOS window actions target only the test app", async ({ launch }) => {
  const helper = process.env.ADE_TEST_NATIVE_MENU;
  test.skip(process.platform !== "darwin" || !helper, "Requires desktop-native.swift and macOS Accessibility");
  const app = await launch(desktopHome(), FAST);
  const ax = (...args: string[]) =>
    execFileSync(helper!, [String(app.process.pid), ...args], { encoding: "utf8", timeout: 5000 });
  const windows = () => JSON.parse(ax("windows")) as WindowState[];
  const size = () => windows().map(({ width, height }) => [width, height]);
  try {
    await front(app.page, "a");
    ax("activate");
    await expect.poll(windows).toHaveLength(1);
    const menu = JSON.parse(ax("menu")) as { title: string; rows: { title: string; key?: string }[] }[];
    const view = menu.find((item) => item.title === "View")!.rows;
    const key = (name: string) => view.find((row) => row.title === name)?.key?.toLowerCase();
    expect(key("Reload")).toBe("cmd+r");
    expect(key("Force Reload")).toBe("shift+cmd+r");
    if ((await desktopState(app.page)).devtools) {
      expect(key("Toggle Developer Tools")).toBe("alt+cmd+i");
      // The engine's inspector stands in the window itself, beside what it inspects.
      const width = async () => (await app.page.locator("main#workspace").boundingBox())!.width;
      const whole = await width();
      ax("key", "34", "cmd", "alt");
      await expect.poll(width).toBeLessThan(whole - 100);
      ax("press", "View", "Toggle Developer Tools");
      await expect.poll(width).toBe(whole);
    }
    const original = size();
    ax("press", "Window", "Zoom");
    await expect.poll(size).not.toEqual(original);
    ax("press", "Window", "Zoom");
    await expect.poll(size).toEqual(original);
    ax("press", "Window", "Bring All to Front");
    await expect.poll(windows).toHaveLength(1);
    for (const fullscreen of [true, false]) {
      ax("press", "View", "Toggle Full Screen");
      await expect.poll(() => windows()[0]?.fullscreen, { timeout: 10000 }).toBe(fullscreen);
      if (fullscreen) await expect.poll(size).not.toEqual(original);
      else await expect.poll(size).toEqual(original);
    }
    ax("press", "Window", "Minimize");
    await expect.poll(() => windows()[0]?.minimized).toBe(true);
  } finally {
    await app.quit();
  }
});

// The keymap hears a key first, then the menu bar, which shows the same one.
test("a key the menu bar shows runs its command once, and none when the file editor keeps it", async ({ launch }) => {
  const helper = process.env.ADE_TEST_NATIVE_MENU;
  test.skip(process.platform !== "darwin" || !helper, "Requires desktop-native.swift and macOS Accessibility");
  const home = desktopHome();
  mkdirSync(join(home, ".agents", "app"), { recursive: true });
  writeFileSync(
    join(home, ".agents", "app", "keybindings.json"),
    JSON.stringify([
      { key: "mod+shift+u", command: "desktop::ZoomIn" },
      // A rule that fits everywhere is asked before the editor, which then never sees the key.
      { key: "mod+d", command: "desktop::ZoomOut", when: "!editorFocus" },
    ]),
  );
  writeFileSync(join(home, "words.txt"), "one two\none\n");
  const app = await launch(home, FAST);
  const { page } = app;
  const ax = (...args: string[]) => execFileSync(helper!, [String(app.process.pid), ...args], { timeout: 5000 });
  const zoom = async () => (await desktopState(page)).zoom;
  // Long enough for a second run to show.
  const settled = async (level: number) => {
    await expect.poll(zoom).toBe(level);
    await page.waitForTimeout(500);
    expect(await zoom()).toBe(level);
  };
  const [U, D] = ["32", "2"];
  try {
    await front(page, "a");
    ax("activate");
    ax("key", U, "cmd", "shift");
    await settled(0.5);
    ax("press", "View", "Zoom In");
    await settled(1);
    ax("key", D, "cmd");
    await settled(0.5);
    await page.keyboard.press("ControlOrMeta+p");
    await page.keyboard.type("words.txt");
    await expect(page.getByRole("option", { name: /words\.txt/ })).toBeVisible();
    await page.keyboard.press("Enter");
    const files = page.getByTestId("files");
    await files.locator(".cm-line").first().getByText("one").dblclick();
    await expect(files.locator(".cm-selectionBackground")).toHaveCount(1);
    ax("key", D, "cmd");
    await expect(files.locator(".cm-selectionBackground")).toHaveCount(2);
    await settled(0.5);
  } finally {
    await app.quit();
  }
});
