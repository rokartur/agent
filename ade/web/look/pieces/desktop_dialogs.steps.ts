import type { Page } from "@playwright/test";
import type { Steps } from "../steps";

/** Closes the dialog that is open and opens the next one; the pointer rests off it. */
const opens = (name: string, first = false) => ({
  web: async (page: Page) => {
    if (!first) await page.keyboard.press("Escape");
    await page.waitForTimeout(500);
    await page.getByRole("button", { name, exact: true }).click();
    await page.mouse.move(1, 700);
  },
  gpui: [...(first ? [] : ["key escape"]), "wait 500", `click label:${name}`, "move 1 700"],
});

export default {
  size: [800, 720],
  then: {
    question: opens("question", true),
    window: opens("window"),
    recording: opens("recording"),
    ready: opens("ready"),
    ended: opens("ended"),
    // Nothing closes this one, so it is the last.
    saving: opens("saving"),
  },
} satisfies Steps;
