import { expect, test } from "vitest";
import { applyRecords, emptyThread } from "./thread";
import { lastPace } from "./thread-details-source";
import type { SessionRecord } from "./ipc";

const record = (seq: number, at: number, event: unknown) => ({ seq, at, event }) as SessionRecord;

test("the pace is the last ended turn's, not the running one's", () => {
  const tokens = { input: 100, output: 500, cached: 800, total: 1500 };
  const ended = applyRecords(emptyThread, [
    record(1, 1000, { type: "turn_start" }),
    record(2, 11_000, { type: "turn_end", stop_reason: "end_turn", tokens }),
  ]);
  const pace = { seconds: 10, output: 500, cached: 800, read: 1000 };
  expect(lastPace(ended.rows)).toEqual(pace);
  expect(lastPace(applyRecords(ended, [record(3, 12_000, { type: "turn_start" })]).rows)).toEqual(pace);
});

test("an agent that reports no tokens has no pace", () => {
  const thread = applyRecords(emptyThread, [
    record(1, 1000, { type: "turn_start" }),
    record(2, 2000, { type: "turn_end", stop_reason: "end_turn", tokens: null }),
  ]);
  expect(lastPace(thread.rows)).toBeNull();
});
