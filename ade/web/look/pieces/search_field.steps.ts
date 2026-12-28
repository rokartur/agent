import type { Steps } from "../steps";

export default {
  then: {
    hover: { web: (page) => page.getByRole("searchbox", { name: "Filled" }).hover(), gpui: ['move label:Filled'] },
    focus: { web: (page) => page.keyboard.press("Tab"), gpui: ["key tab"] },
    typed: { web: (page) => page.keyboard.type("gpui"), gpui: ["type gpui"] },
    clear: { web: (page) => page.getByRole("button", { name: "Clear search" }).last().hover(), gpui: ['move label:"Clear search" nth=1'] },
    cleared: { web: (page) => page.getByRole("button", { name: "Clear search" }).last().click(), gpui: ['click label:"Clear search" nth=1'] },
  },
} satisfies Steps;
