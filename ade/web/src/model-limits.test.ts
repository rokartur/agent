import { expect, test } from "vitest";
import type { AccountUsage } from "./bindings";
import {
  accountOf,
  antigravityAllowance,
  limitTone,
  percentLeft,
  sessionAllowance,
  shownSpan,
  spanOf,
} from "./model-limits";

const NOW = 1_000_000;
const account = (provider: string, name: string, next = false): AccountUsage => ({
  provider,
  name,
  next,
  windows: [],
  read_at: null,
  error: null,
  spent: null,
});

test("a window reads the same however its agent names it", () => {
  expect(spanOf("7d Fable", 40, 5)).toEqual({ length: "Week", scope: "fable", used: 40, resetsAt: 5 });
  expect(spanOf("monthly", 140, 0)).toEqual({ length: "Month", scope: "", used: 100, resetsAt: null });
});

test("what is not quite used up has a percent left", () => {
  expect(percentLeft(spanOf("5h", 99.9, null))).toBe(1);
  expect(percentLeft(spanOf("5h", 100, null))).toBe(0);
  expect([0, 19, 20].map(limitTone)).toEqual(["out", "low", "fine"]);
});

test("the line is about the window that ran out, else the shortest one", () => {
  const five = spanOf("5h", 10, NOW + 1);
  const week = spanOf("week", 100, NOW + 5);
  const month = spanOf("month", 100, NOW + 9);
  expect(shownSpan([week, five, month], NOW)).toBe(month);
  expect(shownSpan([spanOf("week", 50, NOW + 5), five], NOW)).toBe(five);
  expect(shownSpan([spanOf("week", 100, NOW - 1), five], NOW)).toBe(five);
  expect(shownSpan([spanOf("week", 100, NOW - 1)], NOW)).toBeUndefined();
});

test("of the accounts that serve a model, the next one counts", () => {
  const usages = [account("anthropic", "work"), account("anthropic", "home", true), account("openai", "own", true)];
  const model = (description: string) => ({ value: "claude-opus-5", name: "Opus 5", description });
  expect(accountOf(usages, model("anthropic · work, home · 200k context"))?.name).toBe("home");
  expect(accountOf(usages, model("anthropic · work · 200k context"))?.name).toBe("work");
  expect(accountOf(usages, model("anthropic"))?.name).toBe("home");
  expect(accountOf(usages, model("mistral"))).toBeUndefined();
});

test("a pool tells only of its Claude subscriptions", () => {
  const usages = [account("usagefleet", "pool", true)];
  const model = (value: string) => ({ value, name: value, description: "usagefleet" });
  expect(accountOf(usages, model("claude-opus-5"))?.name).toBe("pool");
  expect(accountOf(usages, model("gpt-5"))).toBeUndefined();
});

test("a window of one family is only for its models", () => {
  const told = {
    account: "own",
    limits: {
      windows: [
        { window: "5h", used: 10, resets_at: 2 },
        { window: "7d fable", used: 50, resets_at: 2 },
      ],
    },
  } as Parameters<typeof sessionAllowance>[0];
  const lengths = (name: string) =>
    sessionAllowance(told, { value: name, name, description: "" }).spans.map(({ length }) => length);
  expect(lengths("Fable 2")).toEqual(["5h", "Week"]);
  expect(lengths("Opus 5")).toEqual(["5h"]);
});

test("Antigravity has one limit for Gemini and one for the rest", () => {
  const windows = [
    { family: "Gemini", kind: "5h", used: 10, reset: "2026-01-01T00:00:00Z" },
    { family: "Claude and GPT", kind: "weekly", used: 20 },
  ];
  const lengths = (value: string) =>
    antigravityAllowance(windows, { value, name: value, description: "antigravity" }).spans.map(({ length }) => length);
  expect(lengths("gemini-3")).toEqual(["5h"]);
  expect(lengths("claude-opus-5")).toEqual(["Week"]);
});
