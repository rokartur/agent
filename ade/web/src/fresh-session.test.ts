import { expect, test } from "vitest";
import { matchesFreshPrompt } from "./fresh-session";

test("a prompt received from a second attached client cannot confirm the first send", () => {
  const draft = { text: "My draft", paths: ["/tmp/test/pear.txt"] };
  const event = { type: "user" as const, text: "My draft", attachments: ["pear.txt"] };
  expect(matchesFreshPrompt(draft, event)).toBe(true);
  expect(matchesFreshPrompt(draft, { ...event, text: "Another client" })).toBe(false);
  expect(matchesFreshPrompt(draft, { ...event, attachments: [] })).toBe(false);
  expect(matchesFreshPrompt(draft, { ...event, attachments: ["other.txt"] })).toBe(false);
  expect(matchesFreshPrompt({ ...draft, paths: ["C:\\test\\pear.txt#note"] }, event)).toBe(true);
  expect(matchesFreshPrompt(draft, { type: "turn_start" })).toBe(false);
});
