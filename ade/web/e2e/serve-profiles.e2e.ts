import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { dialog, openSource, submit } from "./serve-command-fixture";
import { expect, test, type Shared } from "./serve-fixture";

async function openSettings(shared: Shared) {
  const { page } = await openSource(shared);
  await submit(page, "/settings ");
  const panel = dialog(page, "/settings");
  const tab = (name: string) => panel.getByRole("tab", { name, exact: true });
  await expect(tab("Config")).toHaveAttribute("aria-selected", "true");
  const current = panel.locator("[data-row-index][aria-current=true]");
  const read = () => JSON.parse(readFileSync(join(shared.home, ".agents", "settings.json"), "utf8"));
  const press = async (key: string) => {
    await page.keyboard.press(key);
    await expect(panel.locator("[aria-busy=false]")).toBeVisible();
  };
  return { page, panel, tab, current, read, press };
}

test("PKEY-09: navigate settings, filter, cycle and reorder session providers", async ({ shared }) => {
  const { page, panel, current, read, press, tab } = await openSettings(shared);
  await expect(current).toContainText("Auto-compact");
  const before = await current.innerText();
  await press("Space");
  await expect(current).not.toHaveText(before);
  await press("Enter");
  await expect(current).toHaveText(before);
  await press("ArrowDown");
  await expect(current).toContainText("Model");
  await press("ArrowUp");
  await expect(current).toHaveText(before);
  await press("PageDown");
  await expect(current).not.toHaveText(before);
  await press("PageUp");
  await expect(current).toHaveText(before);
  await press("End");
  await expect(current).not.toHaveText(before);
  await press("Home");
  await expect(current).toHaveText(before);
  await press("/");
  const search = panel.getByPlaceholder("Filter choices");
  await expect(search).toHaveValue("");
  const sort = read().provider_sort;
  await page.keyboard.type("Provider order");
  await expect(search).toHaveValue("Provider order");
  expect(read().provider_sort).toBe(sort);
  await expect(current).toContainText("Provider order");
  await press("Enter");
  await expect(tab("Models")).toHaveAttribute("aria-selected", "true");
  const first = await current.innerText();
  await press("Shift+ArrowDown");
  await expect(current).toHaveAttribute("data-row-index", "1");
  expect(read().provider_order[1]).toBe(first);
  await press("Tab");
  await expect(tab("Web search")).toHaveAttribute("aria-selected", "true");
  await press("Shift+Tab");
  await expect(tab("Models")).toHaveAttribute("aria-selected", "true");
  await press("Escape");
  await expect(current).toContainText("Provider order");
  await page.keyboard.type("prvdr ord");
  await expect(current).toContainText("Provider order");
  await press("Escape");
  await page.keyboard.type("Theme");
  await expect(search).toHaveValue("Theme");
  await press("Escape");
  await expect(search).toHaveValue("");
  await page.keyboard.press("Escape");
  await expect(panel).toBeHidden();
  expect(shared.model.requests).toHaveLength(1);
});

test("PKEY-10: copy full report, switch date ranges and focus the Stats breakdown", async ({ shared }) => {
  const { page, panel, tab, press } = await openSettings(shared);
  const copied = await page.evaluateHandle(() => {
    const texts: string[] = [];
    Object.defineProperty(navigator, "clipboard", {
      value: {
        writeText: async (value: string) => {
          texts.push(value);
        },
      },
      configurable: true,
    });
    return texts;
  });
  await press("ArrowLeft");
  await expect(tab("Status")).toHaveAttribute("aria-selected", "true");
  const report = panel.locator("pre");
  await expect(report).toContainText("Session ID:");
  await press("Control+s");
  await expect.poll(() => copied.evaluate((texts) => texts[0])).toBe(await report.textContent());
  await press("ArrowRight");
  await expect(tab("Config")).toHaveAttribute("aria-selected", "true");
  await press("Tab");
  await expect(report).toContainText("Last 24 hours");
  await press("w");
  await expect(report).toContainText("Last 7 days");
  await press("d");
  await expect(report).toContainText("Last 24 hours");
  await press("ArrowRight");
  await expect(tab("Stats")).toHaveAttribute("aria-selected", "true");
  for (const range of ["Last 7 days", "Last 30 days", "All time"]) {
    await press("r");
    await expect(panel.getByRole("button", { name: range })).toBeVisible();
  }
  await press("ArrowDown");
  await press("ArrowRight");
  await expect(panel.getByRole("button", { name: "Models", exact: true })).toHaveAttribute("aria-pressed", "true");
  await press("ArrowLeft");
  await expect(panel.getByRole("button", { name: "Overview" })).toHaveAttribute("aria-pressed", "true");
  await report.evaluate((node) => {
    node.style.maxHeight = "32px";
  });
  await press("PageDown");
  await expect.poll(() => report.evaluate((node) => node.scrollTop)).toBeGreaterThan(0);
  await press("Control+s");
  await expect.poll(() => copied.evaluate((texts) => texts[1])).toBe(await report.textContent());
  await press("PageUp");
  await expect.poll(() => report.evaluate((node) => node.scrollTop)).toBe(0);
  await press("ArrowUp");
  await press("ArrowRight");
  await expect(tab("Skill Profiles")).toHaveAttribute("aria-selected", "true");
  expect(shared.model.requests).toHaveLength(1);
});

