import { afterEach, expect, test, vi } from "vitest";

afterEach(() => vi.unstubAllGlobals());

const opened = () => {
  vi.resetModules();
  return import("./forge-order");
};

test("the order picked on one pull request is there for the next one and after a restart", async () => {
  const kept = new Map<string, string>();
  vi.stubGlobal("localStorage", {
    getItem: (key: string) => kept.get(key) ?? null,
    setItem: (key: string, value: string) => kept.set(key, value),
  });
  const before = await opened();
  expect(before.newestFirst()).toBe(true);
  before.turnOrder();
  expect(before.newestFirst()).toBe(false);
  expect((await opened()).newestFirst()).toBe(false);
});
