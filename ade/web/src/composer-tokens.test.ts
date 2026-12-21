import { describe, expect, test } from "vitest";
import { mentionRanges, promptParts, removeMention } from "./composer-tokens";

const chips = (text: string) =>
  promptParts(text).flatMap((part) => (part.kind === "text" ? [] : [`${part.kind}:${part.value}`]));

describe("promptParts", () => {
  test("splits a prompt into text and chips without losing a character", () => {
    const text = "run /skill:review on @src/main.rs, see #12 and agent://threads/s%201";
    const parts = promptParts(text);
    expect(parts.map((part) => part.text).join("")).toBe(text);
    expect(parts).toEqual([
      { kind: "text", text: "run " },
      { kind: "skill", text: "/skill:review", value: "review" },
      { kind: "text", text: " on " },
      { kind: "file", text: "@src/main.rs", value: "src/main.rs" },
      { kind: "text", text: ", see " },
      { kind: "pull-request", text: "#12", value: "12" },
      { kind: "text", text: " and " },
      { kind: "thread", text: "agent://threads/s%201", value: "s 1" },
    ]);
  });

  test("reads every way a session is linked", () => {
    expect(chips("@thread:abc-1 ade://session/abc-2 agent://threads/abc-3")).toEqual([
      "thread:abc-1",
      "thread:abc-2",
      "thread:abc-3",
    ]);
  });

  test("a dollar names a skill, an amount of money does not", () => {
    expect(chips("$review now")).toEqual(["skill:review"]);
    expect(chips("costs $5 or $10k")).toEqual([]);
  });

  test("reads the pull request the gpui composer wrote as @#12", () => {
    expect(chips("see @#12")).toEqual(["pull-request:12"]);
  });

  test("leaves code, e-mail addresses, headings and in-word signs as text", () => {
    expect(chips("`@a.ts` and\n```\n@b.ts #3\n```")).toEqual([]);
    expect(chips("me@host.com a#1 x/skill:review")).toEqual([]);
    expect(chips("# Title\n## 2 things")).toEqual([]);
    expect(chips("@ alone, # alone, $ alone")).toEqual([]);
  });

  test("punctuation after a mention is not part of it", () => {
    expect(promptParts("(@a.ts). #7!")).toEqual([
      { kind: "text", text: "(" },
      { kind: "file", text: "@a.ts", value: "a.ts" },
      { kind: "text", text: "). " },
      { kind: "pull-request", text: "#7", value: "7" },
      { kind: "text", text: "!" },
    ]);
  });
});

describe("mentionRanges", () => {
  test("gives each chip's place in the text", () => {
    expect(mentionRanges("a @b.ts c #4")).toEqual([
      { kind: "file", value: "b.ts", start: 2, end: 7 },
      { kind: "pull-request", value: "4", start: 10, end: 12 },
    ]);
  });
});

describe("removeMention", () => {
  test("takes the token and one space next to it", () => {
    expect(removeMention("a @b.ts c", { start: 2, end: 7 })).toBe("a c");
    expect(removeMention("@b.ts c", { start: 0, end: 5 })).toBe("c");
    expect(removeMention("a @b.ts", { start: 2, end: 7 })).toBe("a");
    expect(removeMention("a\n@b.ts\nc", { start: 2, end: 7 })).toBe("a\n\nc");
  });
});
