import type { Page } from "@playwright/test";
import type { Steps } from "../steps";

/** The pointer leaves first: a tooltip may cover the next button, and stays while the pointer is on it. */
const hover = (name: string) => ({
  web: async (page: Page) => {
    await page.mouse.move(1, 1);
    await page.waitForTimeout(600);
    await page.getByRole("button", { name }).hover();
    await page.waitForTimeout(600);
  },
  gpui: ["move 1 1", "wait 600", `move label:${name}`, "wait 600"],
});

export default {
  then: {
    short: hover("Short"),
    long: hover("Long"),
    code: hover("Code"),
    rich: hover("Rich"),
    focus: {
      web: async (page) => {
        await page.mouse.move(1, 1);
        await page.waitForTimeout(600);
        await page.keyboard.press("Tab");
      },
      gpui: ["move 1 1", "wait 600", "key tab"],
    },
  },
} satisfies Steps;
