import type { Steps } from "../steps";

export default {
  size: [320, 480],
  then: {
    hover: { web: (page) => page.getByRole("treeitem", { name: "main.rs" }).hover(), gpui: ["move label:main.rs"] },
    chosen: { web: (page) => page.getByRole("treeitem", { name: "main.rs" }).click(), gpui: ["click label:main.rs"] },
    keys: {
      web: async (page) => {
        await page.keyboard.press("Home");
        await page.keyboard.press("ArrowDown");
      },
      gpui: ["key home", "key down"],
    },
  },
} satisfies Steps;
