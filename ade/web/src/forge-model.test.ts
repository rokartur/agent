import { describe, expect, test } from "vitest";
import type { ForgeGitStatus, ForgeRow, ForgeWatchState } from "./forge-ipc";
import {
  WATCHING,
  artifactDocument,
  checksSummary,
  dragSelection,
  filterRows,
  forgeOpensInApp,
  gitOffers,
  groupRows,
  isWeb,
  lineComments,
  parseItemUrl,
  sortRows,
  restoreView,
  viewOf,
  watchKey,
  watchNote,
} from "./forge-model";

const row = (number: number, more: Partial<ForgeRow> = {}): ForgeRow => ({
  number,
  title: `PR ${number}`,
  author: "ann",
  group: "Waiting for review",
  checks: "Passed",
  review: "No review",
  ready: true,
  additions: 1,
  deletions: 0,
  stack: [number],
  base: "main",
  labels: [],
  assignees: [],
  state: "OPEN",
  url: `https://github.com/me/api/pull/${number}`,
  updated: `2026-01-0${number}T00:00:00Z`,
  head: `b${number}`,
  draft: false,
  ...more,
});

const status = (more: Partial<ForgeGitStatus> = {}): ForgeGitStatus => ({
  repo: true,
  branch: "topic",
  detached: false,
  head: "abc",
  default_branch: "main",
  on_default: false,
  remote: "git@github.com:me/api.git",
  provider: "github",
  upstream: "origin/topic",
  ahead: 0,
  behind: 0,
  files: [],
  template: false,
  pushing: false,
  warning: "",
  ...more,
});

describe("the list", () => {
  const rows = [
    row(1, { author: "bob", labels: ["bug"] }),
    row(2, { group: "Approved", title: "Fix crash" }),
    row(3, { group: "Draft", draft: true }),
  ];

  test("filters by text over number, title and author, and by group, author and label", () => {
    expect(filterRows(rows, { text: "#2" }).map((each) => each.number)).toEqual([2]);
    expect(filterRows(rows, { text: " CRASH " }).map((each) => each.number)).toEqual([2]);
    expect(filterRows(rows, { text: "bob" }).map((each) => each.number)).toEqual([1]);
    expect(filterRows(rows, { group: "Draft" }).map((each) => each.number)).toEqual([3]);
    expect(filterRows(rows, { author: "ann", label: "" }).map((each) => each.number)).toEqual([2, 3]);
    expect(filterRows(rows, { label: "bug" }).map((each) => each.number)).toEqual([1]);
    expect(filterRows(rows, {})).toHaveLength(3);
  });

  test("groups by review status in T3's order, by author, or not at all", () => {
    expect(groupRows(rows, "review").map((group) => [group.name, group.rows.length])).toEqual([
      ["Waiting for review", 1],
      ["Approved", 1],
      ["Draft", 1],
    ]);
    expect(groupRows(rows, "author").map((group) => group.name)).toEqual(["ann", "bob"]);
    expect(groupRows(rows, "none")).toEqual([{ name: "", rows }]);
    expect(groupRows([row(4, { group: "" })], "review")).toEqual([{ name: "", rows: [row(4, { group: "" })] }]);
  });

  test("sorts by last change, number or title without changing the list it was given", () => {
    expect(sortRows(rows, "updated").map((each) => each.number)).toEqual([3, 2, 1]);
    expect(sortRows(rows, "number").map((each) => each.number)).toEqual([3, 2, 1]);
    expect(sortRows(rows, "title").map((each) => each.title)).toEqual(["Fix crash", "PR 1", "PR 3"]);
    expect(rows.map((each) => each.number)).toEqual([1, 2, 3]);
  });

  test("a Shift-drag picks the rows between where it began and where it is, in list order", () => {
    const order = [5, 3, 9, 1];
    expect(dragSelection(order, 3, 1)).toEqual([3, 9, 1]);
    expect(dragSelection(order, 1, 5)).toEqual([5, 3, 9, 1]);
    expect(dragSelection(order, 9, 9)).toEqual([9]);
    expect(dragSelection(order, 7, 9)).toEqual([]);
  });

  test("a saved review status and grouping survive together, including legacy grouping-only views", () => {
    const view = viewOf("Mine", "pull_requests", { group: "Approved", author: "ann", label: "ui" }, "author", "number");
    const rows = [row(1, { labels: ["ui"] })];
    expect(restoreView(view, rows)).toMatchObject({
      group: "Approved",
      grouping: "author",
      author: "ann",
      label: "ui",
      sort: "number",
      dropped: [],
    });
    expect(restoreView({ ...view, group: "none", grouping: "" }, rows)).toMatchObject({
      group: "",
      grouping: "none",
      dropped: [],
    });
  });
  test("issues are filtered by who they are assigned to, and a saved view keeps that", () => {
    const issues = [row(1, { assignees: ["bob", "cid"] }), row(2)];
    expect(filterRows(issues, { assignee: "cid" }).map((each) => each.number)).toEqual([1]);
    const view = viewOf("Bob's", "issues", { state: "all", assignee: "bob" }, "review", "updated");
    expect(view).toMatchObject({ state: "all", assignee: "bob" });
    expect(restoreView(view, issues)).toMatchObject({ assignee: "bob", dropped: [] });
    expect(restoreView(view, [row(2)])).toMatchObject({ assignee: "", dropped: ["assignee"] });
    const { assignee: _, ...older } = view;
    expect(restoreView(older, issues)).toMatchObject({ assignee: "", dropped: [] });
    expect(viewOf("Mine", "pull_requests", { assignee: "bob" }, "review", "updated").assignee).toBe("");
  });

  test("unknown filter values are reported without discarding other criteria", () => {
    const view = viewOf("Mine", "issues", { author: "ann", label: "old" }, "review", "title");
    expect(restoreView({ ...view, group: "obsolete" }, [row(1)])).toMatchObject({
      author: "ann",
      label: "",
      group: "",
      sort: "title",
      dropped: ["label", "review status"],
    });
  });

  test("a saved view keeps the filters under its name", () => {
    const view = viewOf(
      "Mine",
      "pull_requests",
      { text: "crash", group: "Approved", author: "ann" },
      "review",
      "updated",
    );
    expect(view).toEqual({
      name: "Mine",
      kind: "pull_requests",
      state: "open",
      search: "crash",
      author: "ann",
      assignee: "",
      label: "",
      group: "Approved",
      grouping: "review",
      sort: "updated",
    });
  });
});

