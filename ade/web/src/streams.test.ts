import { expect, test } from "vitest";
import type { Update } from "./ipc";
import { applyUpdates, percentile } from "./streams";

const text = (session: number, text: string): Update => ({ session, event: { type: "agent_text", text } });

test("a blank line closes a session's paragraph; each session counts its own chunks", () => {
  const sessions = applyUpdates({}, [text(0, "one "), text(1, "a"), text(0, "two\n\n"), text(0, "three")]);
  expect(sessions).toEqual({
    0: { done: ["one two"], draft: "three", chunks: 3 },
    1: { done: [], draft: "a", chunks: 1 },
  });
});

test("events other than agent text change nothing", () => {
  expect(applyUpdates({}, [{ session: 0, event: { type: "turn_start" } }])).toEqual({});
});

test("the 95th percentile of 20 frame intervals is the 20th", () => {
  expect(percentile([...Array.from({ length: 19 }, () => 8), 30], 95)).toBe(30);
});
