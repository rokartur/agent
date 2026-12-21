import { expect, test } from "vitest";
import { DEFAULT_PREFS, PREFS_KEY, loadPrefs, savePrefs, type PrefsStorage } from "./media-prefs";

function memory(initial: Record<string, string> = {}): PrefsStorage & { data: Record<string, string> } {
  const data = { ...initial };
  return {
    data,
    getItem: (key) => data[key] ?? null,
    setItem: (key, value) => void (data[key] = value),
  };
}

test("defaults follow T3: speed 1, code blocks skipped, the engine chosen by the app", () => {
  expect(loadPrefs(memory())).toEqual(DEFAULT_PREFS);
  expect(DEFAULT_PREFS).toEqual({ voiceEngine: "auto", readAloudRate: 1, skipCodeBlocks: true });
});

test("a saved change is read back and keeps the other values", () => {
  const storage = memory();
  expect(savePrefs({ readAloudRate: 1.5 }, storage)).toEqual({ ...DEFAULT_PREFS, readAloudRate: 1.5 });
  savePrefs({ voiceEngine: "whisper" }, storage);
  expect(loadPrefs(storage)).toEqual({ voiceEngine: "whisper", readAloudRate: 1.5, skipCodeBlocks: true });
  expect(Object.keys(storage.data)).toEqual([PREFS_KEY]);
});

test("damaged or foreign values fall back to the defaults, value by value", () => {
  expect(loadPrefs(memory({ [PREFS_KEY]: "{not json" }))).toEqual(DEFAULT_PREFS);
  expect(loadPrefs(memory({ [PREFS_KEY]: "[]" }))).toEqual(DEFAULT_PREFS);
  const mixed = JSON.stringify({ voiceEngine: 7, readAloudRate: 9, skipCodeBlocks: false, extra: "x" });
  expect(loadPrefs(memory({ [PREFS_KEY]: mixed }))).toEqual({ ...DEFAULT_PREFS, skipCodeBlocks: false });
});

test("storage that throws does not break the page", () => {
  const broken: PrefsStorage = {
    getItem: () => {
      throw new Error("denied");
    },
    setItem: () => {
      throw new Error("full");
    },
  };
  expect(loadPrefs(broken)).toEqual(DEFAULT_PREFS);
  expect(savePrefs({ skipCodeBlocks: false }, broken)).toEqual({ ...DEFAULT_PREFS, skipCodeBlocks: false });
});
