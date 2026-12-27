import type { Steps } from "../steps";

export default {
  size: [640, 560],
  then: {
    hover: { web: (page) => page.getByLabel("Dismiss device error").hover(), gpui: ['move label:"Dismiss device error"'] },
    focus: { web: (page) => page.keyboard.press("Shift+Tab"), gpui: ["key shift-tab"] },
  },
} satisfies Steps;
