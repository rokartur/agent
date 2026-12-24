import { expect, test } from "vitest";
import {
  dropPastes,
  expandPastes,
  foldPastes,
  pasteAt,
  pasteEdit,
  pasteKey,
  pastePreview,
  pastesOf,
  wholeTags,
  type Pastes,
} from "./composer-pastes";

const LONG = "one\ntwo\nthree\nfour";
const TAG = "[Pasted text #1 +4 lines]";
const pasted = (text: string, at: number, block: string, pastes: Pastes) => {
  const edit = pasteEdit({ text, start: at, end: at }, block, pastes)!;
  return text.slice(0, edit.start) + edit.insert + text.slice(edit.end);
};

test("a paste of more than 3 lines is one tag, which is written out in what leaves the field", () => {
  const pastes: Pastes = new Map();
  expect(pasteEdit({ text: "", start: 0, end: 0 }, "one\ntwo\nthree\n", pastes)).toBeNull();
  const first = pasted("look: ", 6, LONG.replaceAll("\n", "\r\n"), pastes);
  expect(first).toBe(`look: ${TAG}`);
  const both = pasted(`${first} `, first.length + 1, "a\nb\nc\nd\ne\n", pastes);
  expect(both).toBe(`look: ${TAG} [Pasted text #2 +5 lines]`);
  expect(expandPastes(both, pastes)).toBe(`look: ${LONG} a\nb\nc\nd\ne\n`);
  expect(expandPastes("[Pasted text #9 +9 lines]", pastes)).toBe("[Pasted text #9 +9 lines]");
});

test("the same paste again at its tag writes it out, another one or elsewhere makes a new tag", () => {
  const pastes: Pastes = new Map([[TAG, LONG]]);
  const text = `x ${TAG} y`;
  expect(pasteEdit({ text, start: 2 + TAG.length, end: 2 + TAG.length }, LONG, pastes)).toEqual({
    start: 2,
    end: 2 + TAG.length,
    insert: LONG,
  });
  expect(pasteEdit({ text, start: 0, end: 0 }, LONG, pastes)?.insert).toBe("[Pasted text #2 +4 lines]");
  expect(pasteEdit({ text, start: 5, end: 5 }, "a\nb\nc\nd", pastes)?.insert).toBe("[Pasted text #3 +4 lines]");
});

test("a sent message forgets its pastes and a stored draft shows the ones it still has as tags", () => {
  const pastes: Pastes = new Map([
    [TAG, LONG],
    ["[Pasted text #2 +4 lines]", "a\nb\nc\nd"],
  ]);
  expect(foldPastes(`see ${LONG} and $& more`, pastes)).toBe(`see ${TAG} and $& more`);
  dropPastes(`see ${TAG}`, pastes);
  expect([...pastes.keys()]).toEqual(["[Pasted text #2 +4 lines]"]);
  expect(pasted("", 0, LONG, pastes)).toBe(TAG);
  dropPastes(`see ${TAG}`, pastes, `again ${TAG}`);
  expect(pastes.has(TAG)).toBe(true);
  expect(pastesOf("a")).toBe(pastesOf("a"));
  expect(pastesOf("a")).not.toBe(pastesOf("b"));
});

test("a selection that cuts a tag takes all of it, and nothing is pasted or typed inside one", () => {
  const pastes: Pastes = new Map([[TAG, LONG]]);
  const text = `ab${TAG}cd`;
  const end = 2 + TAG.length;
  expect(wholeTags(text, 1, 4, pastes)).toEqual({ start: 1, end });
  expect(wholeTags(text, 6, end + 1, pastes)).toEqual({ start: 2, end: end + 1 });
  expect(wholeTags(text, 6, 6, pastes)).toEqual({ start: end, end });
  for (const [from, to] of [
    [0, 2],
    [2, 2],
    [end, end],
    [2, end],
  ] as const)
    expect(wholeTags(text, from, to, pastes)).toEqual({ start: from, end: to });
  expect(pasteEdit({ text, start: 5, end: end + 1 }, "a\nb\nc\nd", pastes)).toMatchObject({ start: 2, end: end + 1 });
  const key = (name: string, mods = {}) =>
    pasteKey(
      { key: name, shiftKey: false, ctrlKey: false, altKey: false, metaKey: false, ...mods },
      text,
      1,
      4,
      pastes,
    );
  for (const name of ["Backspace", "Delete", "x"]) expect(key(name)).toEqual({ text, start: 1, end, keep: true });
  // Option and AltGr type letters too; a shortcut types nothing.
  expect(key("ó", { altKey: true })).toMatchObject({ end });
  expect(key("@", { altKey: true, ctrlKey: true })).toMatchObject({ end });
  expect(key("c", { metaKey: true })).toBeNull();
  expect(key("c", { ctrlKey: true })).toBeNull();
  expect(key("ArrowLeft")).toBeNull();
});

test("the box shows the first 6 lines and how many are left", () => {
  const lines = (count: number) => Array.from({ length: count }, (_, i) => `line ${i + 1}`);
  expect(pastePreview(lines(12).join("\n"))).toEqual({ lines: lines(6), more: 6 });
  expect(pastePreview(lines(7).join("\n") + "\n")).toEqual({ lines: lines(7), more: 0 });
});

test("a tag is one character to the arrows, Backspace and Delete, and nothing is typed inside it", () => {
  const pastes: Pastes = new Map([[TAG, LONG]]);
  const text = `ab${TAG}cd`;
  const end = 2 + TAG.length;
  const key = (name: string, at: number, shiftKey = false) =>
    pasteKey({ key: name, shiftKey, ctrlKey: false, altKey: false, metaKey: false }, text, at, at, pastes);
  expect(key("Backspace", end)).toMatchObject({ text: "abcd", start: 2, keep: false });
  expect(key("Delete", 2)).toMatchObject({ text: "abcd", start: 2 });
  expect(key("ArrowLeft", end)).toMatchObject({ text, start: 2 });
  expect(key("ArrowRight", 2)).toMatchObject({ text, start: end });
  expect(key("x", 5)).toEqual({ text, start: end, end, keep: true });
  for (const [name, at] of [
    ["Backspace", 2],
    ["Delete", end],
    ["x", end],
    ["x", 2],
    ["Enter", 5],
  ] as const)
    expect(key(name, at)).toBeNull();
  expect(key("ArrowLeft", end, true)).toBeNull();
  expect(pasteAt(text, 0, end, pastes)).toBeNull();
});
