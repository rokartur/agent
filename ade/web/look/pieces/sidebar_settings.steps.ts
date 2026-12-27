import type { Steps } from "../steps";

export default {
  size: [800, 1690],
  then: {
    layout: { web: (page) => page.getByText("Thread row layout").click(), gpui: ['click label:"Thread row layout"'] },
  },
} satisfies Steps;
