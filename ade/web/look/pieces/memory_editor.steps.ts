import type { Steps } from "../steps";

export default {
  size: [960, 780],
  then: {
    open: { web: (page) => page.getByRole("button", { name: "Memory", exact: true }).click(), gpui: ["click label:Memory"] },
    changed: { web: (page) => page.keyboard.type("New. "), gpui: ['type New. '] },
    asks: { web: (page) => page.keyboard.press("Escape"), gpui: ["key escape"] },
  },
} satisfies Steps;
