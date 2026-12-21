import { expect, test } from "vitest";
import { dispatchQueue, nextQueueId, queueOf, queuedSessions, subscribeQueues } from "./composer-queue-store";

const entry = (id: string) => ({ id, text: id, files: [] as string[] });

test("each session has its own queue, which outlives a composer", () => {
  dispatchQueue("one", { type: "enqueue", entry: entry("a") });
  dispatchQueue("two", { type: "enqueue", entry: entry("b") });
  expect(queueOf("one").entries.map((item) => item.id)).toEqual(["a"]);
  expect(queueOf("two").entries.map((item) => item.id)).toEqual(["b"]);
  expect(queuedSessions().sort()).toEqual(["one", "two"]);
  dispatchQueue("one", { type: "take", id: "a" });
  dispatchQueue("two", { type: "take", id: "b" });
  expect(queuedSessions()).toEqual([]);
});

test("the snapshot is the same object until the queue changes", () => {
  expect(queueOf("idle")).toBe(queueOf("other"));
  dispatchQueue("stable", { type: "enqueue", entry: entry("a") });
  const before = queueOf("stable");
  expect(queueOf("stable")).toBe(before);
  // Nothing to move: no change, no notification.
  let told = 0;
  const stop = subscribeQueues(() => told++);
  dispatchQueue("stable", { type: "move", id: "a", by: -1 });
  expect(queueOf("stable")).toBe(before);
  expect(told).toBe(0);
  dispatchQueue("stable", { type: "pause" });
  expect(queueOf("stable")).not.toBe(before);
  expect(told).toBe(1);
  stop();
  dispatchQueue("stable", { type: "remove", id: "a" });
  expect(told).toBe(1);
  expect(queueOf("stable").entries).toEqual([]);
});

test("a held queue stays held for the session shown again", () => {
  dispatchQueue("held", { type: "enqueue", entry: entry("a") });
  dispatchQueue("held", { type: "pause" });
  expect(queueOf("held").paused).toBe(true);
  dispatchQueue("held", { type: "remove", id: "a" });
});

test("entry ids do not repeat", () => {
  expect(nextQueueId()).not.toBe(nextQueueId());
});
