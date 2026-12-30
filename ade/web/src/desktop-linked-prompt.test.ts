// CHAT-83/84: when a linked prompt may go into a draft, and what the person is told.
import { describe, expect, test } from "vitest";
import { placesAtOnce, REPLACE_ACTION, REPLACE_QUESTION, REPLACE_TITLE } from "./desktop-linked-prompt";

describe("placing a linked prompt", () => {
  test("never replaces what the person wrote or attached without asking", () => {
    expect(placesAtOnce({ text: "my own words", attachments: 0 }, "fix it")).toBe(false);
    expect(placesAtOnce({ text: "fix it ", attachments: 0 }, "fix it")).toBe(false);
    expect(placesAtOnce({ text: "", attachments: 1 }, "fix it")).toBe(false);
    expect(placesAtOnce({ text: "fix it", attachments: 2 }, "fix it")).toBe(false);
    expect([REPLACE_TITLE, REPLACE_QUESTION, REPLACE_ACTION]).toEqual([
      "Linked prompt ready",
      "This session already has a draft. Replace it with the linked prompt?",
      "Replace draft",
    ]);
  });
});
