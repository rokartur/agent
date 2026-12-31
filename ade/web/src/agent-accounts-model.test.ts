import { expect, test } from "vitest";
import {
  accountGroups,
  accountsTone,
  draftProblems,
  filled,
  freeName,
  isAdded,
  startAt,
  type Choice,
} from "./agent-accounts-model";
import type { AccountUsage_Serialize as AccountUsage, DeviceAccount } from "./bindings";

const account = (provider: string, name: string, key = false): DeviceAccount => ({
  provider,
  name,
  key,
  pool: false,
  server: "",
});
const usage = (provider: string, name: string, error: string | null = null): AccountUsage => ({
  provider,
  name,
  next: false,
  windows: [],
  read_at: null,
  error,
  spent: null,
});

test("a provider is one group, its subscriptions first, and providers with only a key come last", () => {
  const accounts = [
    account("groq", "groq", true),
    account("anthropic", "api", true),
    account("anthropic", "work"),
    account("xai-grok", "grok"),
  ];
  expect(accountGroups(accounts).map(({ provider, rows }) => [provider, ...rows.map((row) => row.name)])).toEqual([
    ["anthropic", "work", "api"],
    ["xai-grok", "grok"],
    ["groq", "groq"],
  ]);
});

test("a suggested name is never one the provider already has", () => {
  const accounts = [account("anthropic", "claude"), account("anthropic", "claude 2"), account("groq", "claude 3")];
  expect(freeName(accounts, "anthropic", "claude")).toBe("claude 3");
  expect(freeName(accounts, "groq")).toBe("groq");
});

test("the dot is green only when each account was read, and warns when one failed", () => {
  const rows = [account("anthropic", "work"), account("anthropic", "home")];
  const work = usage("anthropic", "work");
  expect(accountsTone(rows, undefined, false)).toBe("neutral");
  expect(accountsTone(rows, [work, usage("openai", "home")], false)).toBe("neutral");
  expect(accountsTone(rows, [work, usage("anthropic", "home")], false)).toBe("success");
  expect(accountsTone(rows, [work, usage("anthropic", "home", "401")], false)).toBe("warning");
  expect(accountsTone(rows, [work, usage("anthropic", "home")], true)).toBe("warning");
});

test("Add account opens the provider's own sign-in, pool or key form", () => {
  const pool = { plugin: "usagefleet", name: "UsageFleet", url: "" };
  expect(startAt("anthropic", [], ["anthropic"])).toEqual({ choice: { kind: "subscription", provider: "anthropic" } });
  expect(startAt("usagefleet", [pool], [])).toEqual({ choice: { kind: "pool", login: pool } });
  expect(startAt("usagefleet", [pool, { ...pool, plugin: "other" }], [])).toBeUndefined();
  expect(startAt("groq", [], ["groq"])).toEqual({ choice: { kind: "key" }, draft: { provider: "groq" } });
  expect(startAt("my-server", [], ["groq"])).toBeUndefined();
});

test("a provider counts as added once an account of the tile's own kind is saved", () => {
  const accounts = [account("anthropic", "api", true)];
  expect(isAdded(accounts, { kind: "subscription", provider: "anthropic" })).toBe(false);
  expect(isAdded(accounts, { kind: "key" })).toBe(true);
});

test("a form is stopped by a taken name and by what its kind needs, not when it renews that account", () => {
  const accounts = [account("groq", "work", true)];
  const key: Choice = { kind: "key" };
  const form = filled(key, { provider: "groq", name: " work ", secret: "sk" }, accounts);
  expect(Object.keys(draftProblems(key, form, accounts))).toEqual(["name"]);
  expect(draftProblems(key, form, accounts, "work")).toEqual({});
  expect(filled(key, { provider: "groq" }, accounts).name).toBe("groq");
  const command: Choice = { kind: "command" };
  expect(Object.keys(draftProblems(command, filled(command, {}, accounts), accounts))).toEqual(["name", "program"]);
});
