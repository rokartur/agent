import { describe, expect, test } from "vitest";
import { detectTrigger, insertSkillCommand, replaceTrigger } from "./composer-triggers";

const at = (text: string) => detectTrigger(text, text.length);

describe("detectTrigger", () => {
  test("a slash at the start of the prompt opens the commands", () => {
    expect(at("/")).toEqual({ kind: "command", query: "", start: 0, end: 1, atStart: true });
    expect(at("  /rev")).toEqual({ kind: "command", query: "rev", start: 2, end: 6, atStart: true });
    expect(at("/skill:rev")).toMatchObject({ kind: "command", query: "skill:rev" });
  });

  test("a slash later in the prompt is still a trigger, but not at the start", () => {
    expect(at("please /mo")).toEqual({ kind: "command", query: "mo", start: 7, end: 10, atStart: false });
    expect(at("line one\n/mo")).toMatchObject({ kind: "command", atStart: false });
  });

  test("a path is not a command", () => {
    expect(at("!echo /rev")).toBeNull();
    expect(at("!!echo /rev")).toBeNull();
    expect(at("/usr/bin")).toBeNull();
    expect(at("see /src/main")).toBeNull();
    expect(at("C:\\dir /a\\b")).toBeNull();
    expect(at("src/main")).toBeNull();
  });

  test("the caret decides which token is read", () => {
    expect(detectTrigger("/model later", 6)).toMatchObject({ kind: "command", query: "model", start: 0, end: 6 });
    expect(detectTrigger("/model later", 3)).toMatchObject({ kind: "command", query: "mo", end: 3 });
    expect(detectTrigger("/model later", 9)).toBeNull();
    expect(detectTrigger("/model ", 7)).toBeNull();
  });

  test("a dollar opens the skills unless it is an amount of money", () => {
    expect(at("$")).toMatchObject({ kind: "skill", query: "" });
    expect(at("run $rev")).toMatchObject({ kind: "skill", query: "rev", start: 4, atStart: false });
    for (const money of ["$5", "$10k", "$5-10", "$20/month", "$1,000+", "$3.50", "$12.", "$40)"])
      expect(at(`costs ${money}`), money).toBeNull();
    expect(at("a$b")).toBeNull();
  });

  test("a colon opens the skill expander only at the start of a word", () => {
    expect(at(":")).toMatchObject({ kind: "expand", query: "" });
    expect(at("use :rev-2")).toMatchObject({ kind: "expand", query: "rev-2", start: 4 });
    expect(at("12:30")).toBeNull();
    expect(at("note:")).toBeNull();
    expect(at(":)")).toBeNull();
    expect(at("::")).toBeNull();
  });

  test("an at sign opens the mentions unless it points at lines", () => {
    expect(at("@")).toMatchObject({ kind: "mention", query: "" });
    expect(at("see @src/ma")).toMatchObject({ kind: "mention", query: "src/ma", start: 4 });
    expect(at("@thread:ab")).toMatchObject({ kind: "mention", query: "thread:ab" });
    expect(at("@table.tsx:266-271")).toBeNull();
    expect(at("@terminal-1:12")).toBeNull();
    expect(at("mail@host")).toBeNull();
  });

  test("a hash opens the pull requests", () => {
    expect(at("#")).toMatchObject({ kind: "pull-request", query: "" });
    expect(at("fixes #12")).toMatchObject({ kind: "pull-request", query: "12", start: 6 });
    expect(at("(#fix-menu")).toMatchObject({ kind: "pull-request", query: "fix-menu", start: 1 });
    expect(at("##")).toBeNull();
    expect(at("@#12")).toMatchObject({ kind: "mention" });
    expect(at("a#1")).toBeNull();
  });

  test("nothing opens inside a word, after a space or in an empty prompt", () => {
    expect(at("")).toBeNull();
    expect(at("hello")).toBeNull();
    expect(at("/model ")).toBeNull();
    expect(detectTrigger("@a", 0)).toBeNull();
  });
});

describe("replaceTrigger", () => {
  test("puts the replacement over the token and the caret after it", () => {
    expect(replaceTrigger("see @ma now", { start: 4, end: 7 }, "@src/main.rs ")).toEqual({
      text: "see @src/main.rs now",
      caret: 17,
    });
  });

  test("a replacement that ends in a space takes one space that follows it, not two", () => {
    expect(replaceTrigger("/mo  rest", { start: 0, end: 3 }, "/model ")).toEqual({ text: "/model  rest", caret: 7 });
    expect(replaceTrigger("/mo", { start: 0, end: 3 }, "/model ")).toEqual({ text: "/model ", caret: 7 });
  });

  test("an empty replacement removes the token", () => {
    expect(replaceTrigger("a /model b", { start: 2, end: 8 }, "")).toEqual({ text: "a  b", caret: 2 });
  });
});

test("a slash skill takes the prompt as arguments and leaves the caret before later text", () => {
  const draft = "check pears /rev today";
  expect(insertSkillCommand(draft, detectTrigger(draft, 16)!, "/skill:review ")).toEqual({
    text: "/skill:review check pears today",
    caret: 25,
  });
});
