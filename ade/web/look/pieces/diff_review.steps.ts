import type { Steps } from "../steps";

export default {
  size: [1000, 860],
  then: {
    hover: { web: (page) => page.mouse.move(700, 150), gpui: ["move 700 150"] },
    compose: { web: (page) => page.mouse.click(290, 208), gpui: ["click 290 208"] },
    chosen: { web: (page) => page.keyboard.press("Escape"), gpui: ["key escape"] },
    expanded: { web: (page) => page.getByRole("button", { name: "Show 20 more lines above" }).first().click(), gpui: ['click label:"Show 20 more lines above the next change" nth=0'] },
    scrolled: {
      web: async (page) => {
        await page.mouse.move(700, 500);
        await page.mouse.wheel(0, 300);
      },
      gpui: ["move 700 500", "scroll 700 500 0 -300"],
    },
    end: {
      web: async (page) => {
        await page.mouse.wheel(0, 9000);
      },
      // The list knows the heights of the rows on the way only once it drew them.
      gpui: ["scroll 700 500 0 -9000", "scroll 700 500 0 -9000"],
    },
  },
} satisfies Steps;
