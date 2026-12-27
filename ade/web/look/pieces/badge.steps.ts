import type { Steps } from "../steps";

export default {
  then: { hover: { web: (page) => page.getByText("success").nth(1).hover(), gpui: ["move 120 70"] } },
} satisfies Steps;
