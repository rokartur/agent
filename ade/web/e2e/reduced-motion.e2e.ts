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
  await expect.poll(() => footer.textContent()).not.toBe(first);
  await app.page.emulateMedia({ reducedMotion: "reduce" });
  await expect(footer).toHaveText("Working");
  await app.quit();
});

test("a theme change under reduced motion starts transitions only where the design has one", async ({ launch }) => {
  const app = await launch(newHome());
  const root = app.page.locator("html");
  await app.page.emulateMedia({ colorScheme: "light", reducedMotion: "reduce" });
  await expect(root).toHaveAttribute("data-theme", "light");
  await expect(root).toHaveAttribute("data-reduced-motion", "true");
  // Plain text inherits its color. The other element names the property it moves, so the kit still hears it end.
  await app.page.evaluate(() => {
    const plain = document.createElement("p");
    const named = document.createElement("p");
    named.style.transitionProperty = "color";
    const seen: string[] = [];
    for (const [name, element] of Object.entries({ plain, named })) {
      element.textContent = name;
      element.addEventListener("transitionrun", (event) => seen.push(name + " " + event.propertyName));
      document.body.append(element);
    }
    Object.assign(window, { transitionsSeen: seen });
  });
  await app.page.emulateMedia({ colorScheme: "dark", reducedMotion: "reduce" });
  await expect(root).toHaveAttribute("data-theme", "dark");
  const seen = () => app.page.evaluate(() => (window as unknown as { transitionsSeen: string[] }).transitionsSeen);
  await expect.poll(seen).toContain("named color");
  expect((await seen()).filter((entry) => entry.startsWith("plain"))).toEqual([]);
  await app.quit();
});
