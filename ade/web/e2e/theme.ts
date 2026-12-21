import type { Page } from "@playwright/test";
import { expect } from "@playwright/test";

/** The theme attribute changes before the first paint. Chromium may cancel a
 * transition when an async result replaces its element. Re-read the active
 * transitions after every paint, including any started by the replacement. */
export async function paintedTheme(page: Page, colorScheme: "light" | "dark") {
  await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
  await expect(page.locator("html")).toHaveAttribute("data-theme", colorScheme);
  await page.evaluate(async () => {
    const nextPaint = () => new Promise(requestAnimationFrame);
    let quietFrames = 0;
    while (quietFrames < 2) {
      await nextPaint();
      const changing = document
        .getAnimations()
        .some(
          (animation) => animation instanceof CSSTransition && (animation.pending || animation.playState === "running"),
        );
      quietFrames = changing ? 0 : quietFrames + 1;
    }
  });
}
