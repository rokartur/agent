import type { Steps } from "../steps";

export default {
  size: [700, 600],
  then: {
    end: {
      web: async (page) => {
        await page.mouse.move(400, 300);
        await page.mouse.wheel(0, 9000);
      },
      gpui: ["move 400 300", "scroll 400 300 0 -9000"],
    },
  },
} satisfies Steps;
