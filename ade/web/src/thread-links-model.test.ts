import { expect, test } from "vitest";
import type { ForgeLink } from "./forge-ipc";
import { stacks } from "./thread-links-model";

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
