import type { Steps } from "../steps";

export default {
  size: [768, 1400],
  then: {
    manage: {
      web: (page) => page.getByRole("button", { name: "Manage Build box" }).click(),
      gpui: ['click label:"Manage Build box"'],
    },
    add: {
      // A popup opened without its button leaves the web's `autoFocus` without effect: the field is given the focus that asks for.
      web: async (page) => {
        await page.getByRole("button", { name: "Add environment" }).click();
        await page.getByRole("textbox", { name: "Tailscale machine name" }).focus();
      },
      gpui: ['click label:"Add environment"'],
    },
  },
} satisfies Steps;
