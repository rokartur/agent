import type { Steps } from "../steps";

export default {
  size: [500, 480],
  moves: {
    fold: { web: (page) => page.getByRole("treeitem", { name: "src" }).first().click(), gpui: ["click 60 36"] },
    unfold: { web: (page) => page.getByRole("treeitem", { name: "src" }).first().click(), gpui: ["click 60 36"] },
    again: { web: (page) => page.getByRole("treeitem", { name: "web" }).first().click(), gpui: ["click 60 156"] },
  },
  then: {
    hover: { web: (page) => page.getByRole("treeitem", { name: "main.rs" }).hover(), gpui: ["move 100 84"] },
    chosen: { web: (page) => page.getByRole("treeitem", { name: "main.rs" }).click(), gpui: ["click 100 84"] },
    keys: {
      web: async (page) => {
        await page.keyboard.press("Home");
        await page.keyboard.press("ArrowDown");
      },
      gpui: ["key home", "key down"],
    },
  },
} satisfies Steps;
