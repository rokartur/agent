import type { Steps } from "../steps";

export default {
  size: [768, 1200],
  then: {
    invite: {
      web: (page) => page.getByRole("button", { name: "Invite…" }).click(),
      gpui: ["click label:Invite…"],
    },
    link: {
      web: async (page) => {
        await page.keyboard.press("Escape");
        await page.getByRole("button", { name: "Link…", exact: true }).click();
      },
      gpui: ["key escape", "wait 400", "click label:Link…"],
    },
    rename: {
      web: async (page) => {
        await page.keyboard.press("Escape");
        await page.getByRole("button", { name: "Rename Studio" }).click();
      },
      gpui: ["key escape", "wait 400", 'click label:"Rename Studio"'],
    },
    map: { 
      web: async (page) => {
        await page.keyboard.press("Escape");
        await page.getByText("Map", { exact: true }).click();
      },
      gpui: ["key escape", "wait 400", "click label:Map"],
    },
  },
} satisfies Steps;
