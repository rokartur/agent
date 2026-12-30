import { describe, expect, test } from "vitest";
import { stepHistory, type HistoryPosition } from "./composer-history";

const entries = [
  { id: "1", text: "first" },
  { id: "2", text: "second\nline" },
  { id: "3", text: "third @src/main.rs @thread:abc" },
];

describe("the prompts a thread can recall (CMD-40)", () => {
  test("a typed draft is never replaced, and an edited recall is a draft", () => {
    expect(stepHistory({ direction: "backward", entries, position: null, current: "typing" })).toBeNull();
    const position: HistoryPosition = { id: "3", recalled: entries[2]!.text };
    const edited = `${entries[2]!.text}!`;
    expect(stepHistory({ direction: "backward", entries, position, current: edited })).toBeNull();
    expect(stepHistory({ direction: "forward", entries, position, current: edited })).toBeNull();
  });
});
