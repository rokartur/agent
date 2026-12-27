import type { Steps } from "../steps";

export default {
  then: {
    open: { web: (page) => page.mouse.move(450, 440), gpui: ["move 450 440"] },
    close: { web: (page) => page.getByRole("button", { name: "Dismiss" }).first().hover(), gpui: ["move 601 421"] },
  },
} satisfies Steps;
