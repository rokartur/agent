// CHAT-83/84: when a linked prompt may go into a draft, and what the person is told.
import { describe, expect, test } from "vitest";
import {
  composerDraft,
  hiddenCharactersNotice,
  placedNotice,
  placesAtOnce,
  registerComposer,
  REPLACE_ACTION,
  REPLACE_QUESTION,
  REPLACE_TITLE,
} from "./desktop-linked-prompt";

describe("placing a linked prompt", () => {
  test("goes straight into an empty draft, or one that already is the prompt", () => {
    expect(placesAtOnce({ text: "", attachments: 0 }, "fix it")).toBe(true);
    expect(placesAtOnce({ text: "  \n", attachments: 0 }, "fix it")).toBe(true);
    expect(placesAtOnce({ text: "fix it", attachments: 0 }, "fix it")).toBe(true);
  });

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

  test("says the prompt came from a link, with what the link asked for and did not get", () => {
    expect(placedNotice([])).toEqual({
      type: "info",
      title: "Prompt added from a link",
      description: "Read it before you send.",
    });
    expect(
      placedNotice(["The link asked for gemini, which is not set up here, so your default agent is used."]).description,
    ).toBe(
      "Read it before you send. The link asked for gemini, which is not set up here, so your default agent is used.",
    );
  });

  test("warns, until dismissed, about characters nobody can see", () => {
    expect(hiddenCharactersNotice({ text: "fix it", hiddenCharacters: 1 })).toEqual({
      type: "warning",
      title: "This prompt had hidden characters, it may be malicious",
      description: "Agent removed 1 hidden character. Read the prompt before you send it.",
      duration: Infinity,
    });
    expect(hiddenCharactersNotice({ text: "fix it", hiddenCharacters: 3 }).description).toBe(
      "Agent removed 3 hidden characters. Read the prompt before you send it.",
    );
  });
});

describe("what a composer holds", () => {
  test("is read only while that composer is on screen, and a newer one of the same session wins", () => {
    expect(composerDraft("7")).toBeNull();
    const first = registerComposer("7", () => ({ text: "one", provider: "claude", model: null }));
    const second = registerComposer("7", () => ({ text: "two", provider: "claude", model: "opus-5" }));
    expect(composerDraft("7")).toEqual({ text: "two", provider: "claude", model: "opus-5" });
    // The older composer going away does not take the newer one's place.
    first();
    expect(composerDraft("7")?.text).toBe("two");
    second();
    expect(composerDraft("7")).toBeNull();
  });
});
