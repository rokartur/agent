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
  expect(DEFAULT_PREFS).toEqual({
    speechAcceleration: "auto",
    speechModelUnloadTimeout: "min_15",
    speechStreaming: true,
    voiceMicrophones: [],
    rawAudio: false,
    speechTranslateToEnglish: false,
    voiceShortcutMode: "auto",
    voiceLook: "characters",
    voiceEngine: "auto",
    readAloudRate: 1,
    skipCodeBlocks: true,
  });
});

test("a saved change is read back and keeps the other values", () => {
  const storage = memory();
  expect(savePrefs({ readAloudRate: 1.5 }, storage)).toEqual({ ...DEFAULT_PREFS, readAloudRate: 1.5 });
  savePrefs({ voiceEngine: "whisper" }, storage);
  expect(loadPrefs(storage)).toEqual({
    speechAcceleration: "auto",
    speechModelUnloadTimeout: "min_15",
    speechStreaming: true,
    voiceMicrophones: [],
    rawAudio: false,
    speechTranslateToEnglish: false,
    voiceShortcutMode: "auto",
    voiceLook: "characters",
    voiceEngine: "whisper",
    readAloudRate: 1.5,
    skipCodeBlocks: true,
  });
  expect(Object.keys(storage.data)).toEqual([PREFS_KEY]);
});

test("damaged or foreign values fall back to the defaults, value by value", () => {
  expect(loadPrefs(memory({ [PREFS_KEY]: "{not json" }))).toEqual(DEFAULT_PREFS);
  expect(loadPrefs(memory({ [PREFS_KEY]: "[]" }))).toEqual(DEFAULT_PREFS);
  const mixed = JSON.stringify({
    voiceShortcutMode: "tap",
    voiceLook: "bars",
    rawAudio: "true",
    voiceEngine: 7,
    readAloudRate: 9,
    skipCodeBlocks: false,
    extra: "x",
  });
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

test("microphone priority keeps the first occurrence of each valid label", () => {
  const storage = memory({
    [PREFS_KEY]: JSON.stringify({ voiceMicrophones: [false, "A", null, "B", "A", "", "x".repeat(513)] }),
  });
  expect(loadPrefs(storage).voiceMicrophones).toEqual(["A", "B"]);
  expect(savePrefs({ speechStreaming: false }, storage).voiceMicrophones).toEqual(["A", "B"]);
});

test("what reads aloud is kept, and a value from elsewhere is left out", () => {
  const storage = memory();
  savePrefs({ readAloudEngine: "xai", readAloudChoices: { xai: { voice: "ara" } } }, storage);
  expect(loadPrefs(storage)).toMatchObject({ readAloudEngine: "xai", readAloudChoices: { xai: { voice: "ara" } } });
  const mixed = JSON.stringify({
    readAloudEngine: "openai",
    readAloudChoices: { local: { model: "kokoro-82m", voice: 7 }, xai: "ara", other: { model: "x" } },
  });
  const loaded = loadPrefs(memory({ [PREFS_KEY]: mixed }));
  expect(loaded).not.toHaveProperty("readAloudEngine");
  expect(loaded.readAloudChoices).toEqual({ local: { model: "kokoro-82m" } });
});
