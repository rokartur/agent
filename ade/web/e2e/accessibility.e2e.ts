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
    await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
    await expect(page.locator("html")).toHaveAttribute("data-theme", colorScheme);
    // The theme attribute changes before Chromium paints the new inherited text colors.
    await page.evaluate(async () => {
      await new Promise(requestAnimationFrame);
      await Promise.all(
        document
          .getAnimations()
          .filter((animation) => animation instanceof CSSTransition)
          .map((animation) => animation.finished),
      );
      await new Promise(requestAnimationFrame);
    });
    const { violations } = await new AxeBuilder({ page }).setLegacyMode().analyze();
    expect(violations.filter(({ impact }) => impact === "serious" || impact === "critical")).toEqual([]);
  }
});

test("the keyboard menu restores focus to its session row or tab", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [
    { id: "audit", title: "Accessibility", cwd: home, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
  const app = await launch(home);
  const { page } = app;
  const tab = page.getByRole("tab", { name: "Files", exact: true });
  for (const target of [page.locator('[data-session="audit"]'), tab]) {
    await target.press("Shift+F10");
    await expect(page.getByRole("menu")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("menu")).toBeHidden();
    await expect(target).toBeFocused();
  }
  await tab.press("Enter");
  await expect(tab).toHaveAttribute("aria-selected", "true");
  await app.quit();
});
