import type { Page } from "@playwright/test";
import type { Steps } from "../steps";

const row = (page: Page, title: string) => page.getByRole("group", { name: title, exact: true }).first();

export default {
  size: [960, 860],
  then: {
    adding: { web: (page) => page.getByRole("button", { name: "Add keybinding" }).click(), gpui: ['click label:"Add keybinding"'] },
    cancelled: { web: (page) => page.getByRole("button", { name: "Cancel new keybinding" }).click(), gpui: ['click label:"Cancel new keybinding"'] },
    search: {
      web: async (page) => {
        await page.getByRole("searchbox").click();
        await page.keyboard.type("sidebar");
      },
      gpui: ['click label:"Search keybindings"', "type sidebar"],
    },
    hover: { web: (page) => row(page, "Toggle sidebar").hover(), gpui: ["move 480 402"] },
    recording: { web: (page) => row(page, "Toggle sidebar").locator("[data-keybinding-capture]").click(), gpui: ['click label:"Keybinding for Toggle sidebar: ⇧⌘U"'] },
    taken: { web: (page) => page.keyboard.press("Meta+n"), gpui: ["key cmd-n"] },
  },
} satisfies Steps;
