import { afterEach, expect, test, vi } from "vitest";
import { snapshotPreferences, snapshotSound, updateSnapshotPreferences } from "./snapshot-feedback";

afterEach(() => vi.unstubAllGlobals());
test("snapshot feedback defaults are independent and an unknown sound is ignored", () => {
  const data = new Map<string, string>();
  vi.stubGlobal("localStorage", {
    getItem: (k: string) => data.get(k),
    setItem: (k: string, v: string) => data.set(k, v),
  });
  const defaults = snapshotPreferences();
  expect(defaults).toEqual({
    snapShotEnabled: false,
    snapShotShortcut: ["ShiftLeft", "ShiftRight"],
    snapShotSound: "soft-pop",
    snapShotPlaySound: true,
    snapShotFlash: true,
    snapShotAnimations: true,
    snapShotIncludeAccessibility: true,
  });
  updateSnapshotPreferences({ snapShotSound: "camera-shutter", snapShotPlaySound: false, snapShotFlash: false });
  expect(snapshotPreferences()).toEqual({
    ...defaults,
    snapShotSound: "camera-shutter",
    snapShotPlaySound: false,
    snapShotFlash: false,
  });
  const open = vi.fn();
  vi.stubGlobal("AudioContext", open);
  snapshotSound(snapshotPreferences());
  expect(open).not.toHaveBeenCalled();
  data.set("ade.snapshots.v1", JSON.stringify({ snapShotSound: "unknown" }));
  expect(snapshotPreferences()).toEqual(defaults);
});

test("invalid saved shortcuts cannot activate window capture", () => {
  for (const pair of [
    null,
    ["MetaLeft", "MetaLeft"],
    ["ShiftRight", "KeyA"],
    ["ShiftLeft"],
    ["ShiftLeft", ["MetaRight"]],
  ]) {
    vi.stubGlobal("localStorage", { getItem: () => JSON.stringify({ snapShotEnabled: true, snapShotShortcut: pair }) });
    expect(snapshotPreferences().snapShotEnabled).toBe(false);
  }
});
