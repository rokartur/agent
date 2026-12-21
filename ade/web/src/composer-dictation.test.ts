// Voice input for the answer to an agent's question: the words go only into the field the recording started in.
import { describe, expect, test } from "vitest";
import { takesDictation, type DictationField } from "./dictation.tsx";

const field = (change: Partial<DictationField> = {}): DictationField => ({
  isConnected: true,
  disabled: false,
  readOnly: false,
  selectionStart: 0,
  getClientRects: () => ({ length: 1 }),
  ...change,
});

describe("the field a recording's words go to (SES-01)", () => {
  test("the answer field the recording started in takes them while it is still the one shown", () => {
    const answer = field();
    expect(takesDictation(answer, answer)).toBe(true);
  });

  test("another question's field never gets them", () => {
    expect(takesDictation(field(), field())).toBe(false);
  });

  test("a form that closed, or gave the composer back to the message, leaves them nowhere to go", () => {
    expect(takesDictation(field(), null)).toBe(false);
    expect(takesDictation(field(), undefined)).toBe(false);
  });

  test("an answer without a field records nothing", () => {
    expect(takesDictation(null, null)).toBe(false);
  });

  test("a field that left the page, is not shown, or cannot be typed in is not written to", () => {
    for (const change of [
      { isConnected: false },
      { getClientRects: () => ({ length: 0 }) },
      { disabled: true },
      { readOnly: true },
    ] satisfies Partial<DictationField>[]) {
      const answer = field(change);
      expect(takesDictation(answer, answer)).toBe(false);
    }
  });

  test("a field without a caret, as a date or an e-mail address, has no place for the words", () => {
    const answer = field({ selectionStart: null });
    expect(takesDictation(answer, answer)).toBe(false);
  });
});
