import type { Steps } from "../steps";

export default {
  size: [768, 1200],
  then: {
    map: { web: (page) => page.getByRole("radio", { name: "Map" }).click(), gpui: ["click label:Map"] },
  },
} satisfies Steps;
