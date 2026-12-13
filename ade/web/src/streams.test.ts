import { expect, test } from "vitest";
import type { Update } from "./ipc";
import { applyUpdates, percentile } from "./streams";

const text = (session: number, text: string): Update => ({ session, event: { type: "agent_text", text } });

test("each session folds its own events into its thread and counts its own chunks", () => {
  const sessions = applyUpdates({}, [text(0, "one "), text(1, "a"), text(0, "two\n\n"), text(0, "three")]);
  expect(sessions[0].chunks).toBe(3);
  expect(sessions[0].thread.rows).toMatchObject([{ kind: "text", text: "one two\n\nthree" }]);
  expect(sessions[1].chunks).toBe(1);
  expect(sessions[1].thread.rows).toMatchObject([{ kind: "text", text: "a" }]);
});

test("the 95th percentile of 20 frame intervals is the 20th", () => {
  expect(percentile([...Array.from({ length: 19 }, () => 8), 30], 95)).toBe(30);
});
