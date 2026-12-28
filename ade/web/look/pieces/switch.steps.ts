import type { Steps } from "../steps";

export default {
  then: {
    hover: { web: (page) => page.getByLabel("Live").hover(), gpui: ["move label:Live"] },
    click: { web: (page) => page.getByLabel("Live").click(), gpui: ["click label:Live"] },
    focus: { web: (page) => page.keyboard.press("Tab"), gpui: ["key tab"] },
    space: { web: (page) => page.keyboard.press("Shift+Tab").then(() => page.keyboard.down("Space")), gpui: ["key shift-tab", "press Space"] },
    lift: { web: (page) => page.keyboard.up("Space"), gpui: ["lift Space"] },
  },
} satisfies Steps;
