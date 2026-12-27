import type { Steps } from "../steps";

export default {
  then: {
    hover: { web: (page) => page.getByRole("radio", { name: "Work" }).hover(), gpui: ["move label:Work"] },
    click: { web: (page) => page.getByRole("radio", { name: "Work" }).click(), gpui: ["click label:Work"] },
    focus: { web: (page) => page.keyboard.press("ArrowDown"), gpui: ["key down"] },
  },
} satisfies Steps;
