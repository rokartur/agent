import type { Steps } from "../steps";

export default {
  then: {
    hover: { web: (page) => page.mouse.move(80, 80), gpui: ["move 80 80"] },
    narrow: { web: (page) => page.mouse.move(611, 80), gpui: ["move 611 80"] },
    off: { web: (page) => page.getByRole("button", { name: /Input/ }).click(), gpui: ['click label:"Input 16.4%"'] },
    away: { web: (page) => page.mouse.move(1, 1), gpui: ["move 1 1"] },
  },
} satisfies Steps;
