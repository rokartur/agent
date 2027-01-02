import { describe, expect, test } from "vitest";
import { chosenScope, modeOf, parseGitPatch, parseGitPatchWithHunks, sameScope, snapshotNotes } from "./review-model";

const SQL_PATCH = [
  "diff --git a/query.sql b/query.sql",
  "index 1111111..2222222 100644",
  "--- a/query.sql",
  "+++ b/query.sql",
  "@@ -1,2 +1,2 @@",
  " select 1;",
  "--- old comment",
  "+-- new comment",
  "diff --git a/second.txt b/second.txt",
  "--- a/second.txt",
  "+++ b/second.txt",
  "@@ -1 +1 @@",
  "-alpha",
  "+beta",
  "\\ No newline at end of file",
  "",
].join("\n");

test("a new diff opens on the scope chosen last, else on the changes of the branch", () => {
  expect(chosenScope(null)).toEqual({ kind: "branch", against: null });
  expect(chosenScope("commit")).toEqual({ kind: "branch", against: null });
  expect(chosenScope("turn")).toEqual({ kind: "turn", turn_index: null });
  expect(chosenScope("staged")).toEqual({ kind: "staged" });
});

describe("parseGitPatch and parseGitPatchWithHunks", () => {
  test("SQL comments resembling patch headers stay inside their file", () => {
    const files = parseGitPatch(SQL_PATCH);
    expect(files.map((f) => f.path)).toEqual(["query.sql", "second.txt"]);
    expect(files[0]!.patch).toContain("--- old comment\n+-- new comment");

    const withHunks = parseGitPatchWithHunks(SQL_PATCH);
    expect(withHunks).toHaveLength(2);
    expect(withHunks[0]!.hunks).toHaveLength(1);
    expect(withHunks[0]!.hunks[0]!.hunkPatch).toContain("--- a/query.sql\n+++ b/query.sql\n");
    expect(withHunks[1]!.hunks[0]!.hunkPatch).toContain("\\ No newline at end of file");
  });

  test("splits multiple hunks into independent git-applicable patches", () => {
    const patch = [
      "diff --git a/app.ts b/app.ts",
      "--- a/app.ts",
      "+++ b/app.ts",
      "@@ -1,3 +1,3 @@",
      " a",
      "-b",
      "+B",
      " c",
      "@@ -20,3 +20,3 @@",
      " x",
      "-y",
      "+Y",
      " z",
      "",
    ].join("\n");
    const parsed = parseGitPatchWithHunks(patch);
    expect(parsed[0]!.hunks).toHaveLength(2);
    expect(parsed[0]!.hunks[0]!.hunkPatch).toContain("+B");
    expect(parsed[0]!.hunks[0]!.hunkPatch).not.toContain("+Y");
    expect(parsed[0]!.hunks[1]!.hunkPatch).toContain("+Y");
    expect(parsed[0]!.hunks[1]!.hunkPatch).not.toContain("+B");
  });
});

test("a scope is read from the agent or from Git, and its base or turn tells it from another", () => {
  expect(modeOf({ kind: "turn", turn_index: 1 })).toBe("changes");
  expect(modeOf({ kind: "branch", against: null })).toBe("git");
  expect(sameScope({ kind: "branch", against: "main" }, { kind: "branch", against: null })).toBe(false);
  expect(sameScope({ kind: "turn", turn_index: 0 }, { kind: "turn", turn_index: 0 })).toBe(true);
});

test("what the diff leaves out is told", () => {
  expect(snapshotNotes({ detached: false, conflicts: ["a"], truncated: false, omitted: 2 })).toBe(
    "1 file conflicted. 2 untracked files left out.",
  );
  expect(snapshotNotes({ detached: false, conflicts: [], truncated: false, omitted: 0 })).toBe("");
});
