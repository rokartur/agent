import { describe, expect, test } from "vitest";
import {
  historyDirection,
  historyEntries,
  historySearch,
  historySearchKey,
  stepHistory,
  type HistoryPosition,
} from "./composer-history";

const key = (over: Partial<Parameters<typeof historySearchKey>[0]>) => ({
  key: "r",
  code: "KeyR",
  shiftKey: false,
  altKey: false,
  metaKey: false,
  ctrlKey: false,
  ...over,
});

const entries = [
  { id: "1", text: "first" },
  { id: "2", text: "second\nline" },
  { id: "3", text: "third @src/main.rs @thread:abc" },
];

describe("the prompts a thread can recall (CMD-40)", () => {
  test("empty prompts are left out and a prompt sent twice in a row is one entry", () => {
    expect(
      historyEntries([
        { id: "a", text: "  one  " },
        { id: "b", text: "   " },
        { id: "c", text: "one" },
        { id: "d", text: "two" },
        { id: "e", text: "one" },
      ]),
    ).toEqual([
      { id: "c", text: "one" },
      { id: "d", text: "two" },
      { id: "e", text: "one" },
    ]);
  });

  test("ArrowUp in an empty composer recalls the last prompt, then the ones before it, with their mentions", () => {
    const last = stepHistory({ direction: "backward", entries, position: null, current: "" });
    expect(last).toEqual({ position: { id: "3", recalled: entries[2]!.text }, text: "third @src/main.rs @thread:abc" });
    const before = stepHistory({ direction: "backward", entries, position: last!.position, current: last!.text });
    expect(before?.text).toBe("second\nline");
    const first = stepHistory({ direction: "backward", entries, position: before!.position, current: before!.text });
    expect(first?.text).toBe("first");
    // The oldest prompt: the key is the field's again, or the caller reads older prompts.
    expect(stepHistory({ direction: "backward", entries, position: first!.position, current: first!.text })).toBeNull();
  });

  test("ArrowDown goes forward and ends at an empty composer", () => {
    const position: HistoryPosition = { id: "2", recalled: "second\nline" };
    const next = stepHistory({ direction: "forward", entries, position, current: "second\nline" });
    expect(next?.text).toBe("third @src/main.rs @thread:abc");
    expect(stepHistory({ direction: "forward", entries, position: next!.position, current: next!.text })).toEqual({
      position: null,
      text: "",
    });
    // Nothing recalled: ArrowDown is the field's.
    expect(stepHistory({ direction: "forward", entries, position: null, current: "" })).toBeNull();
  });

  test("a typed draft is never replaced, and an edited recall is a draft", () => {
    expect(stepHistory({ direction: "backward", entries, position: null, current: "typing" })).toBeNull();
    const position: HistoryPosition = { id: "3", recalled: entries[2]!.text };
    const edited = `${entries[2]!.text}!`;
    expect(stepHistory({ direction: "backward", entries, position, current: edited })).toBeNull();
    expect(stepHistory({ direction: "forward", entries, position, current: edited })).toBeNull();
  });

  test("a thread read again keeps its place by the prompt's text", () => {
    const reread = entries.map((entry) => ({ ...entry, id: `new-${entry.id}` }));
    const position: HistoryPosition = { id: "2", recalled: "second\nline" };
    expect(stepHistory({ direction: "backward", entries: reread, position, current: "second\nline" })?.text).toBe(
      "first",
    );
  });

  test("older prompts read in after the oldest was shown come next", () => {
    const position: HistoryPosition = { id: "1", recalled: "first" };
    const more = [{ id: "0", text: "older" }, ...entries];
    expect(stepHistory({ direction: "backward", entries: more, position, current: "first" })?.text).toBe("older");
  });
});

