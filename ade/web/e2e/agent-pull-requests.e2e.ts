// FORGE-13 and CHAT-42: what an agent does with pull requests through Agent's own MCP server, against a fake gh and a
// bare repository to push to. The bridge the agent is given is the app itself, started as the agent would start it.
import { execFileSync, spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { delimiter, join } from "node:path";
import { ANSWERS, EXE, PR, record, repository, session, SOON, trust, URL } from "./agent-bridge";
import { expect, invoke, readIndex, seedIndex, seedSession, test } from "./app";
import { choose } from "./forge-page";
import { chat, openSource, replies, submit } from "./serve-command-fixture";
import { test as serveTest } from "./serve-fixture";

const TITLE = "Run this repository's push hooks?";

const OPEN = { title: "Add API", body: "Why" };

test("CHAT-42 FORGE-13: an agent's push waits on a card that names the hooks, and pushes only after Allow", async ({
  launch,
}) => {
  const { app, page, start, request, call, calls, pushed, ran } = await session(launch, "default");
  const card = page.getByRole("group", { name: TITLE });
  try {
    const { tools } = (await request("tools/list", {})) as { tools: { name: string }[] };
    expect(tools.map(({ name }) => name)).toEqual(
      expect.arrayContaining(["pull_request_create", "pull_request_read", "pull_request_merge", "ci_logs", "ci_rerun"]),
    );

    const declined = call("pull_request_create", OPEN);
    const details = card.locator("[data-approval-detail='push-hooks']");
    await expect(details.locator("dt")).toHaveText(["Branch", "Hook file", "Configured hook"], SOON);
    await expect(details.locator("dd")).toHaveText(["topic", ".git/hooks/pre-push", /^audit\s*true$/]);
    await expect(card.getByRole("button", { name: /always/i })).toHaveCount(0);
    expect(calls()).not.toContain("pr create");
    await card.getByRole("button", { name: "Deny", exact: true }).click();
    const refusal = await declined;
    expect(refusal.isError).toBe(true);
    expect(refusal.content[0]!.text).toMatch(/declined/i);
    await expect(card).toHaveCount(0);
    expect([pushed(), ran(), calls().includes("pr create")]).toEqual(["", false, false]);

    // Stop takes the question along: nothing is pushed, and the tool does not say the person declined.
    const stopped = call("pull_request_create", OPEN);
    await expect(card).toBeVisible(SOON);
    await page.getByRole("button", { name: "Stop", exact: true }).click();
    const cancelled = await stopped;
    expect(cancelled.isError).toBe(true);
    expect(cancelled.content[0]!.text).not.toMatch(/declined/i);
    await expect(card).toHaveCount(0);
    expect([pushed(), ran()]).toEqual(["", false]);

    start();
    await expect(page.getByRole("button", { name: "Stop", exact: true })).toBeVisible(SOON);
    const allowed = call("pull_request_create", OPEN);
    await card.getByRole("button", { name: "Allow", exact: true }).click(SOON);
    expect((await allowed).structuredContent).toMatchObject({
      number: 9,
      url: URL,
      created: true,
      headBranch: "topic",
    });
    expect([pushed(), ran()]).toEqual(["topic", true]);
    expect(await invoke(page, "forge_links", { id: "a" })).toEqual([
      expect.objectContaining({ kind: "pr", number: 9 }),
    ]);

    // Another thread and another repository stay out of reach, and a merge names the commit that was read.
    expect((await call("pull_request_read", { number: 9 })).structuredContent).toMatchObject({
      headSha: "oid9",
      checks: { failed: ["test"] },
    });
    for (const input of [
      { number: 9, threadId: "other" },
      { number: 9, repository: "me/other" },
    ])
      expect((await call("pull_request_read", input)).isError).toBe(true);
    const moved = await call("pull_request_merge", { number: 9, expectedHeadSha: "older" });
    expect(moved.content[0]!.text).toContain("Nothing was merged.");
    expect(calls()).not.toContain("pr merge");
    expect((await call("pull_request_merge", { number: 9, expectedHeadSha: "oid9" })).isError).toBeFalsy();
    expect(calls()).toContain("--match-head-commit=oid9");
  } finally {
    await app.quit();
  }
});

test("CHAT-42: full access runs the hooks without a card", async ({ launch }) => {
  const { app, page, call, pushed, ran } = await session(launch, "bypassPermissions");
  try {
    expect((await call("pull_request_create", OPEN)).structuredContent).toMatchObject({ number: 9, created: true });
    await expect(page.getByRole("group", { name: TITLE })).toHaveCount(0);
    expect([pushed(), ran()]).toEqual(["topic", true]);
  } finally {
    await app.quit();
  }
});

test("CHAT-42: Plan asks before the hooks too, and pushes nothing until Allow", async ({ launch }) => {
  const { app, page, call, calls, pushed, ran } = await session(launch, "plan");
  const card = page.getByRole("group", { name: TITLE });
  try {
    const waiting = call("pull_request_create", OPEN);
    await expect(card.locator("dd")).toHaveText(["topic", ".git/hooks/pre-push", /^audit\s*true$/], SOON);
    await expect(card.getByRole("button", { name: /always/i })).toHaveCount(0);
    expect([pushed(), ran(), calls().includes("pr create")]).toEqual(["", false, false]);
    await card.getByRole("button", { name: "Allow", exact: true }).click();
    expect((await waiting).structuredContent).toMatchObject({ number: 9, created: true });
    expect([pushed(), ran()]).toEqual(["topic", true]);
  } finally {
    await app.quit();
  }
});

const TOOLS = [
  "link_pull_request",
  "link_pull_requests",
  "unlink_pull_request",
  "unlink_pull_requests",
  "list_thread_pull_requests",
  "watch_pull_request",
  "unwatch_pull_request",
  "write_pull_request_guides",
  "read_pull_request_guide",
  "pull_request_read",
  "pull_request_list",
  "pull_request_create",
  "pull_request_update",
  "pull_request_respond",
  "pull_request_review",
  "pull_request_merge",
  "ci_logs",
  "ci_rerun",
];

test("FORGE-13: each of the 18 tools does its work through the bridge and names the host's command", async ({
  launch,
}) => {
  const run = "https://github.com/me/api/actions/runs/5/job/";
  const git = (cwd: string, ...args: string[]) =>
    execFileSync("git", ["-c", "user.name=A", "-c", "user.email=a@example.com", ...args], {
      cwd,
      encoding: "utf8",
    }).trim();
  const { app, bin, repo, request, call, calls, pushed } = await session(launch, "bypassPermissions", {}, (place) => {
    // The guide's reviewer is a program of the test's own, so no account is used. It reads the commit of the PR.
    execFileSync("rustc", ["e2e/fixtures/forge-reviewer.rs", "-o", join(place.bin, "codex" + EXE)]);
    copyFileSync(join(place.bin, "codex" + EXE), join(place.bin, "claude" + EXE));
    mkdirSync(join(place.repo, "src"));
    writeFileSync(join(place.repo, "src", "api.rs"), "fn a() {}\nfn b() {}\nfn c() {}\nfn d() {}\nfn e() {}\n");
    git(place.repo, "add", ".");
    git(place.repo, "commit", "-qm", "third");
    mkdirSync(join(place.home, ".agents", "app"), { recursive: true });
    writeFileSync(
      join(place.home, ".agents", "app", "forge.json"),
      JSON.stringify({
        review_guides: true,
        review_guide_model: "codex:test-reviewer",
        review_guide_instructions: "Check the API",
      }),
    );
  });
  const head = git(repo, "rev-parse", "HEAD");
  const thread = { id: "T1", isResolved: false, path: "src/api.rs", line: 2, comments: { nodes: [] } };
  const pull = {
    ...PR,
    headRefOid: head,
    files: [{ path: "src/api.rs", additions: 3, deletions: 0 }],
    statusCheckRollup: [
      { name: "build", conclusion: "SUCCESS", detailsUrl: run + "50" },
      { name: "test", conclusion: "FAILURE", detailsUrl: run + "51" },
    ],
  };
  const answers = (more: object = {}): [string, unknown][] => [
    ["pr list --state open --limit", [pull]],
    ["pr list --head=topic", [{ number: 9, state: "OPEN", url: URL, headRefName: "topic", isCrossRepository: false }]],
    ["pr view 9", { ...pull, ...more }],
    [
      "pr diff 9",
      "diff --git a/src/api.rs b/src/api.rs\n--- a/src/api.rs\n+++ b/src/api.rs\n@@ -1,2 +1,5 @@\n fn a() {}\n+fn b() {}\n+fn c() {}\n+fn d() {}\n fn e() {}\n",
    ],
    ["run view --job=51", "one\ntwo\nassertion failed\n"],
    ["run rerun", ""],
    ["api --method=POST repos/{owner}/{repo}/pulls/9/reviews", {}],
    [
      "api graphql",
      { data: { repository: { pullRequest: { reviewThreads: { nodes: [thread] }, files: { nodes: [] } } } } },
    ],
    ...["edit", "comment", "merge", "close"].map((verb): [string, unknown] => [`pr ${verb} 9`, ""]),
    ...ANSWERS,
  ];
  record(bin, answers());
  try {
    const { tools } = (await request("tools/list", {})) as { tools: { name: string }[] };
    expect(TOOLS).toHaveLength(18);
    expect(tools.map(({ name }) => name)).toEqual(expect.arrayContaining(TOOLS));
    /** Calls a tool that must succeed, and gives what it answered with the host's commands it ran. */
    const does = async (name: string, input: object) => {
      const before = calls().length;
      const result = await call(name, input);
      expect(result.isError, `${name}: ${result.content[0]?.text}`).toBeFalsy();
      return { ...result.structuredContent!, ran: calls().slice(before).split("\n").filter(Boolean) } as Record<
        string,
        unknown
      > & { ran: string[] };
    };
    const other = "https://github.com/me/other/pull/9";
    expect(await does("link_pull_request", { number: 9 })).toMatchObject({ url: URL, alreadyLinked: false });
    expect(await does("link_pull_requests", { urls: [URL, other] })).toMatchObject({
      linkedCount: 0,
      invalidUrls: [other],
    });
    expect(await does("list_thread_pull_requests", {})).toMatchObject({
      pullRequests: [{ number: 9, state: "open" }],
      nextCursor: null,
    });
    expect(await does("watch_pull_request", { number: 9 })).toMatchObject({ watching: true });
    expect(await does("unwatch_pull_request", { number: 9 })).toMatchObject({ watching: false, wasWatching: true });
    expect(await does("unlink_pull_requests", { states: ["merged"] })).toMatchObject({
      unlinkedCount: 0,
      remaining: 1,
    });
    expect(await does("unlink_pull_request", { number: 9 })).toMatchObject({ wasLinked: true });

    expect(await does("write_pull_request_guides", { pullRequests: [{ number: 9 }] })).toMatchObject({
      guides: [{ number: 9, outcome: "started" }],
    });
    const guide = async () => (await does("read_pull_request_guide", { number: 9 })) as Record<string, any>;
    await expect.poll(async () => (await guide()).run?.state, { timeout: 30_000 }).toBe("completed");
    expect(await guide()).toMatchObject({ stale: false, currentHeadSha: head, guide: { headSha: head } });
    expect((await guide()).guide.stops[0]).toMatchObject({ path: "src/api.rs", line: 2 });

    expect(await does("pull_request_list", { involvement: "reviewing" })).toMatchObject({
      pullRequests: [{ number: 9 }],
      ran: [expect.stringContaining("--search=review-requested:@me sort:updated-desc")],
    });
    const read = await does("pull_request_read", { number: 9, include: ["checks", "threads", "diff"] });
    expect(read).toMatchObject({ headSha: head, checks: { passed: 1, failed: ["test"] }, unresolvedThreads: 1 });
    // The branch has commits the host lacks: they are pushed, and the pull request that is open already is found.
    expect(await does("pull_request_create", OPEN)).toMatchObject({ number: 9, created: false });
    expect(pushed()).toContain("topic");

    const updated = await does("pull_request_update", { number: 9, title: "New", addLabels: ["api"], state: "closed" });
    expect(updated.ran).toEqual(
      expect.arrayContaining(["pr edit 9 --title=New", "pr edit 9 --add-label=api", "pr close 9"]),
    );
    expect((await does("pull_request_respond", { number: 9, body: "Seen" })).ran).toContain("pr comment 9 --body=Seen");
    const replied = await does("pull_request_respond", {
      number: 9,
      reviewThreadId: "T1",
      body: "Done",
      resolved: true,
    });
    expect(replied).toMatchObject({ replied: true, resolved: true });
    expect(replied.ran.filter((each) => /addPullRequestReviewThreadReply|resolveReviewThread/.test(each))).toHaveLength(
      2,
    );
    const approved = await does("pull_request_review", { number: 9, verdict: "approve", expectedHeadSha: head });
    expect(approved.ran).toContain("api --method=POST repos/{owner}/{repo}/pulls/9/reviews --input=-");
    expect(JSON.parse(readFileSync(join(bin, "last-input"), "utf8"))).toMatchObject({
      event: "APPROVE",
      commit_id: head,
    });

    expect(await does("ci_logs", { number: 9, tailLines: 2 })).toMatchObject({
      checks: [{ name: "test", log: "two\nassertion failed", truncated: true }],
      ran: expect.arrayContaining(["run view --job=51 --log-failed"]),
    });
    expect(await does("ci_rerun", { number: 9 })).toMatchObject({
      checks: [{ name: "test", rerun: true }],
      ran: expect.arrayContaining(["run rerun 5 --failed"]),
    });

    // Someone pushed after the agent read it: nothing merges until it reads the new head.
    record(bin, answers({ headRefOid: "pushed" }));
    const moved = await call("pull_request_merge", { number: 9, expectedHeadSha: head });
    expect(moved.isError).toBe(true);
    expect(moved.content[0]!.text).toContain(`moved from ${head} to pushed. Nothing was merged.`);
    expect(calls()).not.toContain("pr merge");
    const merged = await does("pull_request_merge", { number: 9, expectedHeadSha: "pushed", method: "squash" });
    expect(merged.ran.filter((each) => each.startsWith("pr merge 9"))).toEqual([
      expect.stringContaining("--match-head-commit=pushed"),
    ]);
  } finally {
    await app.quit();
  }
});

test("CHAT-42: with no turn to ask in, the push runs no hook and the agent is told", async ({ launch }) => {
  const { app, page, call, pushed, ran } = await session(launch, "default");
  try {
    // The agent goes on by itself after its turn, as with a command in the background.
    const stop = page.getByRole("button", { name: "Stop", exact: true });
    await stop.click();
    await expect(stop).toHaveCount(0);
    const opened = await call("pull_request_create", OPEN);
    expect(opened.structuredContent).toMatchObject({ number: 9, created: true, headBranch: "topic" });
    expect(opened.structuredContent!.note).toContain("push hooks were not run");
    expect(JSON.stringify(opened.content)).toContain("push hooks were not run");
    await expect(page.getByRole("group", { name: TITLE })).toHaveCount(0);
    expect([pushed(), ran()]).toEqual(["topic", false]);
  } finally {
    await app.quit();
  }
});

test("FORGE-13: on GitLab a failed job's log is read, the job starts again, and a moved head stops the merge", async ({
  launch,
}) => {
  const URL = "https://gitlab.com/me/api/-/merge_requests/9";
  const job = (id: number, name: string, status: string) => ({
    id,
    name,
    status,
    stage: "test",
    web_url: `https://gitlab.com/me/api/-/jobs/${id}`,
  });
  const answers = (sha: string): [string, unknown][] => [
    ["api projects/42/pipelines/5/jobs", [job(1, "unit", "failed"), job(2, "lint", "success")]],
    ["api projects/42/pipelines/5/bridges", []],
    ["api projects/42/jobs/1/trace", "one\ntwo\nassertion failed\n"],
    ["api projects/42/jobs/1/retry", {}],
    [
      "api projects/:id/merge_requests/9",
      {
        iid: 9,
        title: "Add API",
        state: "opened",
        sha,
        web_url: URL,
        source_branch: "topic",
        target_branch: "main",
        detailed_merge_status: "mergeable",
        references: { full: "me/api!9" },
        head_pipeline: { id: 5, project_id: 42, status: "failed", web_url: "https://gitlab.com/me/api/-/pipelines/5" },
      },
    ],
    ["mr merge 9", ""],
  ];
  const { app, bin, call, calls } = await session(launch, "default", {}, (place) => {
    copyFileSync(join(place.bin, "gh" + EXE), join(place.bin, "glab" + EXE));
    execFileSync("git", ["remote", "set-url", "origin", "https://gitlab.com/me/api.git"], { cwd: place.repo });
    record(place.bin, answers("first"));
  });
  try {
    expect((await call("ci_logs", { number: 9, tailLines: 1 })).structuredContent).toMatchObject({
      url: URL,
      checks: [{ name: "test / unit", log: "assertion failed", truncated: true }],
    });
    expect((await call("ci_rerun", { number: 9 })).structuredContent).toMatchObject({
      checks: [{ name: "test / unit", rerun: true }],
    });
    expect(calls()).toContain("api projects/42/jobs/1/retry --method POST");
    record(bin, answers("second"));
    const moved = await call("pull_request_merge", { number: 9, expectedHeadSha: "first" });
    expect(moved.content[0]!.text).toContain("moved from first to second. Nothing was merged.");
    expect(calls()).not.toContain("mr merge");
    expect((await call("pull_request_merge", { number: 9, expectedHeadSha: "second" })).isError).toBeFalsy();
    expect(calls()).toMatch(/mr merge 9 .*--sha=second/);
  } finally {
    await app.quit();
  }
});

serveTest("CHAT-42: an Agent session has the tools, and its push waits on the same card", async ({ shared }) => {
  const { pushed, ran, calls } = repository(shared.home, "project");
  trust(shared.home, shared.cwd);
  const { page, server } = await openSource(shared);
  const { model } = shared;
  model.replies.push(
    { tool: { id: "open-pr", name: "mcp__ade-pull-requests__pull_request_create", input: OPEN } },
    { text: "Opened it." },
  );
  await submit(page, "Open a pull request.");
  // Agent asks about the tool by its own mode first; the push hooks are the app's question.
  const own = chat(page).getByRole("button", { name: "Allow once", exact: true });
  await expect(own).toBeVisible(SOON);
  expect(model.requests.at(-1)!.tools).toContainEqual(
    expect.objectContaining({ name: "mcp__ade-pull-requests__pull_request_create" }),
  );
  await own.click();
  const card = page.getByRole("group", { name: TITLE });
  await expect(card.locator("dd")).toHaveText(["topic", ".git/hooks/pre-push", /^audit\s*true$/], SOON);
  expect([pushed(), ran(), calls().includes("pr create")]).toEqual(["", false, false]);
  await card.getByRole("button", { name: "Allow", exact: true }).click();
  await expect(replies(page).last()).toContainText("Opened it.", SOON);
  expect([pushed(), ran()]).toEqual(["topic", true]);
  expect(JSON.stringify(server.history())).toContain(URL);
});

test("FORGE-13: Bitbucket shortens a commit, and a guide, an approval, a merge and Work on PR still reach the whole one", async ({
  launch,
}) => {
  const api = "https://api.bitbucket.org/2.0/repositories/me/api/pullrequests";
  const git = (cwd: string, ...args: string[]) =>
    execFileSync("git", ["-c", "user.name=A", "-c", "user.email=a@example.com", ...args], {
      cwd,
      encoding: "utf8",
    }).trim();
  let head = "";
  const answers = (): [string, unknown][] => {
    const side = (branch: string, hash: string) => ({
      branch: { name: branch },
      commit: { hash },
      repository: { full_name: "me/api" },
    });
    const pull = {
      id: 9,
      title: "Add API",
      state: "OPEN",
      author: { nickname: "ann", uuid: "{a}" },
      source: side("topic", head.slice(0, 12)),
      destination: side("main", "def456def456"),
      created_on: "2026-01-01T00:00:00.123456+00:00",
      updated_on: "2026-01-02T00:00:00.123456+00:00",
      reviewers: [],
      participants: [],
      links: { html: { href: "https://bitbucket.org/me/api/pull-requests/9" } },
    };
    const added = ["b", "c", "d", "e"].map((name) => `+fn ${name}() {}\n`).join("");
    return [
      [
        `GET ${api}/9/diff`,
        `diff --git a/src/api.rs b/src/api.rs\n--- a/src/api.rs\n+++ b/src/api.rs\n@@ -1 +1,5 @@\n fn a() {}\n${added}`,
      ],
      ...["comments", "commits", "statuses", "conflicts"].map((part): [string, unknown] => [
        `GET ${api}/9/${part}`,
        { values: [] },
      ]),
      ["GET https://api.bitbucket.org/2.0/user", { uuid: "{a}" }],
      [`GET ${api}/9`, pull],
      [`GET ${api}`, { values: [pull] }],
      [`POST ${api}/9/approve`, {}],
      [`POST ${api}/9/merge`, { ...pull, state: "MERGED" }],
    ];
  };
  const signedIn = { AGENT_BITBUCKET_ACCESS_TOKEN: "fake" };
  const { app, page, repo, call, calls } = await session(launch, "bypassPermissions", signedIn, (place) => {
    copyFileSync(join(place.bin, "gh" + EXE), join(place.bin, "curl" + EXE));
    execFileSync("rustc", ["e2e/fixtures/forge-reviewer.rs", "-o", join(place.bin, "codex" + EXE)]);
    // Someone else pushed the head: this checkout has it only after a fetch, which a local program answers.
    const [host, other] = [join(place.home, "host.git"), join(place.home, "other")];
    git(place.home, "clone", "-q", "--bare", place.repo, host);
    git(place.home, "clone", "-q", "-b", "topic", host, other);
    mkdirSync(join(other, "src"));
    writeFileSync(join(other, "src", "api.rs"), "fn a() {}\nfn b() {}\nfn c() {}\nfn d() {}\nfn e() {}\n");
    git(other, "add", ".");
    git(other, "commit", "-qm", "third");
    git(other, "push", "-q", "origin", "topic");
    head = git(other, "rev-parse", "HEAD");
    git(place.repo, "remote", "set-url", "origin", "git@bitbucket.org:me/api.git");
    git(place.repo, "config", "ssh.variant", "simple");
    git(place.repo, "config", "core.sshCommand", `serve() { git-upload-pack '${host.replaceAll("\\", "/")}'; }; serve`);
    mkdirSync(join(place.home, ".agents", "app"), { recursive: true });
    writeFileSync(
      join(place.home, ".agents", "app", "forge.json"),
      JSON.stringify({
        review_guides: true,
        review_guide_model: "codex:test-reviewer",
        review_guide_instructions: "Check the API",
      }),
    );
    record(place.bin, answers());
  });
  const has = () => spawnSync("git", ["cat-file", "-e", head], { cwd: repo }).status === 0;
  const posted = () =>
    calls()
      .split("\n")
      .filter((each) => each.startsWith("POST"));
  try {
    expect((await call("pull_request_read", { number: 9 })).structuredContent).toMatchObject({
      headSha: head.slice(0, 12),
    });
    expect(has()).toBe(false);
    const started = await call("write_pull_request_guides", { pullRequests: [{ number: 9 }] });
    expect(started.structuredContent).toMatchObject({ guides: [{ number: 9, outcome: "started" }] });
    const guide = async () => (await call("read_pull_request_guide", { number: 9 })).structuredContent as any;
    await expect.poll(async () => (await guide()).run?.state, { timeout: 30_000 }).not.toBe("running");
    expect(await guide()).toMatchObject({
      stale: false,
      run: { state: "completed", detail: null },
      guide: { stops: [{ path: "src/api.rs", line: 2 }, {}, {}] },
    });
    expect(has()).toBe(true);

    // The agent may name the commit by the whole hash that Git gives it. Another commit is refused.
    const moved = await call("pull_request_merge", { number: 9, expectedHeadSha: git(repo, "rev-parse", "main") });
    expect(moved.content[0]!.text).toContain("Nothing was merged.");
    expect(posted()).toEqual([]);
    const seen = { number: 9, expectedHeadSha: head };
    expect((await call("pull_request_review", { ...seen, verdict: "approve" })).isError).toBeFalsy();
    expect((await call("pull_request_merge", seen)).isError).toBeFalsy();
    expect(posted()).toEqual([`POST ${api}/9/approve`, `POST ${api}/9/merge`]);

    await page.keyboard.press("ControlOrMeta+k");
    await page.keyboard.type("Show pull requests");
    await page.keyboard.press("Enter");
    const region = page.getByRole("region", { name: "Pull requests and issues" });
    await region.getByRole("button", { name: /#9 Add API/ }).click();
    await choose(page, region, "Work on PR");
    const chat = page.getByTestId("chat");
    await expect(chat).not.toHaveAttribute("data-thread", "a", SOON);
    await expect(chat.getByRole("textbox", { name: "Message", exact: true })).toHaveValue(/Work on pull request #9/);
    const id = await chat.getAttribute("data-thread");
    const latest = () =>
      readIndex(join(repo, ".."))
        .filter((entry) => entry.id === id && entry.kind === undefined)
        .at(-1);
    // The thread opens at once; its worktree is made behind it.
    await expect.poll(() => latest()?.setup_status).toBe("ready");
    const cwd = String(latest()?.cwd);
    expect(cwd).not.toBe(repo);
    expect(git(cwd, "rev-parse", "HEAD")).toBe(head);
  } finally {
    await app.quit();
  }
});

test("FORGE-14: an agent lists, reads, files, answers and closes issues of its own repository", async ({ launch }) => {
  const url = "https://github.com/me/api/issues/12";
  const issue = {
    number: 12,
    title: "Crash",
    body: "Tap twice",
    url,
    state: "OPEN",
    author: { login: "ann" },
    labels: [{ name: "bug" }],
    assignees: [],
    comments: [{ id: "c1", author: { login: "bob" }, body: "Same here" }],
    updatedAt: "2026-01-02T00:00:00Z",
  };
  const { app, page, request, call, calls } = await session(launch, "default", {}, ({ bin }) =>
    record(bin, [
      ["issue list", [issue]],
      ["issue view 12", issue],
      ["issue create", "https://github.com/me/api/issues/13\n"],
      ["issue comment 12", ""],
      ["issue close 12", ""],
      ...ANSWERS,
    ]),
  );
  const names = ["list_issues", "read_issue", "create_issue", "comment_on_issue", "set_issue_state"];
  try {
    const { tools } = (await request("tools/list", {})) as { tools: { name: string }[] };
    expect(tools.map(({ name }) => name)).toEqual(
      expect.arrayContaining([...names, "link_issue", "unlink_issue", "list_thread_issues"]),
    );
    expect((await call("list_issues", { query: "crash" })).structuredContent).toMatchObject({
      issues: [{ key: "12", url, state: { category: "open", name: "Open" }, labels: ["bug"] }],
      errors: [],
    });
    expect((await call("read_issue", { url })).structuredContent).toMatchObject({
      body: "Tap twice",
      comments: [{ author: "bob", body: "Same here" }],
      states: [{ name: "Open" }, { name: "Completed" }, { name: "Not planned" }],
    });
    expect((await call("create_issue", { title: "Slow", labels: ["bug"] })).structuredContent).toMatchObject({
      key: "13",
      displayKey: "#13",
    });
    expect((await call("comment_on_issue", { key: "12", body: "Seen" })).isError).toBeFalsy();
    expect((await call("set_issue_state", { key: "12", state: "Not planned" })).isError).toBeFalsy();
    expect(calls()).toContain("issue comment 12 --body=Seen");
    expect(calls()).toMatch(/issue close 12 .*not planned/);
    const before = calls();
    for (const [name, input] of [
      ["comment_on_issue", { url: "https://github.com/me/other/issues/12", body: "x" }],
      ["comment_on_issue", { key: "12", projectId: "/elsewhere", body: "x" }],
      ["set_issue_state", { key: "12", state: "Done" }],
      ["create_issue", { title: " " }],
    ] as const)
      expect((await call(name, input)).isError, name).toBe(true);
    expect(calls()).toBe(before);
    expect((await call("link_issue", { key: "12" })).structuredContent).toMatchObject({ alreadyLinked: false });
    expect(await invoke(page, "forge_links", { id: "a" })).toEqual([
      expect.objectContaining({ kind: "issue", number: 12 }),
    ]);
  } finally {
    await app.quit();
  }
});

// An installed Codex calls the same tool; only the model is a script, so no account is used:
// ADE_REAL_CODEX=/opt/homebrew/bin/codex bun run e2e e2e/agent-pull-requests.e2e.ts
type Asked = { input: { type: string; output?: unknown }[]; tools?: { name?: string; tools?: { name: string }[] }[] };

async function model(tool: string, input: unknown) {
  const requests: Asked[] = [];
  const server = createServer((request, response) => {
    let body = "";
    request.on("data", (chunk) => (body += chunk));
    request.on("end", () => {
      if (request.method !== "POST" || !request.url?.endsWith("/responses"))
        return void response.writeHead(404).end("{}");
      const asked = JSON.parse(body) as Asked;
      requests.push(asked);
      const space = asked.tools?.find((each) => each.tools?.some(({ name }) => name === tool));
      const plain = asked.tools?.find((each) => each.name?.endsWith("__" + tool));
      const called = asked.input.some((item) => item.type === "function_call_output");
      const item =
        !called && (space || plain)
          ? {
              type: "function_call",
              id: "fc1",
              call_id: "c1",
              arguments: JSON.stringify(input),
              name: plain?.name ?? tool,
              namespace: space?.name,
            }
          : { type: "message", id: "m1", role: "assistant", content: [{ type: "output_text", text: "Done." }] };
      const usage = { input_tokens: 1, output_tokens: 1, total_tokens: 2 };
      response.writeHead(200, { "content-type": "text/event-stream" });
      for (const event of [
        { type: "response.created", response: { id: "r1" } },
        { type: "response.output_item.done", output_index: 0, item },
        { type: "response.completed", response: { id: "r1", usage } },
      ])
        response.write(`event: ${event.type}\ndata: ${JSON.stringify(event)}\n\n`);
      response.end();
    });
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  return { requests, port: (server.address() as AddressInfo).port, close: () => server.close() };
}

test("FORGE-13: an installed Codex opens a pull request through Agent's server", async ({ launch }) => {
  const codex = process.env.ADE_REAL_CODEX;
  test.skip(!codex, "ADE_REAL_CODEX names no installed Codex.");
  const { home, bin, repo, pushed, ran } = repository();
  const fake = await model("pull_request_create", OPEN);
  mkdirSync(join(home, ".codex"));
  writeFileSync(
    join(home, ".codex", "config.toml"),
    `model = "fixture"
model_provider = "fixture"
[model_providers.fixture]
name = "Fixture"
base_url = "http://127.0.0.1:${fake.port}/v1"
wire_api = "responses"
[features]
plugins = false
`,
  );
  seedIndex(home, [{ id: "a", title: "A", updated: 1, cwd: repo, command: [codex!, "app-server"] }]);
  seedSession(home, "a", [{ seq: 0, at: 1, event: { type: "user", text: "Earlier", attachments: [] } }]);
  writeFileSync(join(home, ".agents", "settings.json"), JSON.stringify({ trusted_projects: [repo] }));
  writeFileSync(join(home, ".agents", "app", "settings.json"), JSON.stringify({ promptSuggestionsEnabled: false }));
  const app = await launch(home, { PATH: `${bin}${delimiter}${process.env.PATH}` });
  try {
    const { page } = app;
    const input = page.getByTestId("chat").getByRole("textbox", { name: "Message" });
    await input.fill("Open a pull request");
    await input.press("Enter");
    // Codex asks about the tool by its own rules first; the push hooks are Agent's question.
    const own = page.getByRole("region", { name: "Question from the agent" });
    await expect(own).toContainText('run tool "pull_request_create"', { timeout: 40_000 });
    expect(pushed()).toBe("");
    await own.getByRole("button", { name: "Accept", exact: true }).click();
    const card = page.getByRole("group", { name: TITLE });
    await expect(card).toContainText(".git/hooks/pre-push", SOON);
    await card.getByRole("button", { name: "Allow", exact: true }).click();
    await expect
      .poll(() => JSON.stringify(fake.requests.at(-1)?.input.find(({ type }) => type === "function_call_output")), SOON)
      .toContain(URL);
    expect([pushed(), ran()]).toEqual(["topic", true]);
  } finally {
    await app.quit();
    fake.close();
  }
});

test("FORGE-12: Stop ends the session's watches, refuses a late one, and the next prompt says so", async ({
  launch,
}) => {
  const { app, page, start, call, prompts, home, bin } = await session(launch, "default", {
    ADE_FORGE_WATCH_POLL_MS: "300",
  });
  const saved = () => {
    const { watches } = JSON.parse(readFileSync(join(home, ".agents", "app", "forge-watches.json"), "utf8"));
    return (watches as { number: number }[]).map(({ number }) => number);
  };
  const stop = page.getByRole("button", { name: "Stop", exact: true });
  const watch = () => call("watch_pull_request", { number: 9 });
  try {
    expect((await watch()).structuredContent).toMatchObject({ number: 9, watching: true });
    expect(saved()).toEqual([9]);

    // A turn that only makes room for the next message is no Stop.
    await invoke(page, "cancel_turn", { id: "a", replace: true });
    await expect(stop).toHaveCount(0, SOON);
    expect(saved()).toEqual([9]);
    start();
    await expect.poll(() => prompts().length, SOON).toBe(2);
    expect(prompts()[1]).not.toContain("stopped watching");

    await expect(stop).toBeVisible(SOON);
    await stop.click();
    await expect.poll(saved, SOON).toEqual([]);
    const late = await watch();
    expect(late.isError).toBe(true);
    expect(late.content[0]!.text).toContain("The user stopped this session");
    expect(saved()).toEqual([]);
    // What changes on the host now wakes nobody.
    const view = join(bin, "answer-1");
    const pull = JSON.parse(readFileSync(view, "utf8"));
    writeFileSync(view, JSON.stringify({ ...pull, comments: [{ author: { login: "bob" }, body: "Ping" }] }));
    await page.waitForTimeout(1_500);
    expect(prompts()).toHaveLength(2);

    // The user may still watch it from the page, and that watch goes with the next Stop as well.
    expect(await invoke(page, "forge_watch", { id: "a", number: 9, on: true })).toMatchObject({ watching: true });
    expect(saved()).toEqual([9]);
    start();
    await expect.poll(() => prompts().length, SOON).toBe(3);
    expect(prompts()[2]).toContain("Stop on this session also stopped watching these pull requests.");
    expect(prompts()[2]).toContain("- #9 (github.com/me/api)");
    // A new turn may watch again.
    expect((await watch()).structuredContent).toMatchObject({ watching: true, wasWatching: true });
    await expect(stop).toBeVisible(SOON);
    await stop.click();
    await expect.poll(saved, SOON).toEqual([]);
  } finally {
    await app.quit();
  }
});
