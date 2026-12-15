import { expect, test } from "vitest";
import { matches, parse, recorded, resolve } from "./keys";

const press = (
  code: string,
  key: string,
  mods: { ctrl?: boolean; alt?: boolean; shift?: boolean; meta?: boolean } = {},
) => ({
  code,
  key,
  ctrlKey: !!mods.ctrl,
  altKey: !!mods.alt,
  shiftKey: !!mods.shift,
  metaKey: !!mods.meta,
});

test("a rebound command takes its new key, an unassigned one none, the rest their defaults", () => {
  const keys = resolve({ "ade::ToggleSidebar": "cmd-shift-u", "ade::CommandPalette": null });
  expect(keys.get("ade::ToggleSidebar")).toEqual({ key: "u", ctrl: false, alt: false, shift: true, meta: true });
  expect(keys.get("ade::CommandPalette")).toBeNull();
  // Off macOS secondary is ctrl.
  expect(keys.get("ade::JumpPalette")).toEqual({ key: "j", ctrl: true, alt: false, shift: false, meta: false });
});

test("a stroke matches the key under the finger with exactly its modifiers", () => {
  const stroke = parse("cmd-shift-]")!;
  expect(matches(press("BracketRight", "}", { meta: true, shift: true }), stroke)).toBe(true);
  expect(matches(press("BracketRight", "]", { meta: true }), stroke)).toBe(false);
  expect(matches(press("BracketRight", "}", { meta: true, shift: true, alt: true }), stroke)).toBe(false);
  // Option changes the typed character on macOS, not the key.
  expect(matches(press("KeyB", "∫", { ctrl: true, alt: true }), parse("ctrl-alt-b")!)).toBe(true);
  expect(matches(press("Backquote", "`", { ctrl: true }), parse("ctrl-`")!)).toBe(true);
  expect(matches(press("Backquote", "~", { ctrl: true, shift: true }), parse("ctrl-~")!)).toBe(true);
  expect(matches(press("F6", "F6"), parse("f6")!)).toBe(true);
});

test("the recorder writes a key as keybindings.json does, and waits past a lone modifier", () => {
  expect(recorded(press("KeyU", "U", { ctrl: true, shift: true }))).toBe("ctrl-shift-u");
  expect(recorded(press("BracketRight", "]", { meta: true }))).toBe("super-]");
  expect(recorded(press("ShiftLeft", "Shift", { shift: true }))).toBeNull();
  expect(parse(recorded(press("F6", "F6"))!)).toEqual(parse("f6"));
});

test("the minus key and a bad modifier parse as gpui reads them", () => {
  expect(parse("cmd--")).toEqual({ key: "-", ctrl: false, alt: false, shift: false, meta: true });
  expect(parse("hyper-a")).toBeNull();
  expect(parse("ctrl-k ctrl-s")).toBeNull();
});
