import type { DiffComment } from "@rokartur/ui/diff-review";
import { describe, expect, test } from "vitest";
import type { ReviewSnapshot } from "./review-ipc";
import {
  buildEvalBuilderRequest,
  defaultScopeForMode,
  findDiffMatches,
  isTestFile,
  needsCommitConfirmation,
  parseGitPatch,
  parseGitPatchWithHunks,
  relocateComments,
  scopeKey,
  summarizeFiles,
} from "./review-model";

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

describe("scope isolation (/changes vs /git) and comment relocation", () => {
  test("scopeKey keeps /changes and /git scopes and checkouts distinct", () => {
    expect(defaultScopeForMode("changes")).toEqual({ kind: "turn", turn_index: null });
    expect(defaultScopeForMode("git")).toEqual({ kind: "uncommitted" });

    const keys = new Set([
      scopeKey("changes", { kind: "turn", turn_index: 0 }, "/repo"),
      scopeKey("changes", { kind: "turn", turn_index: 1 }, "/repo"),
      scopeKey("changes", { kind: "session" }, "/repo"),
      scopeKey("git", { kind: "unstaged" }, "/repo"),
      scopeKey("git", { kind: "staged" }, "/repo"),
      scopeKey("git", { kind: "branch", against: "main" }, "/repo"),
      scopeKey("git", { kind: "branch", against: "main" }, "/repo/wt2"),
      scopeKey("git", { kind: "commit", sha: "abc1234" }, "/repo"),
    ]);
    expect(keys.size).toBe(8);
  });

  test("relocateComments follows shifted line numbers after a diff refresh", () => {
    const refreshed = parseGitPatch(
      [
        "diff --git a/src/a.ts b/src/a.ts",
        "--- a/src/a.ts",
        "+++ b/src/a.ts",
        "@@ -1,6 +1,8 @@",
        "+// header 1",
        "+// header 2",
        " const x = 1;",
        "-const y = 2;",
        "+const y = 42;",
        " export { x, y };",
        "",
      ].join("\n"),
    );
    const comment: DiffComment = {
      id: "c1",
      path: "src/a.ts",
      side: "new",
      startSide: "new",
      lines: { start: 2, end: 2 },
      excerpt: "const y = 42;",
      text: "Check magic number",
      createdAt: 1,
      author: { name: "You" },
    };
    const relocated = relocateComments([comment], refreshed);
    expect(relocated[0]!.lines).toEqual({ start: 4, end: 4 });
  });
});

describe("commit confirmation, file filtering, search, and /eval-builder callback", () => {
  const baseSnapshot: ReviewSnapshot = {
    mode: "git",
    scope: { kind: "uncommitted" },
    repo_root: "/repo",
    checkout_path: "/repo",
    branch: "feature/review",
    detached: false,
    protected_branch: false,
    unborn_head: false,
    start_from: "main",
    base_ref: "main",
    refs: ["main"],
    patch: SQL_PATCH,
    truncated: false,
    omitted: 0,
    files: [
      {
        path: "query.sql",
        old_path: null,
        index_status: "M",
        worktree_status: " ",
        staged: true,
        unstaged: false,
        untracked: false,
        conflicted: false,
        binary: false,
        staged_additions: 1,
        staged_deletions: 1,
        unstaged_additions: 0,
        unstaged_deletions: 0,
      },
      {
        path: "new.txt",
        old_path: null,
        index_status: "?",
        worktree_status: "?",
        staged: false,
        unstaged: false,
        untracked: true,
        conflicted: false,
        binary: false,
        staged_additions: 0,
        staged_deletions: 0,
        unstaged_additions: 3,
        unstaged_deletions: 0,
      },
    ],
    conflicts: [],
    agent_lines: {},
    authored_files: [],
    turns: [],
    selected_turn: null,
    commits: [],
  };

  test("commit confirmation triggers for protected branch, detached HEAD, and commit-all with untracked files", () => {
    expect(needsCommitConfirmation(baseSnapshot, { kind: "staged" })).toBeNull();
    expect(needsCommitConfirmation(baseSnapshot, { kind: "all" })?.reason).toBe("commit_all_with_untracked");
    expect(
      needsCommitConfirmation({ ...baseSnapshot, branch: "main", protected_branch: true }, { kind: "staged" })?.reason,
    ).toBe("protected_branch");
    expect(needsCommitConfirmation({ ...baseSnapshot, detached: true, branch: "" }, { kind: "staged" })?.reason).toBe(
      "detached_head",
    );
  });

  test("summarizeFiles, isTestFile, and findDiffMatches work on edge cases", () => {
    expect(summarizeFiles(baseSnapshot.files)).toEqual({
      staged: 1,
      unstaged: 0,
      untracked: 1,
      conflicted: 0,
      total: 2,
    });
    expect(isTestFile("src/review-model.test.ts")).toBe(true);
    expect(isTestFile("e2e/review-git.e2e.ts")).toBe(true);
    expect(isTestFile("pkg/store_test.go")).toBe(true);
    expect(isTestFile("src/review-model.ts")).toBe(false);

    const repeated = findDiffMatches(parseGitPatch(SQL_PATCH.replace("new comment", "new comment COMMENT")), "comment");
    expect(repeated.filter((m) => m.side === "new").map((m) => m.offset)).toEqual([7, 15]);
    const matches = findDiffMatches(parseGitPatch(SQL_PATCH), "COMMENT");
    expect(matches).toHaveLength(2);
    expect(matches.map((m) => [m.filePath, m.side])).toEqual([
      ["query.sql", "old"],
      ["query.sql", "new"],
    ]);
  });

  test("buildEvalBuilderRequest produces structured payloads for code-review and reviewer modes", () => {
    const codeReview = buildEvalBuilderRequest({
      mode: "code-review",
      sessionId: "s-1",
      cwd: "/repo",
      snapshot: baseSnapshot,
      changedPaths: ["query.sql"],
      commentCount: 2,
    });
    expect(codeReview).toMatchObject({
      mode: "code-review",
      command: "/eval-builder focus on main",
      sessionId: "s-1",
      branch: "feature/review",
      changedPaths: ["query.sql"],
      commentCount: 2,
    });

    const reviewer = buildEvalBuilderRequest({
      mode: "reviewer",
      sessionId: "s-1",
      cwd: "/repo",
      snapshot: baseSnapshot,
      changedPaths: ["query.sql"],
      commentCount: 0,
    });
    expect(reviewer.command).toBe("/eval-builder reviewer");
    expect(reviewer.args).toBe("reviewer");
  });
});
