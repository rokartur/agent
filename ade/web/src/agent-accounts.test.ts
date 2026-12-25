import { describe, expect, test } from "vitest";
import { peakUsed, switchPercent, usageNote } from "./agent-account-limits";
import { accountGroups, accountProvider, freeName } from "./agent-accounts";
import type { AccountUsage_Serialize as AccountUsage, CliSessionLimits, DeviceAccount } from "./bindings";

const account = (provider: string, name: string): DeviceAccount => ({
  provider,
  name,
  server: "",
  pool: false,
  key: true,
});

describe("Agent's accounts", () => {
  test("a provider's accounts stay together, in the order Agent tries them", () => {
    const rows = [account("openai", "work"), account("anthropic", "max"), account("openai", "home")];
    expect(accountGroups(rows).map(({ provider, rows }) => [provider, rows.map((row) => row.name)])).toEqual([
      ["openai", ["work", "home"]],
      ["anthropic", ["max"]],
    ]);
  });

  test("a provider's API keys come after its subscriptions", () => {
    const rows = [account("anthropic", "key"), { ...account("anthropic", "max"), key: false }];
    expect(accountGroups(rows)[0]!.rows.map((row) => row.name)).toEqual(["max", "key"]);
  });

  test("an account is left at its own percent, else at the shared one, and never while switching is off", () => {
    const limits = (switch_at_percent: string) =>
      ({ switch_at_percent, switch_at: { anthropic: { max: 60 } } }) as unknown as CliSessionLimits;
    expect(switchPercent(limits("90"), "anthropic", "max")).toEqual({ percent: 60, own: true });
    expect(switchPercent(limits("90"), "anthropic", "team")).toEqual({ percent: 90, own: false });
    expect(switchPercent(limits("0"), "anthropic", "max")).toEqual({ percent: 0, own: false });
  });

  test("an account says when its limits were read, why they were not, or what its key spent", () => {
    const now = 3_600_000;
    const usage = (known: Partial<AccountUsage>): AccountUsage => ({
      provider: "anthropic",
      name: "max",
      next: false,
      windows: [],
      read_at: null,
      error: null,
      spent: null,
      ...known,
    });
    const note = (known: Partial<AccountUsage>, key = false) =>
      usageNote(usage(known), key, now, (text, values) =>
        Object.entries(values ?? {}).reduce((said, [name, value]) => said.replace(`{${name}}`, String(value)), text),
      );
    const windows = [
      { window: "5h", used: 42, resets_at: null },
      { window: "week", used: 61, resets_at: null },
    ];
    expect(peakUsed(usage({ windows }))).toBe(61);
    expect(note({ windows, read_at: 0 })).toBe("read 1 h ago");
    expect(note({ windows, read_at: 0, error: "Usage request failed (429)." })).toBe(
      "read 1 h ago · Usage request failed (429).",
    );
    expect(note({})).toBe("No limits reported");
    expect(note({ spent: 12.4 }, true)).toBe("$12.40 in 30 days");
    expect(note({}, true)).toBe("No spending recorded");
  });

  test("a second key of a provider gets a name of its own", () => {
    expect(freeName([], "openai")).toBe("openai");
    expect(freeName([account("openai", "openai"), account("groq", "openai 2")], "openai")).toBe("openai 2");
    expect(freeName([account("openai", "openai"), account("openai", "openai 2")], "openai")).toBe("openai 3");
  });

  test("a provider without a brand name shows its id", () => {
    expect(accountProvider("openai")).toBe("OpenAI");
    expect(accountProvider("my-proxy")).toBe("my-proxy");
  });
});
