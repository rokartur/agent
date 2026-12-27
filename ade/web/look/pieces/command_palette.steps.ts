import type { Page } from "@playwright/test";
import type { Steps } from "../steps";

const field = (page: Page, placeholder: string) => page.getByPlaceholder(placeholder);

export default {
  size: [1224, 640],
  then: {
    focus: { web: (page) => field(page, "Run a command...").click(), gpui: ["click 200 52"] },
    down: {
      web: async (page) => {
        for (let count = 0; count < 3; count++) await page.keyboard.press("ArrowDown");
      },
      gpui: ["key down", "key down", "key down"],
    },
    end: { web: (page) => page.keyboard.press("End"), gpui: ["key end"] },
    typed: { web: (page) => page.keyboard.type("svg"), gpui: ["type svg"] },
    none: { web: (page) => page.keyboard.type("x"), gpui: ["type x"] },
    cleared: { web: (page) => page.keyboard.press("Escape"), gpui: ["key escape"] },
    plain: {
      web: async (page) => {
        await field(page, "Jump to a session...").click();
        await page.keyboard.type("port");
      },
      gpui: ["click 800 52", "type port"],
    },
    plain_none: { web: (page) => page.keyboard.type("x"), gpui: ["type x"] },
    lines: {
      web: async (page) => {
        await field(page, "Search the files...").click();
        await page.keyboard.type("kit");
      },
      gpui: ["click 800 200", "type kit"],
    },
  },
} satisfies Steps;
