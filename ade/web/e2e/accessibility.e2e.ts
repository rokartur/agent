import { paintedTheme } from "./theme";
import { expect, newHome, seedIndex, test } from "./app";
import { around, moves } from "./drawn";
import AxeBuilder from "./gpui/axe";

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
    expect(violations).toEqual([]);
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
  const spinning = () => moves(spinner);
  await expect.poll(spinning).toBe(true);
  for (const theme of ["light", "dark"] as const) {
    await paintedTheme(page, theme);
    await expect(spinner).toBeVisible();
    await expect.poll(spinning).toBe(false);
    expect(await moves(spinner, 8), "the reduced-motion spinner remains still").toBe(false);
    const { violations } = await new AxeBuilder({ page }).setLegacyMode().analyze();
    expect(violations).toEqual([]);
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
    await page.mouse.move(1, 1);
    const plain = { terminal: await around(terminal), details: await around(details) };
    // Release outside the button so it takes pointer focus without launching a shell.
    await terminal.hover();
    await page.mouse.down();
    await page.mouse.move(1, 1);
    await page.mouse.up();
    await expect(terminal).toBeFocused();
    await expect.poll(() => around(terminal), { message: "a pointer shows no ring" }).toBe(plain.terminal);
    await page.keyboard.press("Tab");
    await expect(details).toBeFocused();
    await expect.poll(() => around(details), { message: "the keyboard shows one" }).not.toBe(plain.details);
    await page.keyboard.press("Shift+Tab");
    await expect(terminal).toBeFocused();
    await expect.poll(() => around(terminal)).not.toBe(plain.terminal);
    await expect.poll(() => around(details), { message: "and takes it along" }).toBe(plain.details);
    expect(await terminal.boundingBox()).toMatchObject({ width: 28, height: 28 });
  }
});
