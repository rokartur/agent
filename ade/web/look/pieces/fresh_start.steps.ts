import type { Steps } from "../steps";

export default {
  then: {
    details: {
      web: (page) => page.getByRole("button", { name: /^Show details/ }).first().click(),
      gpui: ['click label:"Show details: Your next message starts a fresh session" nth=0'],
    },
  },
} satisfies Steps;
