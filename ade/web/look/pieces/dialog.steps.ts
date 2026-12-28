import type { Steps } from "../steps";

export default {
  then: {
    open: { web: (page) => page.getByRole("button", { name: "Rename" }).click(), gpui: ["click label:Rename"] },
    hover: { web: (page) => page.getByRole("button", { name: "Close" }).hover(), gpui: [`move "label:Close dialog"`] },
    tab: { web: (page) => page.keyboard.press("Tab"), gpui: ["key tab"] },
    alert: { web: (page) => page.getByRole("button", { name: "Delete…" }).click(), gpui: ["click label:Delete…"] },
    closed: { web: (page) => page.keyboard.press("Escape"), gpui: ["key escape"] },
  },
} satisfies Steps;
