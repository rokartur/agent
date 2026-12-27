import type { Steps } from "../steps";

export default {
  then: {
    hover: { web: (page) => page.getByRole("tab", { name: "Agents" }).first().hover(), gpui: ["move label:Agents nth=0"] },
    click: { web: (page) => page.getByRole("tab", { name: "Agents" }).first().click(), gpui: ["click label:Agents nth=0"] },
    focus: { web: (page) => page.keyboard.press("ArrowRight"), gpui: ["key right"] },
    around: { web: (page) => page.keyboard.press("ArrowRight"), gpui: ["key right"] },
  },
} satisfies Steps;
