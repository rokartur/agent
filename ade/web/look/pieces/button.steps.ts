import type { Page } from "@playwright/test";
import type { Steps } from "../steps";

const rest = {
  hover: { web: (page: Page) => page.getByRole("button", { name: "secondary" }).nth(1).hover(), gpui: ["move label:secondary nth=1"] },
  focus: { web: (page: Page) => page.keyboard.press("Tab"), gpui: ["key tab"] },
};

export default {
  then: rest,
  moves: {
    ...rest,
    over: { web: (page) => page.getByRole("button", { name: "Save" }).hover(), gpui: ["move label:Save"] },
    down: { web: (page) => page.mouse.down(), gpui: ["down label:Save"] },
    up: { web: (page) => page.mouse.up(), gpui: ["up label:Save"] },
    back: { web: (page) => page.getByRole("button", { name: "Remembered" }).click(), gpui: ["click label:Remembered"] },
    busy: { web: (page) => page.getByRole("button", { name: "Turn" }).click(), gpui: ["click label:Turn"] },
    done: { web: (page) => page.getByRole("button", { name: "Turn" }).click(), gpui: ["click label:Turn"] },
  },
} satisfies Steps;
