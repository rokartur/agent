import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, newHome, readIndex, seedIndex, test } from "./app";

/** The records the projects page wrote for the project at `path`, oldest first. */
const projectRecords = (home: string, path: string) =>
  readIndex(home).filter((record) => record.kind === "project" && record.path === path);

test("an added project is listed without a session, and its override wins over agent.json until emptied", async ({
  launch,
}) => {
  const home = newHome();
  const repo = join(home, "repo");
  mkdirSync(repo);
  writeFileSync(join(repo, "agent.json"), JSON.stringify({ worktree: { branchPrefix: "repo/" } }));
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: [] }]);
  const app = await launch(home);
  await app.page.getByRole("button", { name: "Projects", exact: true }).click();
  const page = app.page.getByRole("region", { name: "Projects" });
  await page.getByLabel("Folder", { exact: true }).fill(repo);
  await page.getByRole("button", { name: "Add project" }).click();
  await expect(page.getByRole("navigation", { name: "Project list" })).toContainText(repo);
  const prefix = page.getByLabel("Branch prefix");
  await expect(prefix).toHaveAttribute("placeholder", "repo/, from agent.json");
  await prefix.fill("mine/");
  await prefix.press("Enter");
  const latest = () => JSON.stringify(projectRecords(home, repo).at(-1)?.settings ?? null);
  await expect.poll(latest).toBe(JSON.stringify({ worktree: { branchPrefix: "mine/" } }));
  await prefix.fill("");
  await prefix.blur();
  await expect.poll(latest).not.toContain("mine/");

  await page.getByRole("button", { name: "Done" }).click();
  await app.page.locator(".sidebar-tools").hover();
  await app.page.getByRole("button", { name: "Group by project" }).click();
  await expect(app.page.getByRole("button", { name: "repo project" })).toBeVisible();
  await app.quit();
});

test("an unset field shows what it inherits and from where, and a blur on it writes nothing", async ({ launch }) => {
  const home = newHome();
  const repo = join(home, "repo");
  mkdirSync(repo);
  seedIndex(home, [{ id: "a", title: "A", cwd: repo, updated: 1, command: [] }]);
  const app = await launch(home);
  // The page selects the shown session's project: a click before the session list loads selects none.
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  await app.page.getByRole("button", { name: "Projects", exact: true }).click();
  const page = app.page.getByRole("region", { name: "Projects" });
  const prefix = page.getByLabel("Branch prefix");
  await expect(prefix).toHaveAttribute("placeholder", "ade/, from default");
  await prefix.focus();
  await prefix.blur();
  await page.getByLabel("Name").focus();
  await page.getByLabel("Name").blur();
  await page.getByRole("button", { name: "Done" }).click();
  writeFileSync(join(repo, "agent.json"), JSON.stringify({ worktree: { branchPrefix: "repo/" } }));
  await app.page.getByRole("button", { name: "Projects", exact: true }).click();
  await expect(prefix).toHaveAttribute("placeholder", "repo/, from agent.json");
  expect(projectRecords(home, repo)).toEqual([]);
  await app.quit();
});

test("one page shows at a time: settings replaces projects", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: [] }]);
  const app = await launch(home);
  await app.page.getByRole("button", { name: "Projects", exact: true }).click();
  await expect(app.page.getByRole("region", { name: "Projects" })).toBeVisible();
  await app.page.keyboard.press("ControlOrMeta+Comma");
  await expect(app.page.getByRole("region", { name: "Settings" })).toBeVisible();
  await expect(app.page.getByRole("region", { name: "Projects" })).toHaveCount(0);
  await app.quit();
});
