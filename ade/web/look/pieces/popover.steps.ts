import type { Steps } from "../steps";

export default {
  then: {
    open: { web: (page) => page.getByRole("button", { name: "Details" }).click(), gpui: ["click label:Details role:button"] },
    other: { web: (page) => page.getByRole("button", { name: "Usage" }).click(), gpui: ["click label:Usage role:button"] },
  },
} satisfies Steps;
