import type { Steps } from "../steps";

export default {
  then: {
    hover: { web: (page) => page.getByRole("button", { name: "secondary" }).nth(1).hover(), gpui: ['move label:secondary nth=1'] },
    focus: { web: (page) => page.keyboard.press("Tab"), gpui: ["key tab"] },
  },
} satisfies Steps;
