import type { Steps } from "../steps";

export default {
  size: [768, 1200],
  then: {
    map: { web: (page) => page.getByText("Map", { exact: true }).click(), gpui: ["click label:Map"] },
  },
} satisfies Steps;
