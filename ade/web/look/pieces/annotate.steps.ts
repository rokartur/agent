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
        await drag(page, 380, 350, 440, 410);
      },
      gpui: ["key a", "drag 380 350 to 440 410"],
    },
    rectangle: {
      web: async (page) => {
        await page.keyboard.press("r");
        await drag(page, 460, 350, 520, 410);
      },
      gpui: ["key r", "drag 460 350 to 520 410"],
    },
    // The ring of the dialog itself, after a key.
    erase: { web: (page) => page.keyboard.press("e"), gpui: ["key e"] },
  },
} satisfies Steps;
