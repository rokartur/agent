import type { Steps } from "../steps";

export default {
  then: {
    hover: { web: (page) => page.getByRole("combobox", { name: "Many" }).hover(), gpui: ["move 100 180"] },
    focus: { web: (page) => page.keyboard.press("Tab"), gpui: ["key tab"] },
    open: { web: (page) => page.keyboard.press("ArrowDown"), gpui: ["key down"] },
    down: { web: (page) => page.keyboard.press("ArrowDown"), gpui: ["key down"] },
    chosen: { web: (page) => page.keyboard.press("Enter"), gpui: ["key enter"] },
    many: { web: (page) => page.getByRole("combobox", { name: "Many" }).click(), gpui: ["click 100 180"] },
    end: { web: (page) => page.keyboard.press("End"), gpui: ["key end"] },
  },
} satisfies Steps;
