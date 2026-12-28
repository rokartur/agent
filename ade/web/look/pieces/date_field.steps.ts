import type { Steps } from "../steps";

export default {
  then: {
    hover: { web: (page) => page.getByLabel("Day and time").hover(), gpui: ["move 450 70"] },
    focus: { web: (page) => page.getByLabel("Day", { exact: true }).focus(), gpui: ["key tab"] },
    next: { web: (page) => page.keyboard.press("Tab"), gpui: ["key tab"] },
  },
} satisfies Steps;
