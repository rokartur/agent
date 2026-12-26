// Settings → Keybindings in the app (plans/ade-t3-evidence/keyrules.md, CFG-11): T3 Code's editor over the real
// keybindings.json. A key recorded there is saved in the words 0.1.138 reads and works on the next press, and Reset to
// default, Unassign, a new rule with a when condition and Remove change the file as T3 Code's editor does. What only a
// browser shows of the editor itself is in keys-settings.pw.ts.
import AxeBuilder from "@axe-core/playwright";
import type { Locator, Page } from "@playwright/test";
import { existsSync, mkdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, newHome, seedIndex, test } from "./app";
import { paintedTheme } from "./theme";

const session = (id: string) => ({ id, title: id.toUpperCase(), cwd: process.cwd(), updated: 1, command: [] });
const mac = process.platform === "darwin";
/** A key with the platform's main modifier, as keybindings.json writes it. */
const dashed = (rest: string) => `${mac ? "cmd" : "ctrl"}-${rest}`;
/** The end of a key's accessible name: T3 Code's formatShortcutLabel, `⇧⌘U` on macOS and `Ctrl+Shift+U` elsewhere. */
const named = (onMac: string, elsewhere: string) => new RegExp(`: ${(mac ? onMac : elsewhere).replace(/\+/g, "\\+")}$`);
/** Where the screenshots of the editor go, when asked for. */
const shots = process.env.ADE_KEYBINDINGS_SHOTS;

const keyFile = (home: string) => join(home, ".agents", "app", "keybindings.json");
const saved = (file: string) => (existsSync(file) ? (JSON.parse(readFileSync(file, "utf8")) as unknown) : null);

async function openKeybindings(page: Page) {
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("region", { name: "Settings" });
  await settings
    .getByRole("navigation", { name: "Settings pages" })
    .getByRole("button", { name: "Keybindings", exact: true })
    .click();
  await expect(settings.locator('[data-keybinding-row="ade::ToggleSidebar"]').first()).toBeVisible();
  return settings;
}

/** Escape from nowhere in particular closes the page, as from anywhere in it. */
async function closeSettings(page: Page, settings: Locator) {
  await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
  await page.keyboard.press("Escape");
  await expect(settings).toHaveCount(0);
}

/** The row's actions, which T3 Code shows while the row is pointed at. */
async function rowAction(page: Page, row: Locator, title: string, action: string) {
  await row.hover();
  await row.getByRole("button", { name: `Actions for ${title}` }).click();
  await page.getByRole("menuitem", { name: action, exact: true }).click();
}

const capture = (scope: Locator) => scope.locator("[data-keybinding-capture]");

async function shoot(page: Page, name: string) {
  if (!shots) return;
  mkdirSync(shots, { recursive: true });
  for (const colorScheme of ["light", "dark"] as const) {
    await paintedTheme(page, colorScheme);
    await page.mouse.move(0, 0);
    await page.screenshot({
      path: join(shots, `keybindings-${name}-${colorScheme}.png`),
      animations: "disabled",
      caret: "hide",
    });
  }
}

