import type { Steps } from "../steps";

export default {
  size: [768, 1400],
  then: {
    manage: {
      web: (page) => page.getByRole("button", { name: "Manage Build box" }).click(),
      gpui: ['click label:"Manage Build box"'],
    },
    add: {
      web: (page) => page.getByRole("button", { name: "Add environment" }).click(),
      gpui: ['click label:"Add environment"'],
    },
  },
} satisfies Steps;
