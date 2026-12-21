import { paintedTheme } from "./theme";
import AxeBuilder from "@axe-core/playwright";
import { expect, newHome, seedIndex, test } from "./app";

test("the session workspace has no serious accessibility violations in either theme", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [
    { id: "audit", title: "Accessibility", cwd: home, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
  const { page } = await launch(home);
  await expect(page.getByRole("textbox", { name: "Message" })).toBeVisible();
  for (const colorScheme of ["light", "dark"] as const) {
    await paintedTheme(page, colorScheme);
    const { violations } = await new AxeBuilder({ page }).setLegacyMode().analyze();
    expect(violations.filter(({ impact }) => impact === "serious" || impact === "critical")).toEqual([]);
  }
});
