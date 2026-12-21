import AxeBuilder from "@axe-core/playwright";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, newHome, test } from "./app";

const SECRET = "sk-live-0123456789abcdefABCDEF";

test("the Tools page shows the files, hides secrets and writes what is switched", async ({ launch }) => {
  const home = newHome();
  const agents = join(home, ".agents");
  mkdirSync(join(agents, "skills", "notes"), { recursive: true });
  writeFileSync(join(agents, "settings.json"), JSON.stringify({ theme: "dark" }));
  writeFileSync(
    join(agents, "mcp.json"),
    JSON.stringify({
      mcpServers: {
        docs: { url: "https://mcp.invalid/mcp", headers: { Authorization: `Bearer ${SECRET}` } },
        local: { command: "node", args: ["server.js", "--token", SECRET], env: { API_KEY: SECRET } },
      },
    }),
  );
  writeFileSync(join(agents, "skills", "notes", "SKILL.md"), "---\nname: notes\ndescription: Keep notes\n---\nBody\n");
  mkdirSync(join(home, ".cursor"), { recursive: true });
  writeFileSync(
    join(home, ".cursor", "mcp.json"),
    JSON.stringify({
      mcpServers: { tracker: { url: "https://tracker.invalid/mcp", headers: { "X-Api-Key": SECRET } } },
    }),
  );
  const app = await launch(home, {
    CLAUDE_CONFIG_DIR: join(home, ".claude"),
    CODEX_HOME: join(home, ".codex"),
    FX_HOME: join(home, ".fx"),
  });
  const page = app.page;
  await page.keyboard.press("ControlOrMeta+Comma");
  await page
    .getByRole("navigation", { name: "Settings pages" })
    .getByRole("button", { name: "Tools", exact: true })
    .click();
  const region = page.getByRole("region", { name: "Tools" });
  await expect(region.getByRole("heading", { name: "MCP servers" })).toBeVisible({ timeout: 20_000 });
  await expect(region.getByRole("group", { name: "MCP server docs" })).toBeVisible();
  await expect(region.getByRole("group", { name: "Found server tracker" })).toBeVisible();
  await expect(region.getByRole("group", { name: "Skill notes" })).toBeVisible();
  expect(await page.content()).not.toContain(SECRET);

  await region.getByRole("switch", { name: "Code mode" }).click();
  await expect.poll(() => JSON.parse(readFileSync(join(agents, "settings.json"), "utf8")).code_mode).toBe(true);
  await region.getByRole("switch", { name: "local on for every project" }).click();
  await expect
    .poll(() => JSON.parse(readFileSync(join(agents, "settings.json"), "utf8")).disabled_mcp)
    .toEqual(["local"]);
  await expect(region.getByRole("group", { name: "MCP server local" }).getByText("Off", { exact: true })).toBeVisible();

  await region.getByRole("group", { name: "MCP server docs" }).getByRole("button", { name: "Edit" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog).toBeVisible();
  expect(await dialog.innerHTML()).not.toContain(SECRET);
  await dialog.getByRole("button", { name: "Save" }).click();
  await expect(dialog).toBeHidden();
  expect(JSON.parse(readFileSync(join(agents, "mcp.json"), "utf8")).mcpServers.docs.headers.Authorization).toBe(
    `Bearer ${SECRET}`,
  );

  await region.getByRole("heading", { name: "Plugins" }).scrollIntoViewIfNeeded();
  const axe = await new AxeBuilder({ page }).setLegacyMode().include('[aria-label="Tools"]').analyze();
  expect(
    axe.violations.map(
      (violation) =>
        `${violation.id}: ${violation.nodes.map((node) => [node.target.join(" "), node.html, node.failureSummary].join(" ")).join(", ")}`,
    ),
  ).toEqual([]);
  await page.keyboard.press("Escape");
  await expect(region).toBeHidden();
  await app.quit();
});
