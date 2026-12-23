import { expect, test } from "vitest";
import { createKillRing, isSpeedKey, isUndoKey, lineEdit, yankEdit } from "./composer-line-keys";

const press = (key: string, code: string, mods: { ctrl?: boolean; shift?: boolean; alt?: boolean } = {}) =>
  ({
    type: "keydown",
    key,
    code,
    ctrlKey: !!mods.ctrl,
    shiftKey: !!mods.shift,
    altKey: !!mods.alt,
    metaKey: false,
    repeat: false,
    isComposing: false,
    defaultPrevented: false,
    keyCode: 0,
    getModifierState: () => false,
  }) as unknown as KeyboardEvent;

test("KEY-36: Alt+D, Alt+Delete and Ctrl+Delete remove the next word and stop at the end of the line", () => {
  for (const event of [
    press("d", "KeyD", { alt: true }),
    press("Delete", "Delete", { alt: true }),
    press("Delete", "Delete", { ctrl: true }),
  ]) {
    expect(lineEdit(event, "one two\nthree", 3, 3)).toEqual({ text: "one\nthree", start: 3, end: 3, killed: " two" });
    expect(lineEdit(event, "one\ntwo", 3, 3)?.text).toBe("one\ntwo");
    expect(lineEdit(event, "one two", 0, 5)).toMatchObject({ text: "wo", killed: "one t" });
  }
  // AltGr on Windows is Ctrl+Alt: it types a letter.
  expect(lineEdit(press("d", "KeyD", { alt: true, ctrl: true }), "one two", 0, 0)).toBeNull();
});

test("KEY-35: Ctrl+Y writes the last removed text and Alt+Y puts the ones before it in its place", () => {
  const ring = createKillRing();
  const y = press("y", "KeyY", { ctrl: true });
  const older = press("y", "KeyY", { alt: true });
  // Nothing was removed: the key is the platform's own.
  expect(yankEdit(y, ring, "text", 0, 0)).toBeNull();
  for (const killed of ["first", "", "second"]) ring.push(killed);
  const yanked = yankEdit(y, ring, "a  b", 2, 2)!;
  expect(yanked).toEqual({ text: "a second b", start: 8, end: 8 });
  const popped = yankEdit(older, ring, yanked.text, 8, 8)!;
  expect(popped).toEqual({ text: "a first b", start: 7, end: 7 });
  expect(yankEdit(older, ring, popped.text, 7, 7)?.text).toBe("a second b");
  expect(yankEdit(older, ring, "edited since", 0, 0)).toBeNull();
});

test("a line break joined by Ctrl+U is no removed text", () => {
  expect(lineEdit(press("u", "KeyU", { ctrl: true }), "a\nb", 2, 2)).toMatchObject({ text: "ab", killed: "" });
});

test("KEY-42: Ctrl+_ undoes, sent as an underscore or as Shift with the minus", () => {
  expect(isUndoKey(press("_", "Minus", { ctrl: true, shift: true }))).toBe(true);
  expect(isUndoKey(press("_", "Minus", { ctrl: true }))).toBe(true);
  expect(isUndoKey(press("-", "Minus", { ctrl: true, shift: true }))).toBe(true);
  expect(isUndoKey(press("-", "Minus", { ctrl: true }))).toBe(false);
  expect(isUndoKey(press("_", "Minus", { ctrl: true, alt: true }))).toBe(false);
});

test("KEY-40: Option+O changes the speed, but a letter of the language stays text", () => {
  expect(isSpeedKey(press("ø", "KeyO", { alt: true }), true)).toBe(true);
  expect(isSpeedKey(press("ó", "KeyO", { alt: true }), true)).toBe(false);
  expect(isSpeedKey(press("o", "KeyO", { alt: true }), false)).toBe(true);
  expect(isSpeedKey(press("o", "KeyO", { alt: true, ctrl: true }), false)).toBe(false);
});
