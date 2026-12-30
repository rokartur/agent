import { describe, expect, test } from "vitest";
import { createDevicePreferencesStore, DEVICE_PREFERENCES_KEY } from "./settings-store";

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
});
