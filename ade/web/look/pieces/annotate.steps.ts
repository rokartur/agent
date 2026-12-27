import type { Page } from "@playwright/test";
import type { Steps } from "../steps";

const drag = async (page: Page, x: number, y: number, right: number, down: number) => {
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(right, down);
  await page.mouse.up();
};

export default {
  size: [900, 640],
  then: {
    open: { web: (page) => page.getByRole("button", { name: "Draw" }).click(), gpui: ["click label:Draw", "wait 400"] },
    arrow: {
      web: async (page) => {
        await page.keyboard.press("a");
        await drag(page, 400, 300, 480, 340);
      },
      gpui: ["key a", "drag 400 300 to 480 340"],
    },
    rectangle: {
      web: async (page) => {
        await page.keyboard.press("r");
        await drag(page, 420, 290, 500, 330);
      },
      gpui: ["key r", "drag 420 290 to 500 330"],
    },
  },
} satisfies Steps;
