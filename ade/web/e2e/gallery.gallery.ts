import { existsSync, readdirSync } from "node:fs";
import { expect, show, test } from "./app";
import { ICONLY } from "../icons";

test("the component page draws every @rokartur/ui demo in light and in dark", async ({ app }) => {
  const count = readdirSync("node_modules/@rokartur/ui/demos").filter((file) => file.endsWith(".tsx")).length;
  // Each demo is scrolled to and drawn in both themes, so the limit grows with the library.
  test.setTimeout(30_000 + count * 250);
  for (const theme of ["light", "dark"]) {
    await show(app, `/components?theme=${theme}`);
    await expect(app.locator("html")).toHaveAttribute("data-theme", theme);
    await expect(app.locator("[data-demo]")).toHaveCount(count, { timeout: 30_000 });
    // A demo runs only on screen, so the page scrolls to each and checks it there.
    const { checked, failed } = await app.evaluate(async () => {
      const failed: string[] = [];
      let checked = 0;
      for (const demo of document.querySelectorAll<HTMLElement>("[data-demo]")) {
        const started = performance.now();
        demo.scrollIntoView();
        const mounted = () => demo.querySelector("[data-on-screen]");
        while (!mounted()?.firstElementChild && performance.now() - started < 5_000) {
          await new Promise(requestAnimationFrame);
        }
        if (!mounted()?.firstElementChild || mounted()?.querySelector("[data-demo-error]"))
          failed.push(demo.dataset.demo!);
        checked++;
      }
      return { checked, failed };
    });
    expect({ checked, failed }).toEqual({ checked: count, failed: [] });
  }
});

test("icons are Iconly's with the submodule and Lucide's without it, beside every brand mark", async ({ app }) => {
  await show(app, "/components");
  const set = existsSync("../assets/iconly/Light") ? "iconly" : "lucide";
  const icons = app.getByRole("region", { name: set + " icons" }).locator("[data-icon]");
  const expected = Object.keys(ICONLY).sort();
  expect(expected.length).toBeGreaterThanOrEqual(136);
  await expect(icons).toHaveCount(expected.length);
  expect(await icons.evaluateAll((elements) => elements.map((item) => item.getAttribute("data-icon")).sort())).toEqual(
    expected,
  );
  const brands = readdirSync("../assets/brands").filter((file) => file.endsWith(".svg")).length;
  await expect(app.locator("[data-brand]")).toHaveCount(brands);
});
