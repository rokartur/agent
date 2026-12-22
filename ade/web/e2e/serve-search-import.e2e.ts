import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { dialog, openSource, submit } from "./serve-command-fixture";
import { seedImport } from "./mcp-import-fixture";
import { expect, test } from "./serve-fixture";

test("provider search shares the CLI settings file and survives reopening Tools", async ({ shared }) => {
  const settings = join(shared.home, ".agents", "settings.json");
  const read = () => JSON.parse(readFileSync(settings, "utf8"));
  const original = read();
  const app = await shared.open();
  const { page } = app;
  const toggle = page.getByRole("switch", { name: "Use provider search" });
  for (const enabled of [false, true]) {
    await page.keyboard.press("ControlOrMeta+Comma");
    await page
      .getByRole("navigation", { name: "Settings pages" })
      .getByRole("button", { name: "Tools", exact: true })
      .click();
    await expect(toggle).toBeChecked({ checked: !enabled });
    await toggle.click();
    await expect.poll(read).toEqual({ ...original, native_web_search: enabled });
    await expect(toggle).toBeChecked({ checked: enabled });
    await page.keyboard.press("Escape");
    await expect(toggle).toHaveCount(0);
  }
});

for (const scope of ["global", "project"]) {
  test(`/mcp import ${scope} from the composer saves only the checked server`, async ({ shared }) => {
    const file = seedImport(shared, scope);
    const { page } = await openSource(shared);
    const panel = dialog(page, "/mcp");
    await submit(page, `/mcp import ${scope} `);
    await expect(panel).toContainText("0 selected");
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("Space");
    await expect(panel).toContainText("1 selected");
    expect(existsSync(file)).toBe(false);
    await page.keyboard.press("Enter");
    await expect(panel).toContainText("Imported pear");
    expect(JSON.parse(readFileSync(file, "utf8")).mcpServers).toEqual({ pear: { command: "fixture-pear" } });
    expect(shared.model.requests).toHaveLength(1);
  });
}
