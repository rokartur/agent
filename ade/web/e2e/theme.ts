import type { Page } from "@playwright/test";
import { expect } from "@playwright/test";

/** The window in that theme, two frames after it changed: with less motion nothing fades into it. */
export async function paintedTheme(page: Page, colorScheme: "light" | "dark") {
  await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
  await expect(page.locator("html")).toHaveAttribute("data-theme", colorScheme);
  await page.evaluate(async () => {
    for (let frame = 0; frame < 2; frame++) await new Promise(requestAnimationFrame);
  });
}
