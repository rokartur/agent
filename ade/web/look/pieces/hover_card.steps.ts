import type { Page } from "@playwright/test";
import type { Steps } from "../steps";

const rest = (page: Page) => page.waitForTimeout(700);

export default {
  then: {
    open: {
      web: async (page) => {
        await page.getByRole("button", { name: "Session" }).hover();
        await rest(page);
      },
      gpui: ["move label:Session", "wait 700"],
    },
    next: {
      web: async (page) => {
        await page.getByRole("button", { name: "Beside" }).hover();
        await rest(page);
      },
      gpui: ["move label:Beside", "wait 700"],
    },
    closed: { web: (page) => page.keyboard.press("Escape"), gpui: ["key escape"] },
    away: { web: (page) => page.mouse.move(600, 400), gpui: ["move 600 400"] },
    keyboard: { web: (page) => page.keyboard.press("Tab"), gpui: ["key tab"] },
  },
} satisfies Steps;
