import type { Steps } from "../steps";

export default {
  size: [608, 1480],
  then: {
    wrap: { web: (page) => page.getByRole("button", { name: "Wrap lines" }).first().click(), gpui: ['click label:"Wrap lines" nth=0'] },
    all: { web: (page) => page.getByRole("button", { name: "Show all 40 lines" }).click(), gpui: ['click label:"Show all 40 lines"'] },
  },
} satisfies Steps;
