import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, newHome, seedIndex, test } from "./app";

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
  await expect(page.getByRole("tab", { name: "repo" })).toHaveAttribute("aria-selected", "true");
  const field = page.getByLabel("Hibernate minutes");
  await expect(field).toHaveAccessibleDescription(/120, from settings\.json/);
  await field.fill("5");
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