describe("links", () => {
  test("a click opens a pull request in the app only when the setting is on and no Cmd or Ctrl is held", () => {
    const key = (more: object) => ({ metaKey: false, ctrlKey: false, ...more });
    expect(forgeOpensInApp(key({}), { pr_links_open_in_app: true })).toBe(true);
    expect(forgeOpensInApp(key({ metaKey: true }), { pr_links_open_in_app: true })).toBe(false);
    expect(forgeOpensInApp(key({ ctrlKey: true }), { pr_links_open_in_app: true })).toBe(false);
    expect(forgeOpensInApp(key({}), { pr_links_open_in_app: false })).toBe(false);
  });

  test("only web links open", () => {
    expect(isWeb("https://github.com/me/api")).toBe(true);
    expect(isWeb("file:///Applications/Calculator.app")).toBe(false);
    expect(isWeb("javascript:alert(1)")).toBe(false);
  });

  test("a pasted URL names its pull request or issue", () => {
    expect(parseItemUrl("https://github.com/me/api/pull/7/files")).toEqual({ kind: "pull_requests", number: 7 });
    expect(parseItemUrl("https://gitlab.com/group/sub/api/-/merge_requests/12")).toEqual({
      kind: "pull_requests",
      number: 12,
    });
    expect(parseItemUrl("https://github.com/me/api/issues/3")).toEqual({ kind: "issues", number: 3 });
    expect(parseItemUrl("https://bitbucket.org/team/api/pull-requests/8")).toEqual({
      kind: "pull_requests",
      number: 8,
    });
    expect(parseItemUrl("https://dev.azure.com/org/project/_workitems/edit/9")).toEqual({ kind: "issues", number: 9 });
    expect(parseItemUrl("#41")).toEqual({ kind: "pull_requests", number: 41 });
    expect(parseItemUrl("https://example.com/")).toBeNull();
  });
});

describe("a pull request", () => {
  test("the checks button counts each outcome", () => {
    const checks = ["passed", "failed", "running", "passed"].map((outcome, at) => ({
      name: `c${at}`,
      outcome,
      url: "",
      actions: false,
    }));
    expect(checksSummary(checks)).toBe("Checks: 2 passed, 1 failed, 1 running");
  });

  test("drafted diff comments become line comments on their last line and side", () => {
    const draft = {
      id: "a",
      path: "src/a.rs",
      side: "old" as const,
      startSide: "old" as const,
      lines: { start: 2, end: 4 },
      excerpt: "",
      text: " Why? ",
      createdAt: 0,
      author: { name: "You" },
    };
    expect(
      lineComments([draft, { ...draft, id: "guide-0" }, { ...draft, id: "b", side: "new" as const, text: " " }]),
    ).toEqual([{ path: "src/a.rs", line: 4, start_line: 2, side: "old", body: "Why?" }]);
    // One line has no range, and neither has a range that starts on the other side.
    const plain = [
      { ...draft, lines: { start: 4, end: 4 } },
      { ...draft, startSide: "new" as const },
    ];
    for (const comment of lineComments(plain)) expect(comment).not.toHaveProperty("start_line");
  });

  test("an HTML artifact previews in a sandbox that reaches no network, and its source is escaped", () => {
    const html = '<script>fetch("https://evil.example")</script>';
    const preview = artifactDocument(html, true);
    expect(preview).toContain('sandbox="allow-scripts"');
    expect(preview).toContain("default-src 'none'");
    expect(preview).not.toContain("allow-same-origin");
    expect(preview).not.toContain("<script>");
    expect(artifactDocument(html, false)).toContain("&lt;script>");
  });
});

