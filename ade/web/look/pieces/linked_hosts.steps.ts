import type { Steps } from "../steps";

export default {
  size: [768, 1200],
  then: {
    invite: {
      // A popup opened without its button leaves the web's `autoFocus` without effect: the field is given the focus that asks for.
      web: async (page) => {
        await page.getByRole("button", { name: "Invite…" }).click();
        await page.getByRole("dialog").getByRole("textbox", { name: "Computer (optional)" }).focus();
      },
      gpui: ["click label:Invite…"],
    },
    link: {
      web: async (page) => {
        await page.keyboard.press("Escape");
        await page.getByRole("button", { name: "Link…", exact: true }).click();
        await page.getByRole("dialog").getByRole("textbox", { name: "Address" }).focus();
      },
      gpui: ["key escape", "wait 400", "click label:Link…"],
    },
    rename: {
      web: async (page) => {
        await page.keyboard.press("Escape");
        await page.getByRole("button", { name: "Rename Studio" }).click();
        await page.getByRole("dialog").getByRole("textbox", { name: "Name" }).focus();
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
