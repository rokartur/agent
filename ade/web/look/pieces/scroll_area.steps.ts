import type { Steps } from "../steps";

export default {
  then: {
    hover: { web: (page) => page.mouse.move(100, 100), gpui: ["move 100 100"] },
    scrolled: {
      web: async (page) => {
        await page.mouse.move(300, 100);
        await page.mouse.wheel(60, 90);
      },
      gpui: ["move 300 100", "scroll 300 100 -60 -90"],
    },
    track: { web: (page) => page.mouse.move(399, 60), gpui: ["move 399 60"] },
    focus: { web: (page) => page.mouse.move(1, 1).then(() => page.keyboard.press("Tab")), gpui: ["move 1 1", "key tab"] },
    plain: {
      web: async (page) => {
        await page.mouse.move(100, 280);
        await page.mouse.wheel(0, 60);
      },
      gpui: ["move 100 280", "scroll 100 280 0 -60"],
    },
    // The bar is there for half a second only: a wheel brings it back.
    plain_track: {
      web: async (page) => {
        await page.mouse.wheel(0, 20);
        await page.waitForTimeout(100);
        await page.mouse.move(196, 260);
      },
      gpui: ["scroll 100 280 0 -20", "wait 100", "move 196 260"],
    },
  },
} satisfies Steps;
