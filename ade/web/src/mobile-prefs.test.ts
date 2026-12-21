// The device's own settings (MOB-03): saved where the browser allows, applied anyway where it does not.
import { describe, expect, it } from "vitest";
import { createPrefs, move, place, placedFor, unplace } from "./mobile-prefs";

describe("device settings", () => {
  it("keeps the Return key and placed widgets per computer", () => {
    const values = new Map<string, string>();
    const storage = {
      getItem: (key: string) => values.get(key) ?? null,
      setItem: (key: string, value: string) => void values.set(key, value),
      removeItem: (key: string) => void values.delete(key),
    } as Storage;
    const prefs = createPrefs(storage);
    expect(prefs.getState().returnKey).toBe("send");
    expect(placedFor(prefs.getState(), "host-a")).toEqual(["usage"]);
    prefs.update({ returnKey: "newline" });
    prefs.update((state) => place(state, "host-a", "w1"));
    prefs.update((state) => move(state, "host-a", "w1", -1));
    expect(placedFor(prefs.getState(), "host-a")).toEqual(["w1", "usage"]);
    expect(placedFor(prefs.getState(), "host-b")).toEqual(["usage"]);
    const again = createPrefs(storage);
    expect(again.getState().returnKey).toBe("newline");
    again.update((state) => unplace(state, "host-a", "usage"));
    expect(placedFor(again.getState(), "host-a")).toEqual(["w1"]);
  });

  it("applies a setting where the browser keeps nothing", () => {
    const refusing = {
      getItem: () => {
        throw new Error("SecurityError");
      },
      setItem: () => {
        throw new Error("QuotaExceededError");
      },
      removeItem: () => {},
    } as unknown as Storage;
    const prefs = createPrefs(refusing);
    prefs.update({ returnKey: "newline" });
    expect(prefs.getState().returnKey).toBe("newline");
  });
});