test("PKEY-11: create, rename and delete an active profile, then toggle repository and individual skills", async ({
  shared,
}) => {
  const root = join(shared.home, ".agents");
  for (const name of ["orchard", "pear"]) {
    const dir = join(root, "skills", name);
    mkdirSync(dir, { recursive: true });
    writeFileSync(join(dir, "SKILL.md"), "---\nname: " + name + "\ndescription: Check trees\n---\nCheck trees.");
  }
  writeFileSync(
    join(root, ".skill-lock.json"),
    JSON.stringify({ skills: { orchard: { source: "team/fruit" }, pear: { source: "team/fruit" } } }),
  );
  const { page, panel, current, read, press, tab } = await openSettings(shared);
  await press("Shift+Tab");
  await expect(tab("Status")).toHaveAttribute("aria-selected", "true");
  await press("ArrowLeft");
  await expect(current).toHaveText("New skill profile");
  const name = panel.getByRole("textbox", { name: "Profile name" });
  await press("Enter");
  await name.fill("bad/name");
  await press("Enter");
  await expect(panel.getByRole("status")).toContainText("40 letters");
  expect(read().skill_profiles?.["bad/name"]).toBeUndefined();
  await name.fill("garden care");
  await press("Enter");
  await expect(current).toContainText("garden-care");
  await press("Space");
  await expect(current).toContainText("✓ garden-care");
  expect(read().active_profiles).toEqual(["garden-care"]);
  await press("r");
  await expect(name).toHaveValue("garden-care");
  await name.fill("cancelled");
  await press("Escape");
  await expect(current).toContainText("garden-care");
  await press("r");
  await expect(name).toHaveValue("garden-care");
  await name.fill("fruit");
  await press("Enter");
  await expect(current).toContainText("✓ fruit");
  expect(read().active_profiles).toEqual(["fruit"]);
  await press("ArrowDown");
  await expect(current).toHaveText("New skill profile");
  await press("ArrowUp");
  await press("Enter");
  await expect(current).toContainText("orchard");
  await press("ArrowDown");
  await expect(current).toContainText("pear");
  await press("ArrowUp");
  await expect(current).toContainText("orchard");
  await page.keyboard.type("team/fruit");
  await expect(current).toContainText("orchard");
  const filter = panel.getByPlaceholder("Filter skills");
  await filter.fill("");
  await page.keyboard.type("pear");
  await expect(current).toContainText("pear");
  await press("Enter");
  await expect(current).toContainText("✓ pear");
  expect(read().skill_profiles.fruit).toEqual(["team/fruit"]);
  await press("Space");
  await expect(current).not.toContainText("✓");
  expect(read().skill_profiles.fruit).toEqual(["orchard"]);
  await press("Escape");
  await expect(current).toContainText("✓ fruit");
  await press("d");
  await expect(panel).toContainText("Press D again");
  await press("ArrowUp");
  await expect(panel).not.toContainText("Press D again");
  await press("d");
  await expect(panel).toContainText("Press D again");
  await press("d");
  await expect(current).toHaveText("New skill profile");
  expect(read().active_profiles ?? []).toEqual([]);
  expect(read().skill_profiles?.fruit).toBeUndefined();
  expect(shared.model.requests).toHaveLength(1);
});
