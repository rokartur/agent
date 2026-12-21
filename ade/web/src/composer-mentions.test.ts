import { describe, expect, test } from "vitest";
import { chipOf, chipsOf, withoutChip } from "./composer-mentions";
import { promptParts } from "./composer-tokens";

const chips = (text: string, known?: Parameters<typeof chipsOf>[1]) =>
  chipsOf(promptParts(text), known).map(
    (chip) => `${chip.kind}:${chip.label}${chip.unavailable ? " (unavailable)" : ""}`,
  );

describe("chipOf", () => {
  test("a file chip shows the file's name and keeps the path", () => {
    expect(chipOf({ kind: "file", text: "@src/ui/main.rs", value: "src/ui/main.rs" })).toEqual({
      kind: "file",
      label: "main.rs",
      value: "src/ui/main.rs",
      title: "src/ui/main.rs",
    });
    expect(chipOf({ kind: "file", text: "@README.md", value: "README.md" })).toEqual({
      kind: "file",
      label: "README.md",
      value: "README.md",
      title: undefined,
    });
    // A folder is named by its last part.
    expect(chipOf({ kind: "file", text: "@src/ui/", value: "src/ui/" })?.label).toBe("ui");
  });

  test("a word after @ is a file only when the session has that file", () => {
    expect(chipOf({ kind: "file", text: "@alice", value: "alice" })).toBeNull();
    expect(
      chipOf({ kind: "file", text: "@Makefile", value: "Makefile" }, { files: new Set(["Makefile"]) }),
    ).toMatchObject({
      kind: "file",
      label: "Makefile",
    });
  });

  test("a model and a machine are named by their labels", () => {
    const known = {
      models: new Map([["claude-opus-5-5", "Opus 5.5"]]),
      environments: new Map([["studio", "Mac Studio"]]),
    };
    expect(chipOf({ kind: "file", text: "@claude-opus-5-5", value: "claude-opus-5-5" }, known)).toEqual({
      kind: "model",
      label: "Opus 5.5",
      value: "claude-opus-5-5",
    });
    expect(chipOf({ kind: "file", text: "@studio", value: "studio" }, known)).toEqual({
      kind: "environment",
      label: "Mac Studio",
      value: "studio",
    });
  });

  test("a session shows its title, and one the window cannot find is unavailable", () => {
    const sessions = new Map([
      ["s-1", "Fix the parser"],
      ["s-2", ""],
    ]);
    expect(chipOf({ kind: "thread", text: "@thread:s-1", value: "s-1" }, { sessions })).toEqual({
      kind: "thread",
      label: "Fix the parser",
      value: "s-1",
    });
    expect(chipOf({ kind: "thread", text: "@thread:s-2", value: "s-2" }, { sessions })?.label).toBe("Untitled session");
    expect(chipOf({ kind: "thread", text: "@thread:gone", value: "gone" }, { sessions })).toEqual({
      kind: "thread",
      label: "Session",
      value: "gone",
      unavailable: true,
    });
    // Without a list nothing is known to be missing.
    expect(chipOf({ kind: "thread", text: "@thread:s-9", value: "s-9" })?.unavailable).toBeUndefined();
  });

  test("$name is a skill only when the session has it, /skill:name always", () => {
    const skills = new Set(["review"]);
    expect(chipOf({ kind: "skill", text: "$review", value: "review" }, { skills })?.label).toBe("review");
    expect(chipOf({ kind: "skill", text: "$HOME", value: "HOME" }, { skills })).toBeNull();
    expect(chipOf({ kind: "skill", text: "/skill:release", value: "release" }, { skills })?.label).toBe("release");
    // The thread shows a sent prompt without knowing the skills of that time.
    expect(chipOf({ kind: "skill", text: "$HOME", value: "HOME" })?.label).toBe("HOME");
  });
});

describe("chipsOf", () => {
  test("lists each mention once, in order", () => {
    expect(chips("see @src/a.ts and #12, then @src/a.ts again with /skill:review and @thread:s-1")).toEqual([
      "file:a.ts",
      "pull-request:#12",
      "skill:review",
      "thread:Session",
    ]);
  });

  test("leaves plain words and code alone", () => {
    expect(chips("ask @alice about `@src/a.ts` and $PATH", { skills: new Set() })).toEqual([]);
  });

  test("marks a session that is gone", () => {
    expect(chips("@thread:gone", { sessions: new Map() })).toEqual(["thread:Session (unavailable)"]);
  });
});

describe("withoutChip", () => {
  test("removes every mention the chip stands for, each with one of its spaces", () => {
    expect(withoutChip("Read @src/a.rs and @src/a.rs again", { kind: "file", value: "src/a.rs" })).toBe(
      "Read and again",
    );
    expect(withoutChip("see @thread:abc now", { kind: "thread", value: "abc" })).toBe("see now");
    expect(withoutChip("fix #12", { kind: "pull-request", value: "12" })).toBe("fix");
  });

  test("code and words that are no chip stay as written", () => {
    expect(withoutChip("See `@src/a.rs` and @src/a.rs", { kind: "file", value: "src/a.rs" })).toBe(
      "See `@src/a.rs` and",
    );
    // `@alice` is a name, not the file the chip was drawn for.
    expect(withoutChip("ask @alice about @notes.md", { kind: "file", value: "alice" })).toBe(
      "ask @alice about @notes.md",
    );
  });

  test("a model's mention goes when the chip is that model", () => {
    const known = { models: new Map([["opus", "Opus"]]) };
    expect(withoutChip("use @opus here", { kind: "model", value: "opus" }, known)).toBe("use here");
    // Without the list the word is no chip, so nothing stands for it.
    expect(withoutChip("use @opus here", { kind: "model", value: "opus" })).toBe("use @opus here");
  });
});
