import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, newHome, seedIndex, test } from "./app";

async function appearance(page: Page, settings: Record<string, unknown>) {
  await page.evaluate((settings) => {
    localStorage.setItem("agent.appearance.v1", JSON.stringify({ version: 1, settings, themes: [] }));
    window.dispatchEvent(new StorageEvent("storage", { key: "agent.appearance.v1" }));
  }, settings);
}

test("TERM-08: a terminal takes the colors and font of the user's Ghostty until the app has its own", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "Uses a POSIX shell and stty, and Ghostty has no Windows version");
  const home = newHome();
  const config = join(home, ".config", "ghostty");
  mkdirSync(join(config, "themes"), { recursive: true });
  writeFileSync(join(config, "themes", "Day"), "background = #fdf6e3\nforeground = #657b83\npalette = 1=#dc322f\n");
  writeFileSync(join(config, "themes", "Night"), "background = #002b36\nforeground = #839496\npalette = 1=#dc322f\n");
  writeFileSync(join(config, "config"), "theme = light:Day,dark:Night\nfont-size = 26\ncursor-color = #111111\n");
  writeFileSync(join(config, "config.ghostty"), "palette = 1=#aa0011\npalette = 17=#000022\ncursor-color = #ff8800\n");
  seedIndex(home, [{ id: "look", title: "Look", cwd: home, updated: 1, command: [] }]);
  const app = await launch(home, { SHELL: "/bin/sh" }, { inheritEnv: false });
  const { page } = app;
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "look");
  await appearance(page, { scheme: "dark" });
  await page.keyboard.press("ControlOrMeta+j");
  const terminal = page.locator("[data-terminal]:visible");
  await expect(terminal.locator(".xterm-helper-textarea")).toBeFocused();

  // The terminal answers a program that asks for a color with the one it draws.
  let asked = 0;
  const colors = async () => {
    const file = `colors-${++asked}`;
    await page.keyboard.type(
      `stty size > size-${asked}; stty raw -echo min 0 time 10; printf '\\033]4;1;?\\a\\033]4;17;?\\a\\033]10;?\\a\\033]11;?\\a\\033]12;?\\a'; cat > ${file}; stty sane; touch done-${asked}\n`,
    );
    await expect.poll(() => existsSync(join(home, `done-${asked}`))).toBe(true);
    const answers = readFileSync(join(home, file), "utf8");
    return {
      colors: [...answers.matchAll(/rgb:(..)..\/(..)..\/(..)../g)].map(([, ...rgb]) => `#${rgb.join("")}`),
      columns: Number(readFileSync(join(home, `size-${asked}`), "utf8").split(" ")[1]),
    };
  };
  const night = await colors();
  expect(night.colors).toEqual(["#aa0011", "#000022", "#839496", "#002b36", "#ff8800"]);
  await expect(terminal.locator(".xterm-screen")).toHaveAttribute("data-background", "#002b36");
  await appearance(page, { scheme: "light" });
  expect((await colors()).colors).toEqual(["#aa0011", "#000022", "#657b83", "#fdf6e3", "#ff8800"]);

  await appearance(page, { scheme: "dark", darkTheme: "ocean" });
  const ocean = await colors();
  expect(ocean.colors[0]).not.toBe("#aa0011");
  expect(ocean.colors[3]).not.toBe("#002b36");
  await expect(terminal.locator(".xterm-screen")).not.toHaveAttribute("data-background", "#002b36");
  expect(ocean.columns).toBe(night.columns);
  await appearance(page, { scheme: "dark", separateFonts: true, fontSizeTerminal: 13 });
  const own = await colors();
  expect(own.columns).toBeGreaterThan(night.columns * 1.8);
  expect(own.colors[3]).toBe("#002b36");
  expect(await app.quit()).toBe(0);
});
