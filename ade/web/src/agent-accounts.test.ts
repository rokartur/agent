import { describe, expect, test } from "vitest";
import { accountGroups, accountProvider, freeName, usedFirst } from "./agent-accounts";
import type { DeviceAccount } from "./bindings";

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

  test("a provider's default account is used first, and its first one without a default", () => {
    const rows = [account("openai", "work"), account("openai", "home")];
    expect(usedFirst(rows, "home").name).toBe("home");
    expect(usedFirst(rows, undefined).name).toBe("work");
    // A removed account can stay the default in the settings file.
    expect(usedFirst(rows, "gone").name).toBe("work");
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
