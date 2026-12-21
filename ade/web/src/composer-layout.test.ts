import { describe, expect, test } from "vitest";
import { COMPACT_WIDTH, collapsesComposer, compactFooter, showsContextRow } from "./composer-layout";

const resting = {
  narrow: true,
  forced: false,
  focused: false,
  text: "",
  wrapped: false,
  files: 0,
  request: false,
  dictating: false,
  editing: false,
};

describe("the collapsed composer (CHAT-06)", () => {
  test("a narrow view folds a composer nobody is in, with an empty or one-line draft", () => {
    expect(collapsesComposer(resting)).toBe(true);
    expect(collapsesComposer({ ...resting, text: "one line" })).toBe(true);
  });

  test("a wide view stays open unless the window asks for the fold", () => {
    expect(collapsesComposer({ ...resting, narrow: false })).toBe(false);
    expect(collapsesComposer({ ...resting, narrow: false, forced: true })).toBe(true);
  });

  test("focus, a draft of several lines, attachments, a question, dictation and a queued edit keep it open", () => {
    expect(collapsesComposer({ ...resting, focused: true })).toBe(false);
    expect(collapsesComposer({ ...resting, forced: true, focused: true })).toBe(false);
    expect(collapsesComposer({ ...resting, text: "two\nlines" })).toBe(false);
    expect(collapsesComposer({ ...resting, text: "one long wrapped line", wrapped: true })).toBe(false);
    expect(collapsesComposer({ ...resting, files: 1 })).toBe(false);
    expect(collapsesComposer({ ...resting, request: true })).toBe(false);
    expect(collapsesComposer({ ...resting, dictating: true })).toBe(false);
    expect(collapsesComposer({ ...resting, editing: true })).toBe(false);
  });
});

describe("the compact footer (CHAT-11)", () => {
  test("the pickers fold below 620 px of composer, and not before the composer was measured", () => {
    expect(COMPACT_WIDTH).toBe(620);
    expect(compactFooter(619.5)).toBe(true);
    expect(compactFooter(620)).toBe(false);
    expect(compactFooter(900)).toBe(false);
    expect(compactFooter(null)).toBe(false);
    expect(compactFooter(0)).toBe(false);
  });
});

describe("the row under the composer (CHAT-07)", () => {
  const started = { content: true, pristine: false, persist: false };

  test("a new thread shows it and a started one does not, as T3 Code's context strip", () => {
    expect(showsContextRow({ ...started, pristine: true })).toBe(true);
    expect(showsContextRow(started)).toBe(false);
  });

  test("the window can keep it under a started thread", () => {
    expect(showsContextRow({ ...started, persist: true })).toBe(true);
    expect(showsContextRow({ ...started, pristine: true, persist: true })).toBe(true);
  });

  test("with nothing to show there is no empty row, whatever the thread", () => {
    expect(showsContextRow({ content: false, pristine: true, persist: false })).toBe(false);
    expect(showsContextRow({ content: false, pristine: false, persist: true })).toBe(false);
    expect(showsContextRow({ content: false, pristine: true, persist: true })).toBe(false);
  });
});
