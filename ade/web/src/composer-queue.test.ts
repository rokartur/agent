import { describe, expect, test } from "vitest";
import { emptyQueue, nextToSend, queueReducer, type QueueAction, type QueueState } from "./composer-queue";

const entry = (id: string, text = id) => ({ id, text, files: [] as string[] });
const run = (actions: QueueAction<string>[], from: QueueState<string> = emptyQueue()) =>
  actions.reduce(queueReducer, from);
const ids = (state: QueueState<string>) => state.entries.map((item) => item.id);
const three = () => run(["a", "b", "c"].map((id) => ({ type: "enqueue", entry: entry(id) }) as const));

describe("queueReducer", () => {
  test("a message that could not be sent comes back first with its error and holds the queue", () => {
    const taken = queueReducer(three(), { type: "take", id: "a" });
    const failed = queueReducer(taken, { type: "restore", entry: entry("a"), error: "Agent CLI is unavailable." });
    expect(ids(failed)).toEqual(["a", "b", "c"]);
    expect(failed.entries[0]!.error).toBe("Agent CLI is unavailable.");
    expect(failed.paused).toBe(true);
    const resumed = queueReducer(failed, { type: "resume" });
    expect(resumed.entries[0]!.error).toBeUndefined();
  });

  test("the entry open in the composer is not sent from under the user, and nothing overtakes it", () => {
    const editing = queueReducer(three(), { type: "edit", id: "a", held: { text: "", files: [] } });
    expect(nextToSend(editing, true)).toBeNull();
    const later = queueReducer(three(), { type: "edit", id: "c", held: { text: "", files: [] } });
    expect(nextToSend(later, true)?.id).toBe("a");
  });
});

test("a server turn starting ahead of a command preserves the order and a concurrent pause", () => {
  const command = entry("command", "/context");
  const later = entry("later", "still waiting");
  const state = run([
    { type: "enqueue", entry: command },
    { type: "take", id: command.id },
    { type: "enqueue", entry: later },
    { type: "pause" },
    { type: "defer", entry: command },
  ]);
  expect(state.entries).toEqual([command, later]);
  expect(nextToSend(state, true)).toBeNull();
  const resumed = queueReducer(state, { type: "resume" });
  expect(nextToSend(resumed, false)).toBeNull();
  expect(nextToSend(resumed, true)).toBe(command);
});

test("only an explicit shell submission may keep a review marker across edits", () => {
  const edited = (shell: boolean, text: string) =>
    run([
      { type: "enqueue", entry: { ...entry("local", "!echo first"), ...(shell ? { shell: true } : {}) } },
      { type: "edit", id: "local", held: { text: "", files: [] } },
      { type: "save", text, files: [] },
    ]).entries[0];
  expect(edited(false, "!echo second")?.shell).toBeUndefined();
  expect(edited(true, "!!echo second")?.shell).toBe(true);
  expect(edited(true, "plain message")?.shell).toBeUndefined();
});
