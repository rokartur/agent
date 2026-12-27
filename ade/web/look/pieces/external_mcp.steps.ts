import type { Steps } from "../steps";

export default {
  size: [768, 1200],
  then: {
    connect: {
      web: (page) => page.getByRole("button", { name: "Connect an app" }).click(),
      gpui: ['click label:"Connect an app"'],
    },
  },
} satisfies Steps;
