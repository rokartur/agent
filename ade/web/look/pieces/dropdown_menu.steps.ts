import type { Steps } from "../steps";

export default {
  then: {
    hover: { web: (page) => page.getByRole("button", { name: "Recent" }).hover(), gpui: ["move 60 40"] },
    open: { web: (page) => page.getByRole("button", { name: "With icon" }).click(), gpui: ["click 560 40"] },
    danger: { web: (page) => page.keyboard.press("End"), gpui: ["key end"] },
  },
} satisfies Steps;
