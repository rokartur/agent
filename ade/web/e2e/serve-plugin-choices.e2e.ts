import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readFileSync, unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { dialog, holdFrames, openSource, submit } from "./serve-command-fixture";
import { expect, test } from "./serve-fixture";

test("CMD-33: directory plugins share their settings and disabled state between the terminal and the window", async ({
  shared,
}) => {
  const source = join(shared.cwd, "orchard");
  mkdirSync(source);
  copyFileSync("e2e/fixtures/serve-panel.cjs", join(source, "panel.cjs"));
  writeFileSync(
    join(source, "plugin.json"),
    JSON.stringify({
      version: "1.0.0",
      command: [process.execPath, "panel.cjs"],
      settings: [{ key: "compact", default: false, description: "Use short rows" }],
    }),
  );
  execFileSync("agent", ["plugin", "install", source], { env: shared.env, cwd: shared.cwd });
  const settings = () => JSON.parse(readFileSync(join(shared.home, ".agents", "settings.json"), "utf8"));
  const {
    page,
    server: { terminal },
  } = await openSource(shared);
  const space = () => terminal.send({ input: { type: "key", char: " ", kind: "press", mods: 0, state: 0 } });
  terminal.prompt("/plugins ");
  await expect.poll(terminal.screen).toContain("orchard");
  space();
  await expect.poll(() => settings().disabled_plugins).toContain("orchard");
  terminal.key("Enter");
  await expect.poll(terminal.screen).toContain("orchard settings");
  space();
  await expect.poll(() => settings().plugin_settings?.orchard?.compact).toBe(true);
  terminal.key("Esc");
  terminal.key("Esc");
  await submit(page, "/plugins ");
  const panel = dialog(page, "/plugins");
  const pick = async (name: string) => panel.getByRole("button", { name, exact: true }).click();
  await pick("enable orchard");
  await expect(panel.locator("pre")).toContainText("orchard 1.0.0 · running");
  expect(settings().disabled_plugins ?? []).not.toContain("orchard");
  await pick("Settings for orchard");
  await pick("Set compact to false");
  await expect(panel.getByRole("button", { name: "Set compact to true" })).toBeVisible();
  expect(settings().plugin_settings.orchard.compact).toBe(false);
  expect(shared.model.requests).toHaveLength(1);
});

test("CMD-33: a failed bundled install leaves the list unchanged and Space retries from the terminal", async ({
  shared,
}) => {
  const root = join(shared.home, ".agents");
  const file = join(root, "settings.json");
  writeFileSync(file, JSON.stringify({ ...JSON.parse(readFileSync(file, "utf8")), disabled_plugins: ["usagefleet"] }));
  mkdirSync(join(root, "plugins"));
  const blocked = join(root, "plugins", "usagefleet");
  writeFileSync(blocked, "keep");
  const {
    page,
    server: { terminal },
  } = await openSource(shared);
  await submit(page, "/plugins ");
  const panel = dialog(page, "/plugins");
  const before = await panel.locator("pre").innerText();
  await panel.getByRole("button", { name: "Install usagefleet", exact: true }).press("Space");
  await panel.getByRole("button", { name: "Install plugin", exact: true }).click();
  await expect(panel).toContainText("Cannot create");
  expect(readFileSync(blocked, "utf8")).toBe("keep");
  await page.keyboard.press("Escape");
  await submit(page, "/plugins ");
  await expect(panel.locator("pre")).toHaveText(before);
  await page.keyboard.press("Escape");
  unlinkSync(blocked);
  terminal.prompt("/plugins ");
  await expect.poll(terminal.screen).toContain("available");
  terminal.send({ input: { type: "key", char: " ", kind: "press", mods: 0, state: 0 } });
  await expect.poll(() => existsSync(join(blocked, "plugin.json"))).toBe(true);
  await expect.poll(terminal.screen).toContain("disabled");
  terminal.key("Esc");
  await submit(page, "/plugins ");
  await expect(panel.getByRole("button", { name: "enable usagefleet", exact: true })).toBeVisible();
  expect(shared.model.requests).toHaveLength(1);
});