describe("the keys of the history (CMD-40)", () => {
  test("a plain arrow steps; one with a modifier or under an input method does not", () => {
    expect(historyDirection(key({ key: "ArrowUp" }))).toBe("backward");
    expect(historyDirection(key({ key: "ArrowDown" }))).toBe("forward");
    expect(historyDirection(key({ key: "ArrowUp", altKey: true }))).toBeNull();
    expect(historyDirection(key({ key: "ArrowUp", shiftKey: true }))).toBeNull();
    expect(historyDirection(key({ key: "ArrowDown", metaKey: true }))).toBeNull();
    expect(historyDirection(key({ key: "ArrowUp", isComposing: true }))).toBeNull();
    expect(historyDirection(key({ key: "ArrowUp", keyCode: 229 }))).toBeNull();
    expect(historyDirection(key({ key: "a" }))).toBeNull();
  });

  test("KEY-33: Ctrl+P and Ctrl+N step as the arrows do, on another layout too", () => {
    expect(historyDirection(key({ key: "p", code: "KeyP", ctrlKey: true }))).toBe("backward");
    expect(historyDirection(key({ key: "n", code: "KeyN", ctrlKey: true }))).toBe("forward");
    expect(historyDirection(key({ key: "з", code: "KeyP", ctrlKey: true }))).toBe("backward");
    expect(historyDirection(key({ key: "p", code: "KeyP", metaKey: true, ctrlKey: true }))).toBeNull();
    expect(historyDirection(key({ key: "p", code: "KeyP", ctrlKey: true, altKey: true }))).toBeNull();
    expect(historyDirection(key({ key: "p", code: "KeyP" }))).toBeNull();
    expect(historyDirection(key({ key: "ArrowUp", ctrlKey: true }))).toBeNull();
  });

  test("Ctrl+R opens the search once per press and a held key is swallowed", () => {
    expect(historySearchKey(key({ ctrlKey: true }))).toBe("run");
    expect(historySearchKey(key({ ctrlKey: true, key: "R" }))).toBe("run");
    expect(historySearchKey(key({ ctrlKey: true, repeat: true }))).toBe("swallow");
    // Another layout types another letter on that key: the physical key decides.
    expect(historySearchKey(key({ ctrlKey: true, key: "к", code: "KeyR" }))).toBe("run");
    expect(historySearchKey(key({ ctrlKey: true, key: "p", code: "KeyR" }))).toBeNull();
  });

  test("Cmd+R, another modifier and an input method leave the key alone", () => {
    expect(historySearchKey(key({ metaKey: true }))).toBeNull();
    expect(historySearchKey(key({ ctrlKey: true, metaKey: true }))).toBeNull();
    expect(historySearchKey(key({ ctrlKey: true, shiftKey: true }))).toBeNull();
    expect(historySearchKey(key({ ctrlKey: true, altKey: true }))).toBeNull();
    expect(historySearchKey(key({ ctrlKey: true, isComposing: true }))).toBeNull();
    expect(historySearchKey(key({ ctrlKey: true, keyCode: 229 }))).toBeNull();
    expect(historySearchKey(key({}))).toBeNull();
  });
});

describe("Ctrl+R in the field of a served session (CMD-40)", () => {
  const free = { offered: true, occupied: false, waits: false, blocked: false };
  const press = key({ ctrlKey: true });

  test("a server that offers no history leaves the key to the window", () => {
    expect(historySearch(press, { ...free, offered: false })).toBeNull();
    expect(historySearch(key({ ctrlKey: true, repeat: true }), { ...free, offered: false })).toBeNull();
  });

  test("it runs at once, during a turn too, when the server runs the command mid-turn", () => {
    expect(historySearch(press, free)).toBe("run");
    expect(historySearch(press, { ...free, occupied: true })).toBe("run");
    // The policy only matters while a turn runs.
    expect(historySearch(press, { ...free, waits: true })).toBe("run");
  });

  test("it waits for the turn when the server says the command waits", () => {
    expect(historySearch(press, { ...free, occupied: true, waits: true })).toBe("wait");
  });

  test("a held key and a press while a command is in flight are taken and do nothing", () => {
    expect(historySearch(key({ ctrlKey: true, repeat: true }), free)).toBe("swallow");
    expect(historySearch(press, { ...free, blocked: true })).toBe("swallow");
    expect(historySearch(press, { ...free, occupied: true, waits: true, blocked: true })).toBe("swallow");
  });

  test("any other key is not the search's, whatever the session does", () => {
    expect(historySearch(key({ metaKey: true }), free)).toBeNull();
    expect(historySearch(key({ ctrlKey: true, isComposing: true }), free)).toBeNull();
    expect(historySearch(key({ key: "ArrowUp" }), free)).toBeNull();
  });
});

describe("recall across the boundary of a new session (CMD-02)", () => {
  // As the window lists them after `/clear`: the earlier session's prompts with negative ids, then the new one's.
  const shown = historyEntries([
    { id: "-5", text: "before, first" },
    { id: "-3", text: "before, second" },
    { id: "0", text: "after the boundary" },
  ]);

  test("ArrowUp goes from the new session's prompts on to the ones above the boundary", () => {
    const newest = stepHistory({ direction: "backward", entries: shown, position: null, current: "" });
    expect(newest?.text).toBe("after the boundary");
    const second = stepHistory({
      direction: "backward",
      entries: shown,
      position: newest!.position,
      current: newest!.text,
    });
    expect(second).toEqual({ position: { id: "-3", recalled: "before, second" }, text: "before, second" });
    const first = stepHistory({
      direction: "backward",
      entries: shown,
      position: second!.position,
      current: second!.text,
    });
    expect(first?.text).toBe("before, first");
    expect(
      stepHistory({ direction: "backward", entries: shown, position: first!.position, current: first!.text }),
    ).toBeNull();
  });

  test("ArrowDown comes back over the boundary and ends at an empty composer", () => {
    const position: HistoryPosition = { id: "-3", recalled: "before, second" };
    const next = stepHistory({ direction: "forward", entries: shown, position, current: "before, second" });
    expect(next?.text).toBe("after the boundary");
    expect(
      stepHistory({ direction: "forward", entries: shown, position: next!.position, current: next!.text }),
    ).toEqual({ position: null, text: "" });
  });

  test("a new session with no prompt of its own starts from the last one above the boundary", () => {
    const before = shown.slice(0, 2);
    expect(stepHistory({ direction: "backward", entries: before, position: null, current: "" })?.text).toBe(
      "before, second",
    );
  });
});
