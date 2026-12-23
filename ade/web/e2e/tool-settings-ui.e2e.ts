import AxeBuilder from "@axe-core/playwright";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, newHome, seedIndex, test } from "./app";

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
  await expect(region.getByRole("group", { name: "Skill notes", exact: true })).toBeVisible();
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
  expect(JSON.parse(readFileSync(join(agents, "mcp.json"), "utf8")).mcpServers.docs.headers.Authorization).toMatch(
    /^ade-secret:v1:[0-9a-f]{32}$/,
  );
  expect(JSON.stringify(JSON.parse(readFileSync(join(agents, "mcp.json"), "utf8")).mcpServers.docs)).not.toContain(
    SECRET,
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

test("INT-10: refused hook edits stay editable and retry saves the exact draft", async ({ launch }) => {
  const home = newHome();
  const project = join(home, "orchard");
  const path = join(project, ".agents", "edit-hooks.json");
  mkdirSync(join(project, ".agents"), { recursive: true });
  const original = '{"onStop":{"*.ts":"fmt {files}"}}\n';
  writeFileSync(path, original);
  seedIndex(home, [{ id: "a", title: "A", updated: 1, cwd: project, project, command: [] }]);
  const app = await launch(home);
  const page = app.page;
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  await page.keyboard.press("ControlOrMeta+Comma");
  await page
    .getByRole("navigation", { name: "Settings pages" })
    .getByRole("button", { name: "Tools", exact: true })
    .click();
  const row = page.getByRole("group", { name: "Edit hooks", exact: true }).first();
  const field = row.getByLabel("edit-hooks.json");
  await expect(field).toHaveValue(original);
  const draft = '{\n   "onStop": { "*.rs": "fmt {files} {file}" }\n}';
  await field.fill(draft);
  const save = row.getByRole("button", { name: "Save", exact: true });
  await save.click();
  await expect(page.getByText(/Saving the edit hooks failed/)).toBeVisible();
  expect(readFileSync(path, "utf8")).toBe(original);
  await expect(field).toHaveValue(draft);
  const corrected = draft.replace(" {file}", "");
  await field.fill(corrected);
  await save.click();
  await expect.poll(() => readFileSync(path, "utf8")).toBe(corrected);
  await expect(save).toBeDisabled();
  await expect(field).toHaveValue(corrected);
  await app.quit();
});

test("CMD-77 lifecycle hooks of the CLI's files are listed, a project's as skipped until it is trusted", async ({
  launch,
}) => {
  const home = newHome();
  const project = join(home, "orchard");
  const hook = (event: string, matcher: string, command: string) =>
    JSON.stringify({ hooks: { [event]: [{ matcher, hooks: [{ type: "command", command }] }] } });
  mkdirSync(join(project, ".agents"), { recursive: true });
  mkdirSync(join(home, ".agents"), { recursive: true });
  writeFileSync(join(home, ".agents", "settings.json"), hook("PreToolUse", "Bash", "./check.sh"));
  writeFileSync(join(project, ".agents", "settings.json"), hook("Stop", "", "./report.sh"));
  seedIndex(home, [{ id: "a", title: "A", updated: 1, cwd: project, project, command: [] }]);
  const app = await launch(home, { CLAUDE_CONFIG_DIR: join(home, ".claude") });
  const page = app.page;
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  await page.keyboard.press("ControlOrMeta+Comma");
  await page
    .getByRole("navigation", { name: "Settings pages" })
    .getByRole("button", { name: "Tools", exact: true })
    .click();
  const hooks = page.getByRole("list", { name: "Lifecycle hooks" }).getByRole("listitem");
  await expect(hooks).toHaveCount(2);
  await expect(hooks.filter({ hasText: "./check.sh" })).toContainText("PreToolUse · Bash");
  const own = hooks.filter({ hasText: "./report.sh" });
  await expect(own).toContainText("Stop · *");
  await expect(own).toContainText("Skipped until you trust the project");
  await page.getByRole("button", { name: "Trust project…" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Trust project", exact: true }).click();
  await expect(own).not.toContainText("Skipped until you trust the project");
  await app.quit();
});

test("INT-07: device rules, project exceptions and unsupported agent notice", async ({ launch }) => {
  const home = newHome();
  const project = join(home, "orchard");
  mkdirSync(project);
  seedIndex(home, [
    { kind: "project", path: project, settings: {} },
    { id: "a", title: "A", updated: 1, cwd: project, project, command: [] },
  ]);
  const settings = join(home, ".agents", "app", "settings.json");
  writeFileSync(settings, JSON.stringify({ disabledSkills: ["notes"] }));
  const app = await launch(home);
  const page = app.page;
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  await page.keyboard.press("ControlOrMeta+Comma");
  await page
    .getByRole("navigation", { name: "Settings pages" })
    .getByRole("button", { name: "Tools", exact: true })
    .click();
  await expect(page.getByText(/current agent does not support hiding individual skills/)).toBeVisible();
  const rule = page.getByRole("group", { name: "Agent skill notes" });
  await expect(rule).toContainText("Hidden from supported agents");
  await rule.getByRole("button", { name: "Show in project", exact: true }).click();
  await expect(rule).toContainText("Available to supported agents");
  expect(JSON.parse(readFileSync(settings, "utf8")).disabledSkills).toEqual(["notes"]);
  await rule.getByRole("button", { name: "Hide in project", exact: true }).click();
  await expect(rule).toContainText("Hidden from supported agents");
  await rule.getByRole("button", { name: "Show on device", exact: true }).click();
  await expect(rule.getByRole("button", { name: "Hide on device", exact: true })).toBeVisible();
  await expect(rule).toContainText("Hidden from supported agents");
  await rule.getByRole("button", { name: "Use device default" }).click();
  await expect(rule).toHaveCount(0);
  expect(JSON.parse(readFileSync(settings, "utf8")).disabledSkills).toEqual([]);
  await app.quit();
});

test("INT-07: OpenCode receives the project override and preserves unrelated permission rules", async ({ launch }) => {
  test.skip(process.platform === "win32", "The fake ACP launcher is a POSIX script.");
  const home = newHome();
  const project = join(home, "orchard");
  const bin = join(home, "bin");
  mkdirSync(project);
  mkdirSync(bin);
  const output = join(home, "permissions.json");
  writeFileSync(
    join(bin, "opencode"),
    `#!/bin/sh
if [ "$1" = acp ]; then
  printf '%s' "$OPENCODE_PERMISSION" > "${output}"
  exec "${process.env.ADE_APP}" --fake-agent
fi
exit 1
`,
    { mode: 0o755 },
  );
  seedIndex(home, [
    { kind: "project", path: project, settings: { disabledSkills: { notes: false, summary: true } } },
    { id: "a", title: "A", updated: 1, cwd: project, project, command: ["opencode", "acp"] },
  ]);
  writeFileSync(join(home, ".agents", "app", "settings.json"), JSON.stringify({ disabledSkills: ["notes", "report"] }));
  const app = await launch(
    home,
    { PATH: bin + ":/usr/bin:/bin", OPENCODE_PERMISSION: '{"bash":"deny","skill":"ask"}' },
    { inheritEnv: false },
  );
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  await expect(async () =>
    expect(JSON.parse(readFileSync(output, "utf8"))).toEqual({
      bash: "deny",
      skill: { "*": "ask", report: "deny", summary: "deny" },
    }),
  ).toPass({ timeout: 10000 });
  await app.quit();
});
