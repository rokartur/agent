import { expect, test } from "vitest";
import type { Update } from "./ipc";
import { applyUpdates, percentile } from "./streams";

const text = (session: string, text: string): Update => ({
  session,
  record: { seq: 0, at: 0, event: { type: "agent_text", text } },
});

test("each session folds its own events into its thread and counts its own chunks", () => {
  const sessions = applyUpdates({}, [text("s", "one "), text("t", "a"), text("s", "two\n\n"), text("s", "three")]);
  expect(sessions.s.chunks).toBe(3);
  expect(sessions.s.thread.rows).toMatchObject([{ kind: "text", text: "one two\n\nthree" }]);
  expect(sessions.t.chunks).toBe(1);
  expect(sessions.t.thread.rows).toMatchObject([{ kind: "text", text: "a" }]);
});

test("the 95th percentile of 20 frame intervals is the 20th", () => {
  expect(percentile([...Array.from({ length: 19 }, () => 8), 30], 95)).toBe(30);
});