describe("Git actions", () => {
  test("a folder outside Git offers only Initialize Git", () => {
    expect(gitOffers(status({ repo: false }), 0)).toEqual({
      primary: "Initialize Git",
      actions: ["init"],
      blocked: "",
    });
  });

  test("changes offer Commit, Commit & push and Create PR; a clean branch ahead offers Push", () => {
    const changed = status({ files: [{ path: "a", status: " M" }] });
    expect(gitOffers(changed, 1)).toEqual({
      primary: "Commit",
      actions: ["commit", "commit_push", "create_pr", "pull"],
      blocked: "",
    });
    expect(gitOffers(status({ ahead: 2 }), 0).primary).toBe("Push");
    expect(gitOffers(status({ upstream: "" }), 0).primary).toBe("Push");
    expect(gitOffers(status(), 0).primary).toBe("Create PR");
    expect(gitOffers(status({ pushing: true, ahead: 1 }), 0)).toEqual({
      primary: "Cancel",
      actions: ["cancel"],
      blocked: "",
    });
  });

  test("a repository with no remote offers Publish repository", () => {
    const local = status({ remote: "", upstream: "" });
    expect(gitOffers(local, 0)).toEqual({ primary: "Publish repository...", actions: ["publish"], blocked: "" });
    expect(gitOffers({ ...local, files: [{ path: "a", status: "??" }] }, 1).actions).toEqual(["commit", "publish"]);
  });

  test("a detached HEAD blocks push and pull request until a branch exists", () => {
    const detached = status({ branch: "", detached: true, upstream: "", files: [{ path: "a", status: " M" }] });
    const offers = gitOffers(detached, 1);
    expect(offers.actions).toEqual(["commit", "commit_branch", "create_branch"]);
    expect(offers.blocked).toBe("HEAD is detached: create a branch to push or open a pull request.");
  });

  test("the default branch does not offer a pull request from itself", () => {
    const main = status({
      branch: "main",
      on_default: true,
      upstream: "origin/main",
      files: [{ path: "a", status: " M" }],
    });
    expect(gitOffers(main, 1).actions).toEqual(["commit", "commit_push", "commit_branch", "pull"]);
  });
});

describe("watch note", () => {
  const running = (status: string): ForgeWatchState => ({ session: "a", number: 7, watching: true, status });

  test("a watch that only began adds nothing to the row, which already says Watching", () => {
    expect(watchNote(running(WATCHING), undefined)).toBe("");
    expect(WATCHING).toBe("Watching.");
  });

  test("a watch that runs says what it last did or why it waits, as Rust worded it", () => {
    expect(watchNote(running("A check failed: test."), undefined)).toBe("A check failed: test.");
    expect(watchNote(running("Waiting for the session to finish its turn."), undefined)).toBe(
      "Waiting for the session to finish its turn.",
    );
    expect(watchNote(running("Could not read the pull request: gh pr view failed: 401"), "")).toBe(
      "Could not read the pull request: gh pr view failed: 401",
    );
  });

  test("a watch that is off says why it ended, and nothing when it never ran", () => {
    expect(watchNote(undefined, "The pull request merged.")).toBe("The watch ended: The pull request merged.");
    expect(watchNote({ ...running("x"), watching: false }, "The session was archived.")).toBe(
      "The watch ended: The session was archived.",
    );
    expect(watchNote(undefined, undefined)).toBe("");
    expect(watchNote(undefined, "")).toBe("");
  });

  test("what a watch said when it ended is not shown over one that runs again", () => {
    expect(watchNote(running("It has a new comment."), "The pull request merged.")).toBe("It has a new comment.");
    expect(watchNote(running(WATCHING), "The pull request merged.")).toBe("");
  });

  test("a watch is told apart by its session and its pull request", () => {
    expect(watchKey("a", 7)).toBe("a#7");
    expect(watchKey("a", 7)).not.toBe(watchKey("a", 77));
    expect(watchKey("a1", 7)).not.toBe(watchKey("a", 17));
  });
});
