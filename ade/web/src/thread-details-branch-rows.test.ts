import { expect, it } from "vitest";
import { branchRows, newBranch } from "./thread-details-branch-rows";
import type { ExistingWorktree, RefChoice } from "./worktrees";

const ref = (name: string, kind: RefChoice["kind"] = "local", current = false): RefChoice => ({ name, kind, current });
const refs = [
  ref("other"),
  ref("main", "local", true),
  ref("feature"),
  ref("busy"),
  ref("origin/main", "remote"),
  ref("origin/theirs/fix", "remote"),
  ref("origin/HEAD", "remote"),
  ref("v1", "tag"),
];
const existing = [
  { path: "/wt/busy", branch: "busy" },
  { path: "/wt/feature", branch: "feature" },
] as ExistingWorktree[];

it("puts the thread's branch first and names where the others are", () => {
  expect(branchRows(refs, existing, { branch: "feature", cwd: "/wt/feature" }, "main", "")).toEqual([
    { name: "feature", target: "feature", badge: "current", disabled: false },
    { name: "other", target: "other", badge: undefined, disabled: false },
    { name: "main", target: "main", badge: "worktree", disabled: true },
    { name: "busy", target: "busy", badge: "worktree", disabled: true },
    { name: "origin/theirs/fix", target: "theirs/fix", badge: "remote", disabled: false },
  ]);
});

it("marks the default branch in the main checkout and filters by name", () => {
  const rows = branchRows(refs, existing, { branch: "other", cwd: "/repo" }, "main", "MAI");
  expect(rows.map((row) => row.name)).toEqual(["main"]);
  const free = [ref("work", "local", true), ref("main")];
  expect(branchRows(free, [], { branch: "work", cwd: "/repo" }, "main", "").map((row) => row.badge)).toEqual([
    "current",
    "default",
  ]);
});

it("offers a new branch only for a name nobody has", () => {
  expect(newBranch(refs, " fresh ")).toBe("fresh");
  expect(newBranch(refs, "main")).toBeUndefined();
  expect(newBranch(refs, "theirs/fix")).toBeUndefined();
  expect(newBranch(refs, "  ")).toBeUndefined();
});
