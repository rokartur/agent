import type { Steps } from "../steps";

export default {
  size: [768, 1200],
  then: {
    link: {
      // A popup opened without its button leaves the web's `autoFocus` without effect: the field is given the focus that asks for.
      web: async (page) => {
        await page.getByRole("button", { name: "Create link" }).click();
        await page.getByRole("textbox", { name: "Client label (optional)" }).focus();
      },
      gpui: ['click label:"Create link"'],
    },
    off: {
      web: async (page) => {
        await page.keyboard.press("Escape");
        await page.getByRole("switch", { name: "Client access", exact: true }).click();
      },
      gpui: ["key escape", "wait 400", 'click role:switch label:"Client access"'],
    },
  },
} satisfies Steps;