test("CMD-33: Tools refuses an invalid directory and then installs the plugin through Agent CLI", async ({
  shared,
}) => {
  const source = join(shared.cwd, "orchard");
  mkdirSync(source);
  const { page } = await shared.open();
  await page.keyboard.press("ControlOrMeta+Comma");
  await page
    .getByRole("navigation", { name: "Settings pages" })
    .getByRole("button", { name: "Tools", exact: true })
    .click();
  const region = page.getByRole("region", { name: "Tools" });
  const folder = region.getByRole("textbox", { name: "Plugin folder" });
  const row = region.getByRole("group", { name: "Plugin orchard", exact: true });
  const install = region
    .locator("form")
    .filter({ has: page.getByRole("textbox", { name: "Plugin folder" }) })
    .getByRole("button", { name: "Install", exact: true });
  await folder.fill(source);
  await install.click();
  await expect(page.getByText(/has no plugin.json/).first()).toBeVisible();
  await expect(row).toHaveCount(0);
  await expect(folder).toHaveValue(source);
  copyFileSync("e2e/fixtures/serve-panel.cjs", join(source, "panel.cjs"));
  writeFileSync(
    join(source, "plugin.json"),
    JSON.stringify({ version: "1.0.0", command: [process.execPath, "panel.cjs"] }),
  );
  await install.click();
  await expect(row).toContainText("1.0.0");
  await expect(folder).toHaveValue("");
  const toggle = row.getByRole("switch", { name: "Plugin orchard on" });
  await expect(toggle).toBeChecked();
  await toggle.click();
  await expect(toggle).not.toBeChecked();
  const root = join(shared.home, ".agents");
  expect(JSON.parse(readFileSync(join(root, "settings.json"), "utf8")).disabled_plugins).toContain("orchard");
  expect(existsSync(join(root, "plugins", "orchard", "plugin.json"))).toBe(true);
  expect(shared.model.requests).toHaveLength(0);
});

test("PKEY-15 PLG-04: edit plugin preferences privately, update and remove only after review", async ({ shared }) => {
  const source = join(shared.cwd, "orchard");
  mkdirSync(source);
  copyFileSync("e2e/fixtures/serve-panel.cjs", join(source, "panel.cjs"));
  const manifest = {
    version: "1.0.0",
    command: [process.execPath, "panel.cjs"],
    settings: [
      { key: "compact", default: false },
      { key: "fruit", default: "pear" },
    ],
  };
  writeFileSync(join(source, "plugin.json"), JSON.stringify(manifest));
  execFileSync("agent", ["plugin", "install", source], { env: shared.env, cwd: shared.cwd });
  const dir = join(shared.home, ".agents", "plugins", "orchard");
  const values = () =>
    JSON.parse(readFileSync(join(shared.home, ".agents", "settings.json"), "utf8")).plugin_settings?.orchard;
  const { page } = await openSource(shared);
  const panel = dialog(page, "/plugins");
  const pick = (name: string) => panel.getByRole("button", { name, exact: true });
  await submit(page, "/plugins ");
  await pick("disable orchard").press("Space");
  await pick("enable orchard").press("Space");
  await pick("disable orchard").press("Enter");
  await pick("Set compact to true").press("Space");
  await expect.poll(values).toMatchObject({ compact: true });
  await pick("Set compact to false").press("Enter");
  await expect.poll(values).toMatchObject({ compact: false });
  // The setting is saved before the reply replaces the rows, which take no key until then.
  await expect(pick("Set compact to true")).toBeEnabled();
  await pick("Edit fruit").press("Enter");
  const input = page.getByRole("textbox", { name: "fruit", exact: true });
  await expect(input).toHaveValue("pear");
  await input.fill("dropped");
  // The list comes back and focuses its first row. A late frame must not do it once the user is on another row: Enter
  // would change the wrong setting.
  const release = await holdFrames(page);
  await input.press("Escape");
  await expect(pick("Edit fruit")).toBeEnabled();
  await pick("Edit fruit").focus();
  await release();
  await expect(pick("Edit fruit")).toBeFocused();
  await pick("Edit fruit").press("Enter");
  await expect(input).toHaveValue("pear");
  await input.fill('red "apple"');
  await input.press("Enter");
  await expect.poll(values).toMatchObject({ compact: false, fruit: 'red "apple"' });
  await expect(pick("Back to plugins")).toBeEnabled();
  await pick("Back to plugins").press("Enter");
  writeFileSync(join(source, "plugin.json"), JSON.stringify({ ...manifest, version: "1.0.1" }));
  await expect(pick("disable orchard")).toBeEnabled();
  await pick("disable orchard").press("u");
  await expect(pick("Update plugin")).toBeVisible();
  expect(JSON.parse(readFileSync(join(dir, "plugin.json"), "utf8")).version).toBe("1.0.0");
  await pick("Update plugin").press("Enter");
  await expect.poll(() => JSON.parse(readFileSync(join(dir, "plugin.json"), "utf8")).version).toBe("1.0.1");
  await page.keyboard.press("Escape");
  await submit(page, "/plugins ");
  await pick("disable orchard").press("d");
  await expect(pick("Remove plugin and its data")).toBeVisible();
  expect(existsSync(dir)).toBe(true);
  await page.keyboard.press("d");
  await expect.poll(() => existsSync(dir)).toBe(false);
  expect(shared.model.requests).toHaveLength(1);
});