test("a key recorded in Settings is saved in the file's words, works on the next press, and Reset to default takes it back", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [session("a")]);
  const app = await launch(home);
  const file = keyFile(home);
  const sidebar = app.page.getByRole("complementary", { name: "Sessions" });
  await expect(sidebar).toBeVisible();

  let settings = await openKeybindings(app.page);
  for (const colorScheme of ["light", "dark"] as const) {
    await paintedTheme(app.page, colorScheme);
    const { violations } = await new AxeBuilder({ page: app.page })
      .include("#keybindings")
      .include('[id^="keybindings-"]')
      .setLegacyMode()
      .analyze();
    expect(violations.filter(({ impact }) => impact === "serious" || impact === "critical")).toEqual([]);
  }
  await shoot(app.page, "app");
  let row = settings.locator('[data-keybinding-row="ade::ToggleSidebar"]');
  await expect(row).toHaveCount(1);
  const key = capture(row);
  await expect(key).toHaveAccessibleName(named("⌘B", "Ctrl+B"));
  await expect(row.getByRole("button", { name: "Save", exact: true })).toHaveCount(0);

  // CFG-10. Neither cancellation key should be bound or dismiss the settings sheet.
  for (const cancel of ["Escape", "Backspace"]) {
    await key.click();
    await expect(key).toHaveText("Press shortcut");
    await app.page.keyboard.press(cancel);
    await expect(settings).toBeVisible();
    await expect(key).toHaveAccessibleName(named("⌘B", "Ctrl+B"));
    await expect(row.getByRole("button", { name: "Save", exact: true })).toHaveCount(0);
    expect(saved(file)).toBeNull();
  }

  // A key another command has is drafted with T3 Code's warning, and nothing is written until Save.
  await key.click();
  await expect(key).toHaveText("Press shortcut");
  await app.page.keyboard.press("ControlOrMeta+KeyK");
  await expect(key).toHaveAccessibleName(named("⌘K", "Ctrl+K"));
  await expect(row.getByRole("status")).toHaveText("Conflicts with Command palette.");
  expect(saved(file)).toBeNull();
  await key.click();
  await app.page.keyboard.press("ControlOrMeta+Shift+KeyU");
  await expect(key).toHaveAccessibleName(named("⇧⌘U", "Ctrl+Shift+U"));
  await expect(row.getByRole("status")).toHaveCount(0);
  await row.getByRole("button", { name: "Save", exact: true }).click();
  await expect.poll(() => saved(file)).toEqual({ "ade::ToggleSidebar": dashed("shift-u") });
  await expect(row.getByRole("button", { name: "Save", exact: true })).toHaveCount(0);
  await expect(row.getByText("Custom", { exact: true })).toBeVisible();

  // The search finds the row by its key in either spelling, and Escape there clears it without closing the page.
  const search = settings.getByRole("searchbox", { name: "Search keybindings" });
  await search.fill(mac ? "cmd+shift+u" : "ctrl+shift+u");
  await expect(row).toHaveCount(1);
  await expect(settings.locator('[data-keybinding-row="ade::CommandPalette"]')).toHaveCount(0);
  await search.fill("no command is called this");
  await expect(settings.getByText("No keybindings match your search.")).toBeVisible();
  await search.press("Escape");
  await expect(search).toHaveValue("");
  await expect(settings.locator('[data-keybinding-row="ade::CommandPalette"]')).toHaveCount(1);
  await expect(settings).toBeVisible();

  await closeSettings(app.page, settings);
  await app.page.keyboard.press("ControlOrMeta+b");
  await expect(sidebar, "the old key no longer toggles the sidebar").toBeVisible();
  await app.page.keyboard.press("ControlOrMeta+Shift+KeyU");
  await expect(sidebar, "the recorded key works at once").toBeHidden();
  await app.page.keyboard.press("ControlOrMeta+Shift+KeyU");
  await expect(sidebar).toBeVisible();

  settings = await openKeybindings(app.page);
  row = settings.locator('[data-keybinding-row="ade::ToggleSidebar"]');
  await rowAction(app.page, row, "Toggle sidebar", "Reset to default");
  await expect.poll(() => saved(file)).toEqual({});
  await expect(capture(row)).toHaveAccessibleName(named("⌘B", "Ctrl+B"));
  await expect(row.getByText("Custom", { exact: true })).toHaveCount(0);
  await closeSettings(app.page, settings);
  await app.page.keyboard.press("ControlOrMeta+b");
  await expect(sidebar).toBeHidden();
  await app.quit();
});

