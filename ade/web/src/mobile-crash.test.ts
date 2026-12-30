// Startup crashes (MOB-06): kept a week on the device, without what the person wrote, addresses, paths or codes.
import { describe, expect, it } from "vitest";
import { createCrashLog, sanitize } from "./mobile-crash";

function memoryStorage() {
  const values = new Map<string, string>();
  return {
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => void values.set(key, value),
    removeItem: (key: string) => void values.delete(key),
    values,
  };
}

describe("crash log", () => {
  it("takes words, links, addresses, home paths, tokens and numbers out of a message", () => {
    const text = sanitize(
      'Cannot send "my secret plan" to https://computer.test/x?token=abc for person@example.test in /Users/someone/project with key sk_live_ABCDEFGHIJKLMNOPQRSTUV and 123456\nsecond line',
    );
    expect(text).not.toMatch(/secret plan|computer\.test|person@|someone|ABCDEFGHIJ|123456|second line/);
    expect(text).toContain('"…"');
    expect(text).toContain("[link]");
    expect(text).toContain("[address]");
    expect(text).toContain("~");
    expect(sanitize("x".repeat(400)).length).toBeLessThanOrEqual(160);
  });

  it("MOB-06: keeps neither an unquoted prompt nor a rejection body, and expires after seven days", () => {
    const storage = memoryStorage();
    let now = Date.UTC(2026, 11, 1);
    const log = createCrashLog(storage, { now: () => now, version: "1.0", build: "mobile-abc" });
    const text = "Please help with the school play";
    const error = new Error(text);
    error.name = text;
    error.stack = text + "\nsecondLine\n    at render (https://computer.test/assets/mobile.js:5:4)";
    for (const reason of [error, text]) {
      log.begin();
      log.error("rejection", reason);
      expect(storage.getItem("agent-mobile:crashes")).not.toContain(text);
    }
    now += 7 * 86_400_000 - 1;
    expect(log.list()).toHaveLength(2);
    expect(log.list()[0]?.stack).toEqual(["render (mobile.js:5:4)"]);
    now += 2;
    expect(log.list()).toEqual([]);
    expect(storage.getItem("agent-mobile:crashes")).toBe("[]");
  });
});
