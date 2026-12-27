import type { Steps } from "../steps";

export default {
  size: [1200, 860],
  then: {
    options: { web: (page) => page.getByRole("button", { name: "View options" }).click(), gpui: ['click label:"View options"'] },
    closed: { web: (page) => page.keyboard.press("Escape"), gpui: ["key escape", "wait 800"] },
    accepted: { web: (page) => page.getByRole("button", { name: "Accept", exact: true }).first().click(), gpui: ["click label:Accept nth=0"] },
  },
} satisfies Steps;
