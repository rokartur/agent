import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { input, openSource } from "./serve-command-fixture";
import { expect, test } from "./serve-fixture";

test("CMD-34: project and environment suggestion filters compose without disabling CLI skills", async ({ shared }) => {
  const root = join(shared.home, ".agents");
  for (const name of ["orchard", "apple"]) {
    const dir = join(root, "skills", name);
    mkdirSync(dir, { recursive: true });
    writeFileSync(join(dir, "SKILL.md"), `---\nname: ${name}\ndescription: Check ${name}.\n---\nInspect fruit.\n`);
  }
  const { page } = await openSource(shared);
  const check = async (shown: boolean) => {
    const field = input(page);
    await field.fill("");
    await field.pressSequentially("$");
    const skills = page.getByRole("listbox", { name: "Skills" });
    await expect(skills.getByText("$apple", { exact: true })).toBeVisible();
    await expect(skills.getByText("$orchard", { exact: true })).toHaveCount(shown ? 1 : 0);
    await field.press("Escape");
    await field.fill("");
  };
  const toggle = async (where: string, hidden: boolean) => {
    await page.keyboard.press("ControlOrMeta+Comma");
    const nav = page.getByRole("navigation", { name: "Settings pages" });
    await nav.getByRole("button", { name: "Tools", exact: true }).click();
    const button = page.getByRole("button", { name: "Hide orchard in this " + where, exact: true });
    await expect(button).toHaveAttribute("aria-pressed", String(!hidden));
    await button.click();
    await expect(button).toHaveAttribute("aria-pressed", String(hidden));
    await expect(page.getByRole("switch", { name: "Show orchard", exact: true })).toBeChecked();
    await page.keyboard.press("Escape");
    await expect(nav).toHaveCount(0);
  };
  await check(true);
  await toggle("project", true);
  await check(false);
  await toggle("environment", true);
  await toggle("project", false);
  await check(false);
  await toggle("environment", false);
  await check(true);
  expect(JSON.parse(readFileSync(join(root, "settings.json"), "utf8")).disabled_skills ?? []).toEqual([]);
  expect(shared.model.requests).toHaveLength(1);
});
