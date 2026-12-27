import type { Page } from "@playwright/test";
import type { Steps } from "../steps";

const hover = (name: string) => ({
  web: async (page: Page) => {
    await page.getByRole("button", { name }).hover();
    await page.waitForTimeout(600);
  },
  gpui: [`move label:${name}`, "wait 600"],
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
