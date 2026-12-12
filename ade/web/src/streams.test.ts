import { expect, test } from "vitest";
import type { Update } from "./ipc";
import { countUpdates } from "./streams";

const text = (session: number): Update => ({ session, event: { type: "agent_text", text: "chunk " } });

test("counts each session's text chunks and each channel message", () => {
  let tally = countUpdates({ messages: 0, updates: 0, chunks: {} }, [text(0), text(1), text(0)]);
  tally = countUpdates(tally, [text(1), { session: 1, event: { type: "turn_start" } }]);
  expect(tally).toEqual({ messages: 2, updates: 5, chunks: { 0: 2, 1: 2 } });
});
