import type { Steps } from "../steps";

export default {
  then: {
    hover: { web: (page) => page.getByLabel("Notes").hover(), gpui: ["move 450 100"] },
    focus: { web: (page) => page.getByLabel("Message").click(), gpui: ["click 100 90"] },
    typed: { web: (page) => page.keyboard.type("One line\nand another"), gpui: ['type "One line\\nand another"'] },
  },
} satisfies Steps;
