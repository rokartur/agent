import { paintedTheme } from "./theme";
import AxeBuilder from "@axe-core/playwright";
import { expect, newHome, seedIndex, test } from "./app";

function auditHome() {
  const home = newHome();
  seedIndex(home, [
    { id: "audit", title: "Accessibility", cwd: home, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
  return home;
}

test("the session workspace has no serious accessibility violations in either theme", async ({ launch }) => {
  const { page } = await launch(auditHome());
  await expect(page.getByRole("textbox", { name: "Message" })).toBeVisible();
  for (const colorScheme of ["light", "dark"] as const) {
    await paintedTheme(page, colorScheme);
    const { violations } = await new AxeBuilder({ page }).setLegacyMode().analyze();
    expect(violations.filter(({ impact }) => impact === "serious" || impact === "critical")).toEqual([]);
  }
});

test("NAV-06: changing system motion during a turn stops and resumes the working indicator", async ({ launch }) => {
  const { page } = await launch(auditHome());
  await page.emulateMedia({ reducedMotion: "no-preference" });
  const field = page.getByRole("textbox", { name: "Message" });
  await field.fill("hold");
  await field.press("Enter");
  const stop = page.getByRole("button", { name: "Stop", exact: true });
  await expect(stop).toBeVisible();
  const spinner = page.getByRole("img", { name: "Working", exact: true }).locator(".sb-spinner");
  const spinning = () =>
    spinner.evaluate((el) => el.getAnimations().some((animation) => animation.playState === "running"));
  await expect.poll(spinning).toBe(true);
  for (const theme of ["light", "dark"] as const) {
    await paintedTheme(page, theme);
    await expect(spinner).toBeVisible();
    await expect.poll(spinning).toBe(false);
    await spinner.evaluate(async (el) => {
      for (let i = 0; i < 8; i++) {
        await new Promise(requestAnimationFrame);
        if (!el.isConnected || el.getAnimations().length || getComputedStyle(el).transform !== "none")
          throw new Error("The reduced-motion spinner must remain still and visible.");
      }
    });
    const { violations } = await new AxeBuilder({ page }).setLegacyMode().analyze();
    expect(violations.filter(({ impact }) => impact === "serious" || impact === "critical")).toEqual([]);
  }
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await expect.poll(spinning).toBe(true);
  await stop.click();
  await expect(spinner).toHaveCount(0);
});

test("NAV-07: heading controls keep their size and show a focus ring only for keyboard navigation in both themes", async ({
  launch,
}) => {
  const { page } = await launch(auditHome());
  const terminal = page.getByRole("button", { name: "New terminal", exact: true });
  const details = page.getByRole("button", { name: "Toggle thread details panel", exact: true });
  for (const theme of ["light", "dark"] as const) {
    await paintedTheme(page, theme);
    for (const control of [terminal, details]) {
      await expect(control).toBeVisible();
      expect(await control.boundingBox()).toMatchObject({ width: 28, height: 28 });
    }
    await page.getByRole("textbox", { name: "Message" }).click();
    // Release outside the button so it takes pointer focus without launching a shell.
    await terminal.hover();
    await page.mouse.down();
    await page.mouse.move(1, 1);
    await page.mouse.up();
    await expect(terminal).toBeFocused();
    await expect(terminal).toHaveCSS("outline-style", "none");
    await expect(terminal).toHaveCSS("box-shadow", "none");
    await page.keyboard.press("Tab");
    await expect(details).toBeFocused();
    await expect(details).toHaveCSS("outline-style", "solid");
    await page.keyboard.press("Shift+Tab");
    await expect(terminal).toBeFocused();
    await expect(terminal).toHaveCSS("outline-style", "solid");
    await expect(terminal).not.toHaveCSS("outline-width", "0px");
    expect(await terminal.boundingBox()).toMatchObject({ width: 28, height: 28 });
  }
});
