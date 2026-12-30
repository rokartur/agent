import { expect, newHome, seedIndex, test } from "./app";

test("the running turn clock follows changes to reduced motion", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [
    { id: "motion", title: "Motion", updated: 1, cwd: home, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  await app.page.emulateMedia({ reducedMotion: "reduce" });
  const composer = thread.getByRole("textbox", { name: "Message" });
  await composer.fill("hold");
  await composer.press("Enter");
  const footer = thread.locator('[data-row="footer"]');
  await expect(footer).toHaveText("Working");
  await app.page.emulateMedia({ reducedMotion: "no-preference" });
  await expect(footer).toHaveText(/Working for\s*\d+s/);
  const first = await footer.textContent();
  await expect.poll(() => footer.textContent(), { timeout: 20000 }).not.toBe(first);
  await app.page.emulateMedia({ reducedMotion: "reduce" });
  await expect(footer).toHaveText("Working");
  await app.quit();
});
