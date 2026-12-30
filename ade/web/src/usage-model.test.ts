import { describe, expect, it } from "vitest";
import { accessChoices } from "./usage-model";

describe("usage access", () => {
  const agent = (name: "claude" | "codex", state: "unanswered" | "allowed" | "denied") => ({
    agent: name,
    label: name,
    reads: "Session history.",
    state,
    answered_at: null,
  });

  it("turns the switches into answers: Allow keeps the ones left on, Don't allow refuses all", () => {
    const listed = [agent("claude", "unanswered"), agent("codex", "unanswered")];
    expect(accessChoices(listed, new Set(), true)).toEqual([
      { agent: "claude", allowed: true },
      { agent: "codex", allowed: true },
    ]);
    expect(accessChoices(listed, new Set(["codex" as const]), true)).toEqual([
      { agent: "claude", allowed: true },
      { agent: "codex", allowed: false },
    ]);
    expect(accessChoices(listed, new Set(), false)).toEqual([
      { agent: "claude", allowed: false },
      { agent: "codex", allowed: false },
    ]);
  });
});
