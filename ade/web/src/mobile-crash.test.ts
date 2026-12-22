// Startup crashes (MOB-06): kept a week on the device, without what the person wrote, addresses, paths or codes.
import { describe, expect, it } from "vitest";
import { buildOf, crashReport, createCrashLog, frame, sanitize, stackOf } from "./mobile-crash";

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

  it("keeps a frame's function and file, not its address or query", () => {
    expect(frame("    at sendPrompt (https://computer.test/assets/mobile-ipc-AbC123.js?v=1:10:20)")).toBe(
      "sendPrompt (mobile-ipc-AbC123.js:10:20)",
    );
    expect(frame("render@https://computer.test/assets/mobile-app.js:5:7")).toBe("render (mobile-app.js:5:7)");
    const error = new Error("boom");
    error.stack =
      "Error: boom\n    at one (https://computer.test/assets/a.js:1:2)\n    at two (https://computer.test/assets/b.js:3:4)";
    expect(stackOf(error)).toEqual(["one (a.js:1:2)", "two (b.js:3:4)"]);
  });

  it("records a start that never reached its first screen, and only startup errors", () => {
    const storage = memoryStorage();
    let now = Date.UTC(2026, 11, 1);
    const first = createCrashLog(storage, { now: () => now, version: "1.0.0", build: "mobile-abc" });
    first.begin();
    // The page closed while it still started: the next start says so.
    now += 1000;
    const second = createCrashLog(storage, { now: () => now, version: "1.0.0", build: "mobile-abc" });
    second.begin();
    second.error("error", new Error("Failed at /Users/someone/x"));
    second.ready();
    second.error("error", new Error("after the first screen"));
    const crashes = second.list();
    expect(crashes.map((crash) => crash.kind)).toEqual(["unfinished", "error"]);
    expect(JSON.stringify(crashes)).not.toContain("someone");
    expect(JSON.stringify(crashes)).not.toContain("after the first screen");
    now += 8 * 86_400_000;
    expect(second.list()).toEqual([]);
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

  it("MOB-06: removes free text from older entries on startup before opening diagnostics", () => {
    const storage = memoryStorage();
    const key = "agent-mobile:crashes";
    storage.setItem(
      key,
      JSON.stringify([
        {
          at: 123,
          kind: "error",
          name: "SyntaxError",
          message: "Please call a friend",
          stack: ["notes", "init (mobile.js:1:2)"],
          version: "1",
          build: "abc",
        },
      ]),
    );
    const log = createCrashLog(storage, { now: () => 456, version: "2", build: "xyz" });
    log.begin();
    expect(storage.getItem(key)).not.toMatch(/Please call|notes/);
    expect(log.list()).toMatchObject([{ name: "SyntaxError", stack: ["init (mobile.js:1:2)"] }]);
  });

  it("writes a report to share and names the build by its bundle", () => {
    const report = crashReport(
      [
        {
          at: Date.UTC(2026, 11, 2),
          kind: "error",
          name: "TypeError",
          message: "x is undefined",
          stack: ["f (a.js:1:2)"],
          version: "1.0.0",
          build: "mobile-abc",
        },
      ],
      { version: "1.0.0", build: "mobile-abc", host: "1.0.0", device: "iPhone · Safari" },
    );
    expect(report).toContain("Agent mobile 1.0.0 (mobile-abc)");
    expect(report).toContain("--- 2026-12-02T00:00:00.000Z ---");
    expect(report).toContain("  at f (a.js:1:2)");
    expect(buildOf("https://computer.test/assets/mobile-main-B7x_Q2-c.js?v=1")).toBe("mobile-main-B7x_Q2-c");
    expect(buildOf("https://computer.test/src/mobile-main.tsx")).toBe("dev");
  });
});
