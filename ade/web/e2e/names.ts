import type { Page } from "@playwright/test";

/** The controls in `scope`, the whole window by default, that say nothing to a screen reader. It asks of the app what
 * axe asked of the page; the colors, which axe checked too, the pieces and scenes of `web/look` compare. */
export const nameless = (page: Page, scope = "body") =>
  page.locator(scope).evaluate((node) =>
    [...node.querySelectorAll("button, a, input, textarea, select, img, dialog, [role=progressbar], [role=radiogroup]")]
      .filter((one) => !(one.getAttribute("aria-label") ?? one.getAttribute("placeholder") ?? one.textContent)?.trim())
      .map((one) => `${one.getAttribute("role")} ${one.getAttribute("id")}`),
  );
