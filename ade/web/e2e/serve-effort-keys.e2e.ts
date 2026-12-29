import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { chat, dialog, input, openSource, submit } from "./serve-command-fixture";
import { expect, test } from "./serve-fixture";

/** A level as the window writes it. */
const written = (level: string) => (level === "xhigh" ? "Extra High" : level[0]!.toUpperCase() + level.slice(1));

test("CMD-14: open the active effort menu and step in either direction without changing the draft", async ({
  shared,
}) => {
  const { page, id } = await openSource(shared);
  const field = input(page);
  const effort = chat(page).getByRole("button", { name: /^Effort: / });
  const draft = "Keep the unsent draft";
  await field.fill(draft);
  await expect(effort).toHaveAccessibleName("Effort: High");
  await field.press("ControlOrMeta+Shift+e");
  await expect(page.getByRole("menuitemradio", { name: "High", exact: true })).toBeChecked();
  await page.getByRole("menuitemradio", { name: "Off", exact: true }).click();
  await expect(effort).toHaveAccessibleName("Effort: Off");
  await expect(field).toBeFocused();
  for (const [key, level] of [
    ["Comma", "max"],
    ["Period", "off"],
    ["Period", "minimal"],
    ["Comma", "off"],
  ] as const) {
    await field.press("Control+Shift+" + key);
    await expect(effort).toHaveAccessibleName("Effort: " + written(level));
    // One notice, which the next press changes in place.
    await expect(page.locator("#toasts").getByText(/^Effort: /)).toHaveText(["Effort: " + written(level)]);
    await expect(page.getByRole("menu")).toHaveCount(0);
    await expect(field).toHaveValue(draft);
    await expect(field).toBeFocused();
  }
  await page.setViewportSize({ width: 580, height: 720 });
  const drawer = page.getByRole("dialog", { name: "Threads", exact: true });
  if (await drawer.isVisible())
    await drawer
      .locator('[data-session="' + id + '"]')
      .first()
      .click();
  // With little room the button is its icon alone.
  await expect(effort).toHaveText("");
  await field.press("ControlOrMeta+Shift+e");
  const current = page.getByRole("menuitemradio", { name: "Off", exact: true });
  await expect(current).toBeChecked();
  await expect(current).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(field).toHaveValue(draft);
  expect(shared.model.requests).toHaveLength(1);
});

test("CMD-14: both effort aliases report the source, accept all supported levels and restore automatic effort", async ({
  shared,
}) => {
  const { page } = await openSource(shared);
  const settings = join(shared.home, ".agents", "settings.json");
  const before = readFileSync(settings, "utf8");
  const status = async (command: string, level: string, source: string) => {
    await submit(page, command + " ");
    const panel = dialog(page, command.split(" ")[0]!);
    await expect(panel).toContainText(level + " (" + source + ")");
    await panel.getByRole("button", { name: "Done", exact: true }).click();
    await expect(panel).toHaveCount(0);
  };
  await status("/effort status", "high", "settings");
  for (const [index, level] of ["off", "minimal", "low", "medium", "high", "xhigh", "max"].entries()) {
    await status((index % 2 ? "/effort " : "/thinking ") + level, level, "session only");
    await expect(chat(page).getByRole("button", { name: "Effort: " + written(level), exact: true })).toBeVisible();
  }
  await status("/thinking status", "max", "session only");
  await status("/effort auto", "high", "settings");
  await status("/thinking auto", "high", "settings");
  await submit(page, "/effort impossible ");
  await expect(chat(page).getByRole("alert")).toContainText(
    "Unknown thinking level impossible. Levels: off, minimal, low, medium, high, xhigh, max",
  );
  expect(readFileSync(settings, "utf8")).toBe(before);
  expect(shared.model.requests).toHaveLength(1);
});

test("CMD-14: physical punctuation on AZERTY and typed angle brackets on Dvorak step the same catalog", async ({
  shared,
}) => {
  const { page } = await openSource(shared);
  const field = input(page);
  await field.fill("keep draft");
  const effort = chat(page).getByRole("button", { name: /^Effort: / });
  for (const [code, key, level] of [
    ["Comma", ".", "medium"],
    ["Period", "/", "high"],
    ["KeyW", "<", "medium"],
    ["KeyE", ">", "high"],
  ] as const) {
    for (const type of ["keydown", "keyup"]) {
      await field.dispatchEvent(type, { code, key, ctrlKey: true, shiftKey: true, bubbles: true, cancelable: true });
    }
    await expect(effort, code + " typing " + key).toHaveAccessibleName("Effort: " + written(level));
    await expect(page.getByRole("menu")).toHaveCount(0);
  }
  await expect(field).toHaveValue("keep draft");
});

test("CMD-14: keybindings.json accepts all three T3 composer aliases", async ({ shared }) => {
  const dir = join(shared.home, ".agents", "app");
  mkdirSync(dir, { recursive: true });
  writeFileSync(
    join(dir, "keybindings.json"),
    JSON.stringify([
      { key: "ctrl+alt+shift+u", command: "composer.effort" },
      { key: "ctrl+alt+shift+i", command: "composer.increaseEffort" },
      { key: "ctrl+alt+shift+y", command: "composer.decreaseEffort" },
    ]),
  );
  const { page } = await openSource(shared);
  const field = input(page);
  const effort = chat(page).getByRole("button", { name: /^Effort: / });
  await field.press("Control+Alt+Shift+i");
  await expect(effort).toHaveAccessibleName("Effort: Extra High");
  await field.press("Control+Alt+Shift+y");
  await expect(effort).toHaveAccessibleName("Effort: High");
  await field.press("Control+Alt+Shift+u");
  await expect(page.getByRole("menuitemradio", { name: "High", exact: true })).toBeChecked();
  await page.keyboard.press("Escape");
  expect(shared.model.requests).toHaveLength(1);
});