test("Unassign, a new keybinding with a when condition and Remove change keybindings.json as T3 Code's editor does", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [session("a")]);
  const app = await launch(home);
  const file = keyFile(home);
  const sidebar = app.page.getByRole("complementary", { name: "Sessions" });
  await expect(sidebar).toBeVisible();

  let settings = await openKeybindings(app.page);
  let row = settings.locator('[data-keybinding-row="ade::ToggleSidebar"]');
  await rowAction(app.page, row, "Toggle sidebar", "Unassign");
  // The file unassigns with null, which 0.1.138 reads too.
  await expect.poll(() => saved(file)).toEqual({ "ade::ToggleSidebar": null });
  await expect(capture(row)).toHaveAccessibleName("Keybinding for Toggle sidebar: Unassigned");
  await expect(row).toContainText("No keyboard shortcut assigned. Click Unassigned to set one.");
  await expect(row.getByText("Custom", { exact: true })).toBeVisible();

  await settings.getByRole("button", { name: "Add keybinding" }).click();
  const draft = settings.getByRole("group", { name: "New keybinding", exact: true });
  const picker = draft.getByRole("combobox", { name: "Command" });
  await expect(picker).toBeFocused();
  await picker.fill("toggle sidebar");
  await app.page.getByRole("option", { name: "Toggle sidebar" }).click();
  await expect(picker).toHaveValue("Toggle sidebar");
  await capture(draft).click();
  await app.page.keyboard.press("ControlOrMeta+Shift+KeyY");
  await expect(capture(draft)).toHaveAccessibleName(named("⇧⌘Y", "Ctrl+Shift+Y"));
  const when = draft.getByRole("textbox", { name: "Edit when clause for Toggle sidebar" });
  const save = draft.getByRole("button", { name: "Save", exact: true });
  // A condition that does not parse cannot be saved; one naming an unknown context key can, with T3 Code's warning.
  await when.fill("composerFocus &&");
  await expect(draft.getByRole("alert")).toHaveText("Use variables with !, &&, ||, and parentheses.");
  await expect(save).toBeDisabled();
  await when.fill("!composerFocs");
  await expect(draft.getByRole("status")).toHaveText("Unknown condition: composerFocs");
  await expect(save).toBeEnabled();
  await when.fill("!composerFocus");
  await expect(draft.getByRole("status")).toHaveCount(0);
  await save.click();
  await expect
    .poll(() => saved(file))
    .toEqual({ "ade::ToggleSidebar": [{ key: dashed("shift-y"), when: "!composerFocus" }] });
  await expect(draft).toHaveCount(0);
  await expect(row.getByRole("textbox", { name: "Edit when clause for Toggle sidebar" })).toHaveValue("!composerFocus");
  await expect(capture(row)).toHaveAccessibleName(named("⇧⌘Y", "Ctrl+Shift+Y"));
  // A rule with a condition is the newer list, which 0.1.138 does not read: the editor says so.
  await expect(settings.getByText(/^Agent 0\.1\.138 and older read only a key or null for each command/)).toBeVisible();

  await closeSettings(app.page, settings);
  const composer = app.page.locator('textarea[data-slot="prompt-input-textarea"]').first();
  await composer.focus();
  await app.page.keyboard.press("ControlOrMeta+Shift+KeyY");
  await expect(sidebar, "the rule does not hold in the composer").toBeVisible();
  await app.page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
  await app.page.keyboard.press("ControlOrMeta+Shift+KeyY");
  await expect(sidebar, "the rule holds outside the composer").toBeHidden();
  await app.page.keyboard.press("ControlOrMeta+b");
  await expect(sidebar, "the command keeps no default key").toBeHidden();
  await app.page.keyboard.press("ControlOrMeta+Shift+KeyY");
  await expect(sidebar).toBeVisible();

  settings = await openKeybindings(app.page);
  row = settings.locator('[data-keybinding-row="ade::ToggleSidebar"]');
  await rowAction(app.page, row, "Toggle sidebar", "Remove");
  // The command's last rule gone, its default key is back and 0.1.138 reads the file again.
  await expect.poll(() => saved(file)).toEqual({});
  await expect(capture(row)).toHaveAccessibleName(named("⌘B", "Ctrl+B"));
  await expect(settings.getByText(/^Agent 0\.1\.138 and older read only a key or null for each command/)).toHaveCount(
    0,
  );
  await closeSettings(app.page, settings);
  await app.page.keyboard.press("ControlOrMeta+b");
  await expect(sidebar).toBeHidden();
  await app.quit();
});
