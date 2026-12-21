import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { expect, newHome, seedIndex, test } from "./app";

const fakeAgent = () => [process.env.ADE_APP!, "--fake-agent"];

test("an MCP server added on its page lands in settings.json, and Triage prepares an unsent draft with log context", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: fakeAgent() }]);
  const app = await launch(home);
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  await app.page.keyboard.press("ControlOrMeta+Comma");
  const page = app.page.getByRole("region", { name: "Settings" });
  await page.getByRole("tab", { name: "This device" }).click();
  await page.getByRole("button", { name: "MCP servers", exact: true }).click();
  await page.getByLabel("Name").fill("files");
  await page.getByLabel("Command and arguments, or an http URL").fill("npx server-files /tmp");
  await page.getByRole("button", { name: "Add server" }).click();
  await expect(page.getByRole("listitem", { name: "files" })).toContainText("npx server-files /tmp");
  const settings = () => JSON.parse(readFileSync(join(home, ".agents", "app", "settings.json"), "utf8"));
  expect(settings().mcp_servers).toEqual([{ name: "files", command: "npx", args: ["server-files", "/tmp"], env: [] }]);
  await page.getByRole("listitem", { name: "files" }).getByRole("button", { name: "Remove" }).click();
  await expect(page.getByRole("listitem", { name: "files" })).toHaveCount(0);

  await page.getByRole("button", { name: "Diagnostics", exact: true }).click();
  await page.getByRole("button", { name: "Triage" }).click();
  await expect(page).toHaveCount(0);
  await expect(app.page.locator("header.window-titlebar h2")).toHaveText("Triage Agent");
  const chat = app.page.getByTestId("chat");
  const composer = chat.getByRole("textbox", { name: "Message", exact: true });
  await expect(composer).toHaveValue(/^Read the file ".+triage-playbook\.md" and follow it\. $/);
  const playbook = (await composer.inputValue()).split('"')[1]!;
  expect(readFileSync(playbook, "utf8")).toContain("context.md");
  expect(readFileSync(join(dirname(playbook), "context.md"), "utf8")).toContain("ade.log");
  await expect(chat.locator('[data-row="user"]')).toHaveCount(0);
  await app.quit();
});

test("a key set at project scope is marked as overriding settings.json, which keeps its value", async ({ launch }) => {
  const home = newHome();
  const repo = join(home, "repo");
  mkdirSync(repo);
  const appRoot = join(home, ".agents", "app");
  mkdirSync(appRoot, { recursive: true });
  const settings = join(appRoot, "settings.json");
  writeFileSync(settings, JSON.stringify({ hibernate_minutes: 120 }));
  seedIndex(home, [{ id: "a", title: "A", cwd: repo, project: repo, updated: 1, command: [] }]);
  const app = await launch(home);
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  await app.page.keyboard.press("ControlOrMeta+Comma");
  const page = app.page.getByRole("region", { name: "Settings" });
  const pages = page.getByRole("navigation", { name: "Settings pages" });
  for (const title of ["General", "Worktree", "Scripts", "Notifications"])
    await expect(pages.getByRole("button", { name: title, exact: true })).toBeVisible();
  // An enum key offers its variants as choices.
  const toolCalls = page.getByRole("combobox", { name: "Tool calls" });
  await toolCalls.click();
  await expect(app.page.getByRole("option")).toHaveText(["all", "failed", "none", "zen"]);
  await app.page.keyboard.press("Escape");
  // Wait for the select to return focus before Enter can reopen it over the settings tabs.
  await expect(app.page.getByRole("option")).toHaveCount(0);
  await expect(toolCalls).toBeFocused();
  await expect(page.getByRole("tab", { name: "repo" })).toHaveAttribute("aria-selected", "true");
  const field = page.getByLabel("Hibernate minutes");
  await expect(field).toHaveAccessibleDescription(/120, from settings\.json/);
  await field.fill("5");
  await expect(field).toBeFocused();
  await field.press("Enter");
  await expect(field).toHaveAccessibleDescription(/Overrides settings\.json/);
  expect(
    JSON.parse(readFileSync(settings, "utf8")).hibernate_minutes,
    "a project-scope write reached settings.json",
  ).toBe(120);

  await page.getByRole("tab", { name: "This device" }).click();
  await expect(field).toHaveAccessibleDescription(/Overrides default/);
  await page.getByRole("button", { name: "Done" }).click();
  await expect(page).toHaveCount(0);
  await app.quit();
});
