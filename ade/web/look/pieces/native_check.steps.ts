import type { Steps } from "../steps";

const over = (name: string): NonNullable<Steps["then"]>[string] => ({
  web: async (page) => {
    await page.getByLabel(name, { exact: true }).hover();
    await page.waitForTimeout(300);
  },
  gpui: [`move "label:${name}"`, "wait 300"],
});

export default {
  then: {
    hover: over("Live"),
    down: {
      web: async (page) => {
        await page.mouse.down();
        await page.waitForTimeout(300);
      },
      gpui: ["down label:Live", "wait 300"],
    },
    up: { web: (page) => page.mouse.up(), gpui: ["up label:Live"] },
    hover_on: over("On"),
    down_on: {
      web: async (page) => {
        await page.mouse.down();
        await page.waitForTimeout(300);
      },
      gpui: ["down label:On", "wait 300"],
    },
    up_on: { web: (page) => page.mouse.up(), gpui: ["up label:On"] },
    hover_some: over("Some"),
    hover_off: over("On, disabled"),
    label: { web: (page) => page.getByText("Create a worktree").hover(), gpui: ['move "text:Create a worktree"'] },
    accent: over("Staged"),
    accent_down: {
      web: async (page) => {
        await page.mouse.down();
        await page.waitForTimeout(300);
      },
      gpui: ["down label:Staged", "wait 300"],
    },
    accent_up: { web: (page) => page.mouse.up(), gpui: ["up label:Staged"] },
    focus: { web: (page) => page.keyboard.press("Tab"), gpui: ["key tab"] },
  },
} satisfies Steps;
