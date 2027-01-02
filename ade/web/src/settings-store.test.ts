import { describe, expect, test } from "vitest";
import {
  changedDevicePreferences,
  createDevicePreferencesStore,
  DEVICE_PREFERENCES_KEY,
  parseDevicePreferences,
} from "./settings-store";

function memory(initial: Record<string, string> = {}) {
  const values = new Map(Object.entries(initial));
  return {
    values,
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => void values.set(key, value),
    removeItem: (key: string) => void values.delete(key),
  };
}

describe("device preferences", () => {
  test("a document from a newer build keeps its unknown fields and its unknown language code through a write", () => {
    const storage = memory({
      [DEVICE_PREFERENCES_KEY]: JSON.stringify({ version: 7, language: "tlh", from_a_newer_build: { kept: true } }),
    });
    const store = createDevicePreferencesStore(storage);
    expect(store.get().language).toBe("tlh");
    store.set({ timestampFormat: "12-hour" });
    const written = JSON.parse(storage.values.get(DEVICE_PREFERENCES_KEY)!);
    expect(written.from_a_newer_build).toEqual({ kept: true });
    expect(written.language).toBe("tlh");
    expect(written.timestampFormat).toBe("12-hour");
  });

  test("folding of background updates starts off and is read again after a restart", () => {
    const storage = memory();
    const store = createDevicePreferencesStore(storage);
    expect(store.get().foldBackgroundUpdates).toBe(false);
    store.set({ foldBackgroundUpdates: true });
    expect(createDevicePreferencesStore(storage).get().foldBackgroundUpdates).toBe(true);
  });

  test("diffs show in the chat until this device hides them, also after a restart", () => {
    const storage = memory();
    const store = createDevicePreferencesStore(storage);
    expect(store.get().diffsInChat).toBe(true);
    store.set({ diffsInChat: false });
    const restarted = createDevicePreferencesStore(storage).get();
    expect(restarted.diffsInChat).toBe(false);
    expect(changedDevicePreferences(restarted)).toEqual(["Diffs in chat"]);
  });

  test("a file link opens in the dialog until this device picks the side panel", () => {
    const opens = (stored: unknown) =>
      parseDevicePreferences(JSON.stringify({ fileLinkOpenTarget: stored })).preferences;
    expect(opens(undefined).fileLinkOpenTarget).toBe("dialog");
    expect(opens("window").fileLinkOpenTarget).toBe("dialog");
    expect(opens("panel").fileLinkOpenTarget).toBe("panel");
    expect(changedDevicePreferences(opens("panel"))).toEqual(["Open file links in"]);
  });
});
