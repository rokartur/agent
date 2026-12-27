import type { Steps } from "../steps";

export default {
  then: {
    hover: { web: (page) => page.getByLabel("Command").hover(), gpui: ["move 450 70"] },
    focus: { web: (page) => page.getByLabel("Name").click(), gpui: ["click 100 70"] },
    typed: { web: (page) => page.keyboard.type("Agent żółć"), gpui: ["type Agent żółć"] },
    selected: { web: (page) => page.keyboard.press("Meta+a"), gpui: ["key cmd-a"] },
    invalid: { web: (page) => page.getByLabel("Address").click(), gpui: ["click 200 162"] },
  },
} satisfies Steps;
