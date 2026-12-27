import type { Steps } from "../steps";

export default {
  then: {
    hover: { web: (page) => page.getByLabel("Live").hover(), gpui: ["move label:Live"] },
    click: { web: (page) => page.getByLabel("Live").click(), gpui: ["click label:Live"] },
    focus: { web: (page) => page.keyboard.press("Tab"), gpui: ["key tab"] },
  },
} satisfies Steps;
