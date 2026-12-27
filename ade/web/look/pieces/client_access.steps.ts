import type { Steps } from "../steps";

export default {
  size: [768, 1200],
  then: {
    link: { web: (page) => page.getByRole("button", { name: "Create link" }).click(), gpui: ['click label:"Create link"'] },
    off: {
      web: async (page) => {
        await page.keyboard.press("Escape");
        await page.getByRole("switch", { name: "Client access", exact: true }).click();
      },
      gpui: ["key escape", "wait 400", 'click role:switch label:"Client access"'],
    },
  },
} satisfies Steps;
