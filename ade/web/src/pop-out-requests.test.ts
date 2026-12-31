import { describe, expect, it } from "vitest";
import { isWindowCommand, readRequest } from "./pop-out-requests";

const known = new Set(["a", "b"]);
const script = {
  id: "dev",
  name: "Dev",
  command: "bun dev",
  icon: "play",
  run_on_worktree_create: false,
  wait_for_setup: false,
  run_on_settle: false,
  stop_on_settle: true,
  auto_open_preview: false,
  source: "agent.json",
};

describe("what a separate window may ask of the main one", () => {
  it("takes a request about a session that is there", () => {
    for (const request of [
      { kind: "session", session: "b", lane: false },
      { kind: "subagent", owner: "a", call: "call-1", automatic: false },
      { kind: "file", owner: "a", file: { path: "src/main.rs", line: 3 }, document: false },
      { kind: "browser", url: "http://localhost:3000", remember: true },
      { kind: "browser", url: "/tmp/saved.html", remember: false },
      { kind: "settings", place: "Providers" },
      { kind: "command", owner: "a", command: "/env auto" },
      { kind: "script", owner: "a", action: script, preview: false },
      { kind: "script", owner: "a", action: { ...script, preview_url: "http://localhost:3000" }, preview: true },
      { kind: "projects" },
      { kind: "float-device" },
    ])
      expect(readRequest(request, known)).toBe(request);
  });

  it("refuses a session it does not have, whatever the request", () => {
    expect(readRequest({ kind: "session", session: "gone", lane: false }, known)).toBeNull();
    expect(readRequest({ kind: "subagent", owner: "gone", call: null, automatic: false }, known)).toBeNull();
    expect(readRequest({ kind: "file", owner: "gone", file: { path: "a" }, document: false }, known)).toBeNull();
    expect(readRequest({ kind: "command", owner: "gone", command: "/quit" }, known)).toBeNull();
  });

  it("refuses what is no request, a script link and a command that is not the window's", () => {
    for (const request of [
      null,
      "session",
      {},
      { kind: "eval" },
      { kind: "session", session: "a" },
      { kind: "file", owner: "a", file: { path: "a", line: "3" }, document: false },
      { kind: "browser", url: "java\nscript:alert(1)", remember: false },
      { kind: "browser-tab", url: "/etc/passwd" },
      { kind: "settings", place: "Anything" },
      { kind: "command", owner: "a", command: "/rewind" },
    ])
      expect(readRequest(request, known)).toBeNull();
  });

  it("refuses a script that is not whole, or that nobody starts by hand", () => {
    const { command: _, ...without } = script;
    for (const action of [
      null,
      "dev",
      without,
      { ...script, command: "" },
      { ...script, stop_on_settle: "yes" },
      { ...script, preview_url: 3000 },
      { ...script, run_on_settle: true },
      { ...script, run_on_worktree_create: true },
    ])
      expect(readRequest({ kind: "script", owner: "a", action, preview: false }, known)).toBeNull();
    expect(readRequest({ kind: "script", owner: "gone", action: script, preview: false }, known)).toBeNull();
    expect(readRequest({ kind: "script", owner: "a", action: script }, known)).toBeNull();
  });

  it("knows the composer's commands that only the main window runs", () => {
    expect(["/env box", "/stats", "/voice settings", "/quit"].every(isWindowCommand)).toBe(true);
    expect(["/clear", "/envy", "/env a b", "/env", "/move", "/resume", "/login", "stats"].some(isWindowCommand)).toBe(
      false,
    );
  });
});
