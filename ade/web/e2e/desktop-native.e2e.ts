import { execFileSync } from "node:child_process";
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
      ax("key", "34", "cmd", "alt");
      await expect.poll(windows).toHaveLength(2);
      ax("press", "View", "Toggle Developer Tools");
      await expect.poll(windows).toHaveLength(1);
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
