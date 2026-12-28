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
  moves: {
    comes: {
      web: (page) => page.getByRole("button", { name: "Short" }).hover().then(() => page.waitForTimeout(336)),
      gpui: ["move label:Short", "wait 336"],
    },
    next: { web: (page) => page.getByRole("button", { name: "Long" }).hover(), gpui: ["move label:Long"] },
    leaves: { web: (page) => page.mouse.move(1, 1), gpui: ["move 1 1"] },
    focus: { web: (page) => page.keyboard.press("Tab"), gpui: ["key tab"] },
  },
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
