import { expect, test } from "vitest";
import type { ForgeLink } from "./forge-ipc";
import { sortStacks, stacks } from "./thread-links-model";

test("pull requests stand on the one whose branch they go into, open stacks first", () => {
  const link = (number: number, branch: string, base: string, state = "OPEN") => ({
    kind: "pr",
    number,
    state,
    pull: { branch, base } as ForgeLink["pull"],
  });
  const links = [
    link(1, "old", "main", "MERGED"),
    link(9, "top", "middle"),
    link(4, "main", "main"),
    link(7, "bottom", "main"),
    link(8, "middle", "bottom"),
    link(5, "a", "b"),
    link(6, "b", "a"),
    { ...link(2, "issue", "main"), kind: "issue" },
  ];
  expect(stacks(links).map((stack) => stack.map(({ number }) => number))).toEqual([[7, 8, 9], [4], [5], [6], [1]]);
});

test("stacks are sorted whole, by what can be done with them now", () => {
  const link = (number: number, pull: object, state = "OPEN") =>
    ({ kind: "pr", number, state, pull: { checks: [], ...pull } }) as unknown as ForgeLink;
  const waits = link(1, {});
  const fails = link(2, { checks: [{ outcome: "failed" }] });
  const ready = link(3, { mergeable: true });
  const merged = link(9, { mergeable: true }, "MERGED");
  const all = [[waits], [fails, ready], [merged]];
  const order = (by: Parameters<typeof sortStacks>[1]) => sortStacks(all, by).map(([first]) => first!.number);
  expect(order("added")).toEqual([1, 2, 9]);
  expect(order("ready")).toEqual([2, 1, 9]);
  expect(order("blocked")).toEqual([2, 1, 9]);
  expect(order("number")).toEqual([9, 2, 1]);
});
