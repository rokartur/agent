import { describe, expect, test } from "vitest";
import {
  QUEUE_VISIBLE_ROWS,
  emptyQueue,
  entryLabel,
  foldLabel,
  foldsQueue,
  nextToSend,
  queueHeader,
  queueReducer,
  queueRegionLabel,
  visibleEntries,
  type QueueAction,
  type QueueState,
} from "./composer-queue";

const entry = (id: string, text = id) => ({ id, text, files: [] as string[] });
const run = (actions: QueueAction<string>[], from: QueueState<string> = emptyQueue()) =>
  actions.reduce(queueReducer, from);
const ids = (state: QueueState<string>) => state.entries.map((item) => item.id);
const three = () => run(["a", "b", "c"].map((id) => ({ type: "enqueue", entry: entry(id) }) as const));

describe("queueReducer", () => {
  test("messages wait in the order they were sent", () => {
    expect(ids(three())).toEqual(["a", "b", "c"]);
    expect(three().paused).toBe(false);
  });

  test("the next one goes when the agent is idle, one at a time", () => {
    const state = three();
    expect(nextToSend(state, false)).toBeNull();
    expect(nextToSend(state, true)?.id).toBe("a");
    const taken = queueReducer(state, { type: "take", id: "a" });
    expect(ids(taken)).toEqual(["b", "c"]);
    expect(nextToSend(emptyQueue<string>(), true)).toBeNull();
  });

  test("Stop holds the queue until Resume", () => {
    const paused = queueReducer(three(), { type: "pause" });
    expect(paused.paused).toBe(true);
    expect(nextToSend(paused, true)).toBeNull();
    const resumed = queueReducer(paused, { type: "resume" });
    expect(nextToSend(resumed, true)?.id).toBe("a");
  });

  test("Stop with nothing queued holds nothing", () => {
    expect(queueReducer(emptyQueue<string>(), { type: "pause" }).paused).toBe(false);
  });

  test("sending a new message resumes a held queue behind the ones already waiting", () => {
    const state = run([{ type: "pause" }, { type: "enqueue", entry: entry("d") }], three());
    expect(state.paused).toBe(false);
    expect(ids(state)).toEqual(["a", "b", "c", "d"]);
  });

  test("a message that could not be sent comes back first with its error and holds the queue", () => {
    const taken = queueReducer(three(), { type: "take", id: "a" });
    const failed = queueReducer(taken, { type: "restore", entry: entry("a"), error: "Agent CLI is unavailable." });
    expect(ids(failed)).toEqual(["a", "b", "c"]);
    expect(failed.entries[0]!.error).toBe("Agent CLI is unavailable.");
    expect(failed.paused).toBe(true);
    const resumed = queueReducer(failed, { type: "resume" });
    expect(resumed.entries[0]!.error).toBeUndefined();
  });

  test("entries can be removed, reordered and sent first", () => {
    expect(ids(queueReducer(three(), { type: "remove", id: "b" }))).toEqual(["a", "c"]);
    expect(ids(queueReducer(three(), { type: "move", id: "c", by: -1 }))).toEqual(["a", "c", "b"]);
    expect(ids(queueReducer(three(), { type: "move", id: "a", by: 1 }))).toEqual(["b", "a", "c"]);
    expect(ids(queueReducer(three(), { type: "move", id: "a", by: -1 }))).toEqual(["a", "b", "c"]);
    expect(ids(queueReducer(three(), { type: "move", id: "c", by: 1 }))).toEqual(["a", "b", "c"]);
    expect(ids(queueReducer(three(), { type: "front", id: "c" }))).toEqual(["c", "a", "b"]);
  });

  test("removing the last entry of a held queue leaves nothing held", () => {
    const state = run([{ type: "enqueue", entry: entry("a") }, { type: "pause" }, { type: "remove", id: "a" }]);
    expect(state).toEqual(emptyQueue());
  });

  test("editing keeps the composer's own draft and gives it back on save", () => {
    const held = { text: "my draft", files: ["notes.txt"] };
    const editing = queueReducer(three(), { type: "edit", id: "c", held });
    expect(editing.editing).toEqual({ id: "c", held });
    const saved = queueReducer(editing, { type: "save", text: "c, edited", files: ["new.png"] });
    expect(saved.editing).toBeNull();
    expect(saved.entries[2]).toEqual({ id: "c", text: "c, edited", files: ["new.png"] });
    expect(ids(saved)).toEqual(["a", "b", "c"]);
  });

  test("cancelling an edit changes nothing in the queue", () => {
    const state = run([{ type: "edit", id: "b", held: { text: "", files: [] } }, { type: "cancel" }], three());
    expect(state).toEqual(three());
  });

  test("an edit saved empty removes the entry", () => {
    const state = run(
      [
        { type: "edit", id: "b", held: { text: "", files: [] } },
        { type: "save", text: "  ", files: [] },
      ],
      three(),
    );
    expect(ids(state)).toEqual(["a", "c"]);
  });

  test("the entry open in the composer is not sent from under the user, and nothing overtakes it", () => {
    const editing = queueReducer(three(), { type: "edit", id: "a", held: { text: "", files: [] } });
    expect(nextToSend(editing, true)).toBeNull();
    const later = queueReducer(three(), { type: "edit", id: "c", held: { text: "", files: [] } });
    expect(nextToSend(later, true)?.id).toBe("a");
  });

  test("only one entry is edited at a time, and an unknown one is not edited at all", () => {
    const first = queueReducer(three(), { type: "edit", id: "a", held: { text: "x", files: [] } });
    expect(queueReducer(first, { type: "edit", id: "b", held: { text: "y", files: [] } })).toBe(first);
    expect(queueReducer(three(), { type: "edit", id: "zz", held: { text: "", files: [] } }).editing).toBeNull();
  });

  test("removing the entry being edited ends the edit", () => {
    const state = run(
      [
        { type: "edit", id: "b", held: { text: "x", files: [] } },
        { type: "remove", id: "b" },
      ],
      three(),
    );
    expect(state.editing).toBeNull();
  });
});

describe("queue labels", () => {
  test("uses T3 Code's words", () => {
    expect(queueHeader(1)).toBe("1 queued");
    expect(queueRegionLabel(1)).toBe("1 queued message");
    expect(queueRegionLabel(3)).toBe("3 queued messages");
    expect(entryLabel(2, 3)).toBe("Queued message 2 of 3, not sent");
  });

  test("a queue of more than three folds to its first two until asked for all", () => {
    const entries = Array.from({ length: 8 }, (_, at) => entry(String(at)));
    expect(QUEUE_VISIBLE_ROWS).toBe(3);
    expect(foldsQueue(3)).toBe(false);
    expect(foldsQueue(4)).toBe(true);
    expect(visibleEntries(entries, false).map((item) => item.id)).toEqual(["0", "1"]);
    expect(visibleEntries(entries, true)).toHaveLength(8);
    expect(visibleEntries(entries.slice(0, 3), false)).toHaveLength(3);
    expect(foldLabel(8, false)).toBe("Show all 8 queued");
    expect(foldLabel(8, true)).toBe("Show fewer");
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
