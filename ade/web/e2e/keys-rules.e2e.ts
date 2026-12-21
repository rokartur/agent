// keybindings.json as T3 Code keeps its file (plans/ade-t3-evidence/keyrules.md): read again on every change, T3 Code's
// rules with `when` conditions and names, a warning for a file the window cannot use, and a write that never loses an
// edit made by hand.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { expect, invoke, newHome, seedIndex, test } from "./app";

const session = (id: string) => ({ id, title: id.toUpperCase(), cwd: process.cwd(), updated: 1, command: [] });

function keybindings(home: string, text: string) {
  const file = join(home, ".agents", "app", "keybindings.json");
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, text);
  return file;
}

test("a key changed in keybindings.json by hand works on the next press, without a restart", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session("a")]);
  const app = await launch(home);
  const sidebar = app.page.getByRole("complementary", { name: "Sessions" });
  await expect(sidebar).toBeVisible();
  keybindings(home, '{"ade::ToggleSidebar": "secondary-shift-u"}');
  // The app watches the file; the new key works once the window has read it again.
  await expect
    .poll(
      async () => {
        await app.page.keyboard.press("ControlOrMeta+Shift+KeyU");
        return sidebar.isVisible();
      },
      { timeout: 10_000, intervals: [250] },
    )
    .toBe(false);
  await app.page.keyboard.press("ControlOrMeta+b");
  await expect(sidebar, "the old key no longer toggles the sidebar").toBeHidden();
  await app.page.keyboard.press("ControlOrMeta+Shift+KeyU");
  await expect(sidebar).toBeVisible();
  await app.quit();
});

test("T3 Code's rules run under their when condition, by T3 Code's command names", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session("a")]);
  keybindings(home, JSON.stringify([{ key: "mod+shift+u", command: "sidebar.toggle", when: "!composerFocus" }]));
  const app = await launch(home);
  const sidebar = app.page.getByRole("complementary", { name: "Sessions" });
  await expect(sidebar).toBeVisible();
  const composer = app.page.locator('textarea[data-slot="prompt-input-textarea"]').first();
  await composer.focus();
  await app.page.keyboard.press("ControlOrMeta+Shift+KeyU");
  await expect(sidebar, "the rule does not hold in the composer").toBeVisible();
  await app.page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
  await app.page.keyboard.press("ControlOrMeta+Shift+KeyU");
  await expect(sidebar, "the rule holds outside the composer").toBeHidden();
  // The rule replaces the command's default key.
  await app.page.keyboard.press("ControlOrMeta+b");
  await expect(sidebar).toBeHidden();
  await app.quit();
});

test("a keybindings.json the window cannot use keeps the default keys and says so, once", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session("a")]);
  const file = keybindings(home, "{");
  const app = await launch(home);
  const warning = app.page.getByText("Invalid keybindings configuration");
  await expect(warning).toBeVisible();
  await expect(app.page.getByRole("button", { name: "Open keybindings.json" })).toBeVisible();
  const sidebar = app.page.getByRole("complementary", { name: "Sessions" });
  await app.page.keyboard.press("ControlOrMeta+b");
  await expect(sidebar, "the default key still works").toBeHidden();
  // Nothing in the window writes over the broken file.
  expect(readFileSync(file, "utf8")).toBe("{");
  await app.quit();
});

test("the app writes keybindings.json only over the text the window read", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session("a")]);
  const file = keybindings(home, '{"ade::ToggleSidebar": "secondary-shift-u"}');
  const app = await launch(home);
  const read = (await invoke(app.page, "keybinding_file")) as { path: string; text: string | null };
  expect(read.text).toBe('{"ade::ToggleSidebar": "secondary-shift-u"}');
  // An edit by hand meanwhile: the stale write is refused and the hand edit stays.
  writeFileSync(file, '[{"key": "mod+k", "command": "commandPalette.toggle"}]');
  await expect(
    invoke(app.page, "write_keybinding_file", { expected: read.text, text: '{"ade::ToggleSidebar": null}' }),
  ).rejects.toThrow(/changed on disk/);
  expect(readFileSync(file, "utf8")).toBe('[{"key": "mod+k", "command": "commandPalette.toggle"}]');
  const now = (await invoke(app.page, "keybinding_file")) as { text: string };
  const written = (await invoke(app.page, "write_keybinding_file", {
    expected: now.text,
    text: '{"ade::ToggleSidebar": null}\n',
  })) as { text: string };
  expect(JSON.parse(written.text)).toEqual({ "ade::ToggleSidebar": null });
  expect(JSON.parse(readFileSync(file, "utf8"))).toEqual({ "ade::ToggleSidebar": null });
  await app.quit();
});
