import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { dialogOver, expect, invoke, newHome, seedIndex, test } from "./app";
test("INT-04 import and disable without rewriting agent files, recover from an invalid source", async ({ launch }) => {
  const home = newHome(),
    config = join(home, ".codex"),
    file = join(config, "config.toml"),
    other = join(home, ".cursor", "mcp.json");
  seedIndex(home, []);
  mkdirSync(config, { recursive: true });
  mkdirSync(join(home, ".cursor"), { recursive: true });
  const original = '[mcp_servers.maps]\nurl = "https://maps.invalid/mcp"\n';
  writeFileSync(file, original);
  writeFileSync(other, "{");
  const app = await launch(
      home,
      { CODEX_HOME: config, PATH: "/usr/bin:/bin", SHELL: "/bin/sh" },
      { inheritEnv: false },
    ),
    { page } = app;
  try {
    await page.keyboard.press("ControlOrMeta+Comma");
    const banner = page
      .getByRole("navigation", { name: "Settings pages" })
      .getByRole("button", { name: "Review MCP errors" });
    await banner.click();
    const row = page.getByRole("group", { name: "Found server maps" });
    const toggle = row.getByRole("switch");
    await expect(toggle).toBeChecked();
    await toggle.click();
    await expect(toggle).not.toBeChecked();
    const state = () => invoke(page, "provider_mcp_switches", { name: null, disabled: null });
    expect(await state()).toMatchObject({ disabled: ["maps"] });
    expect(readFileSync(file, "utf8")).toBe(original);
    expect(readFileSync(other, "utf8")).toBe("{");
    writeFileSync(other, "{}");
    await row.getByRole("button", { name: "Add…" }).click();
    await dialogOver(page).getByRole("button", { name: "Add server", exact: true }).click();
    await expect(row.getByText("Added", { exact: true })).toBeVisible();
    expect(JSON.parse(readFileSync(join(home, ".agents", "mcp.json"), "utf8")).mcpServers.maps).toMatchObject({
      url: "https://maps.invalid/mcp",
    });
    await expect(banner).toHaveCount(0);
    await toggle.click();
    await expect(toggle).toBeChecked();
    expect(await state()).toMatchObject({ disabled: [] });
    expect(readFileSync(file, "utf8")).toBe(original);
  } finally {
    await app.quit();
  }
});
