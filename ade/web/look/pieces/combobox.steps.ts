import type { Steps } from "../steps";

export default {
  then: {
    hover: { web: (page) => page.getByRole("combobox", { name: "Chosen" }).hover(), gpui: ["move 100 136"] },
    open: { web: (page) => page.keyboard.press("Tab"), gpui: ["key tab"] },
    down: { web: (page) => page.keyboard.press("ArrowUp"), gpui: ["key up"] },
    typed: { web: (page) => page.keyboard.type("m1"), gpui: ["type m1"] },
    none: { web: (page) => page.keyboard.type("x"), gpui: ["type x"] },
    chosen: {
      web: async (page) => {
        for (const key of ["Backspace", "ArrowDown", "ArrowDown", "Enter"]) await page.keyboard.press(key);
      },
      gpui: ["key backspace", "key down", "key down", "key enter"],
    },
    other: { web: (page) => page.getByRole("combobox", { name: "Chosen" }).click(), gpui: ["click 100 136"] },
  },
} satisfies Steps;
