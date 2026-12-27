import type { Steps } from "../steps";

export default {
  then: {
    hover: { web: (page) => page.getByRole("button", { name: "Dark" }).hover(), gpui: ["move label:Dark"] },
    click: { web: (page) => page.getByRole("button", { name: "Dark" }).click(), gpui: ["click label:Dark"] },
    focus: { web: (page) => page.keyboard.press("ArrowRight"), gpui: ["key right"] },
    end: { web: (page) => page.keyboard.press("End"), gpui: ["key end"] },
  },
} satisfies Steps;
