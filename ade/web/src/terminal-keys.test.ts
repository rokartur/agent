import type { Terminal } from "@xterm/xterm";
import { expect, test, vi } from "vitest";
import { keyForApp } from "./terminal-keys";

function setup(flags: number) {
  const scrollLines = vi.fn();
  const term = { rows: 24, scrollLines, _core: { coreService: { kittyKeyboard: { flags } } } } as unknown as Terminal;
  const kept = (key: string, fields: Partial<KeyboardEvent> = {}) =>
    keyForApp(term, { type: "keydown", key, preventDefault: () => {}, ...fields } as KeyboardEvent);
  return { kept, scrollLines };
}

test("a program with the kitty protocol gets its chords, the app keeps its own", () => {
  const { kept, scrollLines } = setup(3);
  expect(kept("Enter", { shiftKey: true })).toBe(false);
  expect(kept("i", { ctrlKey: true })).toBe(false);
  expect(kept("PageUp")).toBe(false);
  expect(kept("Insert")).toBe(false);
  expect(scrollLines).not.toHaveBeenCalled();

  expect(kept("v", { metaKey: true })).toBe(true);
  expect(kept("Meta", { type: "keyup" })).toBe(true);
  expect(kept("V", { ctrlKey: true, shiftKey: true })).toBe(true);
  expect(kept("Insert", { shiftKey: true })).toBe(true);
  expect(kept("e", { type: "keyup", isComposing: true })).toBe(true);
  expect(kept("PageUp", { shiftKey: true })).toBe(true);
  expect(kept("PageUp", { shiftKey: true, type: "keyup" })).toBe(true);
  expect(scrollLines.mock.calls).toEqual([[-23]]);
});

test("without the protocol xterm decides about every key", () => {
  const { kept } = setup(0);
  expect(kept("v", { metaKey: true })).toBe(false);
  expect(kept("PageUp", { shiftKey: true })).toBe(false);
});
