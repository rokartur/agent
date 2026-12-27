import type { Page } from "@playwright/test";
import type { Steps } from "../steps";

export default {
  size: [720, 1400],
  then: {
    form: {
      web: (page: Page) => page.getByRole("button", { name: "Add action" }).click(),
      gpui: ['click label:"Add action"', "move 5 5"],
    },
  },
} satisfies Steps;
