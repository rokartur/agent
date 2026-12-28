import type { Steps } from "../steps";

const press = (key: string) => (page: import("@playwright/test").Page) => page.keyboard.press(key);

export default {
  then: {
    open: { web: (page) => page.getByRole("button", { name: "More" }).click(), gpui: ["click label:More"] },
    down: { web: press("ArrowDown"), gpui: ["key down"] },
    submenu: { web: async (page) => { await press("s")(page); await press("o")(page); await press("ArrowRight")(page); }, gpui: ["key s", "key o", "key right"] },
    last: { web: async (page) => { await press("Escape")(page); await press("End")(page); }, gpui: ["key escape", "key end"] },
    close: { web: press("Escape"), gpui: ["key escape"] },
  },
} satisfies Steps;
