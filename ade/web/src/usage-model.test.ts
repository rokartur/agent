import { describe, expect, it } from "vitest";
import type { UsageLimitGroup } from "./bindings";
import { accessChoices, formatPercent, formatTokens, limitPools, providerColors } from "./usage-model";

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

describe("limit pools", () => {
  const NOW = 1_800_000_000_000;
  const hours = (count: number) => NOW / 1000 + count * 3600;
  const group = (account: string, used: number, resets_at: number): UsageLimitGroup => ({
    account,
    provider: "codex",
    session: "",
    title: "",
    observed_at: NOW,
    windows: [{ window: "5h", used, resets_at }],
    credits: "",
    reached: false,
  });

  it("gives every account a segment and the pool their mean", () => {
    const [pool] = limitPools([group("b", 60, hours(4)), group("a", 20, hours(1))], NOW);
    const [window] = pool.windows;
    expect(window.used).toBe(40);
    expect(window.segments.map(({ group: { account }, column }) => [account, column])).toEqual([
      ["a", 1],
      ["b", 2],
    ]);
    expect(window.refill).toEqual({ at: hours(1) * 1000, percent: 10 });
  });

  it("leaves a window that reset after its report out of the mean, unless no other is left", () => {
    const old = group("a", 90, hours(-1));
    expect(limitPools([old, group("b", 10, hours(2))], NOW)[0].windows[0]).toMatchObject({ used: 10, outdated: false });
    expect(limitPools([old], NOW)[0].windows[0]).toMatchObject({ used: 90, outdated: true, pace: null, refill: null });
  });

  it("keeps an account without a percent, and gives it no segment", () => {
    const state = { ...group("a", 0, 0), windows: [], reached: true };
    expect(limitPools([state], NOW)).toEqual([{ provider: "codex", accounts: [state], windows: [] }]);
  });
});

describe("figures", () => {
  it("never rounds a share to all or to nothing", () => {
    expect([0.45, 0.0002, 0.9998, 1, 0].map((share) => formatPercent(share, "en-US"))).toEqual([
      "45.0%",
      "<0.1%",
      ">99.9%",
      "100.0%",
      "0.0%",
    ]);
  });

  it("shows tokens in three digits", () => {
    expect([46_440_000, 2_634_000, 131_200, 12].map((count) => formatTokens(count, "en-US"))).toEqual([
      "46.4M",
      "2.63M",
      "131K",
      "12",
    ]);
  });

  it("gives no two providers one color", () => {
    const colors = providerColors(["codex", "openai-codex", "anthropic", "claude", "somebody"]);
    expect(new Set(colors.values()).size).toBe(5);
    expect(colors.get("anthropic")).toBe("#d97757");
  });
});
