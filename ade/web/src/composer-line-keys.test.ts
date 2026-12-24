import { expect, test } from "vitest";
import { createKillRing, isOptionKey, isUndoKey, lineEdit, yankEdit } from "./composer-line-keys";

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

test("KEY-38 KEY-39 KEY-40: Option with O, T or P is a shortcut, but a character of the language stays text", () => {
  for (const [letter, symbol, others] of [
    ["O", "ø", ["ó", "œ"]],
    ["T", "†", ["₺", "ţ"]],
    ["P", "π", ["þ"]],
  ] as const) {
    const option = (key: string, mods = {}) => press(key, `Key${letter}`, { alt: true, ...mods });
    for (const key of [symbol, letter, letter.toLowerCase()])
      expect(isOptionKey(option(key), letter, symbol, true)).toBe(true);
    for (const key of others) expect(isOptionKey(option(key), letter, symbol, true)).toBe(false);
    expect(isOptionKey(option(letter.toLowerCase()), letter, symbol, false)).toBe(true);
    expect(isOptionKey(option(letter.toLowerCase(), { ctrl: true }), letter, symbol, false)).toBe(false);
  }
  expect(isOptionKey(press("∏", "KeyP", { alt: true, shift: true }), "Shift+P", "∏", true)).toBe(true);
  expect(isOptionKey(press("∏", "KeyP", { alt: true, shift: true }), "P", "π", true)).toBe(false);
});

const TAG = "[Pasted text #1 +4 lines]";
const LONG = "one\ntwo\nthree\nfour";

test("DYN-15: a key that deletes or passes a word takes a paste tag whole", () => {
  const pastes = new Map([[TAG, LONG]]);
  const text = `Look: ${TAG} now`;
  const end = 6 + TAG.length;
  const edit = (event: KeyboardEvent, at: number, to = at) => lineEdit(event, text, at, to, pastes);
  for (const event of [
    press("Backspace", "Backspace", { alt: true }),
    press("Backspace", "Backspace", { alt: true, shift: true }),
    press("Backspace", "Backspace", { ctrl: true }),
    press("w", "KeyW", { ctrl: true }),
  ]) {
    expect(edit(event, end)).toEqual({ text: "Look:  now", start: 6, end: 6, killed: TAG });
    // From inside the tag, and with half of it selected.
    expect(edit(event, 12)?.text).toBe("Look:  now");
    expect(edit(event, 12, end + 2)?.text).toBe("Look: ow");
  }
  for (const event of [press("d", "KeyD", { alt: true }), press("Delete", "Delete", { ctrl: true })])
    expect(edit(event, 5)).toEqual({ text: "Look: now", start: 5, end: 5, killed: ` ${TAG}` });
  expect(edit(press("ArrowLeft", "ArrowLeft", { alt: true }), end)).toMatchObject({ text, start: 6 });
  expect(edit(press("ArrowRight", "ArrowRight", { alt: true }), 6)).toMatchObject({ text, start: end });
  for (const [key, code] of [
    ["k", "KeyK"],
    ["u", "KeyU"],
  ] as const) {
    const left = edit(press(key, code, { ctrl: true }), 12)!.text;
    expect(left === `Look: ${TAG}` || left === " now").toBe(true);
  }
  // Text that only looks like a tag is words.
  expect(lineEdit(press("w", "KeyW", { ctrl: true }), text, end, end)?.text).toBe("Look: [Pasted text #1 +4  now");
});

test("DYN-15 KEY-35: Ctrl+Y gives back the tag while the draft has the paste, and the text once it was sent", () => {
  const pastes = new Map([[TAG, LONG]]);
  const ring = createKillRing(pastes);
  ring.push(`see ${TAG}`);
  const y = press("y", "KeyY", { ctrl: true });
  expect(yankEdit(y, ring, `a ${TAG}`, 4, 4)?.text).toBe(`a ${TAG}see ${TAG}`);
  pastes.clear();
  expect(yankEdit(y, ring, "", 0, 0)?.text).toBe(`see ${LONG}`);
});
