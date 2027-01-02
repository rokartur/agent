// T3-143, T3-144: the appearance settings as data. Expectations: plans/ade-t3-evidence/appearance.md §1.1, §1.2.
import { describe, expect, test } from "vitest";
import { STORAGE_VERSION, normalizeSettings, readStored, writeStored } from "./appearance-model";

test("panels take 200 ms by default, and a chosen motion stays", () => {
  expect(normalizeSettings({}).panelMotionMs).toBe(200);
  expect(normalizeSettings({ panelMotionMs: 0 }).panelMotionMs).toBe(0);
  expect(normalizeSettings({ panelMotionMs: 180 }).panelMotionMs).toBe(180);
});

describe("A-03 / A-04 / T-02 storage", () => {
  test("a write is read back, and a field this version does not know survives it", () => {
    const loaded = readStored(
      JSON.stringify({ version: 1, settings: { contrast: 130 }, themes: [], future: { a: 1 } }),
    );
    expect(loaded.status).toBe("ok");
    expect(loaded.settings.contrast).toBe(130);
    const text = writeStored({ settings: { ...loaded.settings, glass: 60 }, themes: [] }, loaded.extra);
    const parsed = JSON.parse(text);
    expect(parsed.version).toBe(STORAGE_VERSION);
    expect(parsed.future).toEqual({ a: 1 });
    expect(readStored(text).settings).toMatchObject({ contrast: 130, glass: 60 });
  });

  test("a newer format is read for the fields that fit and marked, so the store never overwrites it", () => {
    const loaded = readStored(JSON.stringify({ version: 99, settings: { contrast: 140, scheme: "sparkly" } }));
    expect(loaded.status).toBe("newer");
    expect(loaded.settings.contrast).toBe(140);
    expect(loaded.settings.scheme).toBe("system");
  });
});
