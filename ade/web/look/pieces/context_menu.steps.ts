import type { Steps } from "../steps";

export default {
  then: {
    open: { web: (page) => page.mouse.click(60, 44, { button: "right" }), gpui: ["click 60 44 right"] },
    hover: { web: (page) => page.mouse.move(120, 72), gpui: ["move 120 72"] },
    danger: { web: (page) => page.keyboard.press("End"), gpui: ["key end"] },
    edge: { web: async (page) => { await page.keyboard.press("Escape"); await page.mouse.click(200, 44, { button: "right" }); }, gpui: ["key escape", "wait 200", "click 200 44 right"] },
  },
} satisfies Steps;
