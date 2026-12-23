// Run only on a disposable X display. This test takes ownership of PRIMARY.
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "./app";
import { composer, desktopHome, desktopState, FAST, front } from "./desktop-fixtures";

test.skip(
  process.platform !== "linux" || process.env.ADE_TEST_ISOLATED_X11 !== "1",
  "Requires an isolated Xvfb display with xclip and GNOME's settings schemas",
);

function primary(text: string) {
  execFileSync("xclip", ["-selection", "primary", "-in"], { input: text, stdio: ["pipe", "ignore", "ignore"] });
  expect(execFileSync("xclip", ["-selection", "primary", "-out"], { encoding: "utf8", timeout: 2000 })).toBe(text);
}

test("WIN-08: middle click pastes X11 PRIMARY into the composer and terminal", async ({ launch }) => {
  const home = desktopHome();
  // Nothing here turns the paste off, which the app finds out itself.
  const app = await launch(home, { ...FAST, SHELL: "/bin/sh", XDG_CURRENT_DESKTOP: "" });
  const { page } = app;
  try {
    await front(page, "a");
    expect((await desktopState(page)).primary_paste).toBe(true);
    await composer(page).click();
    primary("Primary text ąę");
    await composer(page).click({ button: "middle" });
    await expect(composer(page)).toHaveValue("Primary text ąę");
    await page.keyboard.press("Control+j");
    const term = page.locator("[data-terminal]:visible .xterm");
    await expect(term.locator(".xterm-helper-textarea")).toBeFocused();
    const marker = join(home, "primary-proof");
    primary("echo middle > primary-proof");
    await term.click({ button: "middle" });
    await page.keyboard.press("Enter");
    await expect.poll(() => existsSync(marker) && readFileSync(marker, "utf8").trim()).toBe("middle");
  } finally {
    await app.quit();
  }
});

test("WIN-08: with primary paste off in GNOME's settings a middle click leaves both editors alone", async ({
  launch,
}) => {
  const home = desktopHome();
  // GNOME's own setting, kept in a file of the test's home.
  const settings = join(home, ".config", "glib-2.0", "settings");
  mkdirSync(settings, { recursive: true });
  writeFileSync(join(settings, "keyfile"), "[org/gnome/desktop/interface]\ngtk-enable-primary-paste=false\n");
  const app = await launch(home, {
    ...FAST,
    SHELL: "/bin/sh",
    XDG_CURRENT_DESKTOP: "GNOME",
    XDG_CONFIG_HOME: join(home, ".config"),
    GSETTINGS_BACKEND: "keyfile",
  });
  const { page } = app;
  try {
    await front(page, "a");
    expect((await desktopState(page)).primary_paste).toBe(false);
    await composer(page).click();
    primary("not for the message");
    await composer(page).click({ button: "middle" });
    await page.keyboard.type("typed");
    await expect(composer(page)).toHaveValue("typed");
    await page.keyboard.press("Control+j");
    const term = page.locator("[data-terminal]:visible .xterm");
    await expect(term.locator(".xterm-helper-textarea")).toBeFocused();
    const marker = join(home, "typed-proof");
    primary("echo middle > primary-proof; ");
    await term.click({ button: "middle" });
    await page.keyboard.type("echo typed > typed-proof");
    await page.keyboard.press("Enter");
    await expect.poll(() => existsSync(marker) && readFileSync(marker, "utf8").trim()).toBe("typed");
    expect(existsSync(join(home, "primary-proof"))).toBe(false);
  } finally {
    await app.quit();
  }
});
