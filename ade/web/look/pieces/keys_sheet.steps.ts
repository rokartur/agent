import type { Steps } from "../steps";

const reload = 'li[aria-label="Force reload"] button';

export default {
  size: [800, 640],
  then: {
    open: { web: (page) => page.getByRole("button", { name: "Shortcuts" }).click(), gpui: ["click label:Shortcuts"] },
    hover: { web: (page) => page.locator(reload).first().hover(), gpui: ["move label:⇧⌘R", "wait 100"] },
    recording: { web: (page) => page.locator(reload).first().click(), gpui: ["click label:⇧⌘R"] },
    taken: { web: (page) => page.keyboard.press("Meta+n"), gpui: ["key cmd-n"] },
    stopped: { web: (page) => page.keyboard.press("Escape"), gpui: ["key escape"] },
  },
} satisfies Steps;
