import { expect, test } from "@playwright/test";
import type { PressureNotice } from "../src/diagnostics-bindings";
declare global {
  interface Window {
    showPressure: (notices: PressureNotice[]) => void;
  }
}
test("BAR-68/69/70: dismiss by episode or time and stop only the indicated turn", async ({ page }) => {
  await page.addInitScript(() =>
    Object.assign(window, { __TAURI_INTERNALS__: { transformCallback: () => 1, invoke: async () => 1 } }),
  );
  await page.route("**/pressure-harness.html", async (route) => {
    const response = await route.fetch();
    const html = (await response.text()).replace("/src/main.tsx", "/e2e/host-pressure-harness.tsx");
    await route.fulfill({ response, body: html });
  });
  await page.goto("/pressure-harness.html");
  const warning = page.locator("[data-host-pressure]");
  await expect(warning).toHaveAttribute("aria-label", /Low on memory/, { timeout: 12000 });
  await warning.click();
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  await button("Until it clears").click();
  await expect(warning).toHaveCount(0);
  await page.evaluate(() => {
    window.showPressure([{ kind: "memory", since: 100 }, { kind: "disk" }]);
  });
  await expect(warning).toHaveAttribute("aria-label", /Almost out of disk space/, { timeout: 12000 });
  await expect(warning).not.toHaveAttribute("aria-label", /Low on memory/);
  await warning.click();
  await expect(button("Until it clears")).toHaveCount(0);
  await expect(button("Until tomorrow")).toBeVisible();
  await button("For 1 hour").click();
  await expect(warning).toHaveCount(0);
  await page.evaluate(() => {
    window.showPressure([
      { kind: "memory", since: 101 },
      { kind: "cpu", since: 102 },
      { kind: "io", since: 103 },
      { kind: "disk" },
    ]);
  });
  await expect(warning).toHaveAttribute("aria-label", /Low on memory, Machine overloaded, Disk I\/O waits$/, {
    timeout: 12000,
  });
  await warning.click();
  await button("Force stop").click();
  await expect(page.getByRole("status")).toHaveText("t · turn1");
  await warning.click();
  await button("Until tomorrow").click();
  await expect(warning).toHaveCount(0);
  await page.reload();
  await expect(page.getByRole("status")).toHaveText("Ready");
  await expect(warning).toHaveCount(0);
});
