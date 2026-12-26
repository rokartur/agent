import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, readFileSync, mkdirSync, writeFileSync } from "node:fs";
import { delimiter, join } from "node:path";
import { expect, invoke, newHome, readIndex, seedIndex, seedSession, test } from "./app";

const ghName = process.platform === "win32" ? "gh.exe" : "gh";
let compiledGh: string | undefined;

const PR = {
  number: 7,
  title: "Add API",
  url: "https://github.com/me/api/pull/7",
  author: { login: "ann" },
  headRefName: "api",
  baseRefName: "main",
  mergeStateStatus: "BLOCKED",
  reviewDecision: "",
  isDraft: false,
  statusCheckRollup: [
    { name: "build", conclusion: "SUCCESS" },
    { name: "test", conclusion: "FAILURE", detailsUrl: "https://ci/test" },
  ],
  files: [{ path: "src/api.rs", additions: 3, deletions: 0 }],
  comments: [],
  reviews: [],
};
const DIFF =
  "diff --git a/src/api.rs b/src/api.rs\n--- a/src/api.rs\n+++ b/src/api.rs\n@@ -1,2 +1,5 @@\n fn a() {}\n+fn b() {}\n+fn c() {}\n+fn d() {}\n fn e() {}\n";
const THREADS = { data: { repository: { pullRequest: { reviewThreads: { nodes: [] } } } } };
const ISSUE = {
  number: 12,
  title: "Crash on start",
  author: { login: "ann" },
  state: "OPEN",
  labels: [],
  comments: [],
  body: "It crashes.",
  url: "https://github.com/me/api/issues/12",
};

/** A home whose `bin/gh` answers each command from `answers` (the start of its arguments, its stdout), first match wins. */
function ghHome(answers: [string, unknown][]) {
  const home = newHome();
  const bin = join(home, "bin");
  mkdirSync(bin);
  if (!compiledGh) {
    compiledGh = join(newHome(), ghName);
    execFileSync("rustc", ["e2e/fixtures/gh.rs", "-o", compiledGh]);
  }
  copyFileSync(compiledGh, join(bin, ghName));
  writeFileSync(join(bin, "commands"), answers.map(([prefix]) => prefix).join("\n"));
  answers.forEach(([, reply], index) => {
    writeFileSync(join(bin, `answer-${index}`), typeof reply === "string" ? reply : JSON.stringify(reply));
  });
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] }]);
  return { home, env: { PATH: `${bin}${delimiter}${process.env.PATH}` } };
}

const PR_ANSWERS: [string, unknown][] = [
  ["pr list", [PR]],
  ["pr view 7", PR],
  ["pr diff 7", DIFF],
  ["api graphql", THREADS],
];

test("with a fake gh the pull request page lists the checks and the merge menu names the blocking reason", async ({
  launch,
}) => {
  const { home, env } = ghHome(PR_ANSWERS);
  const app = await launch(home, env);
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  await app.page.keyboard.press("ControlOrMeta+k");
  await app.page.keyboard.type("Show pull requests");
  await app.page.keyboard.press("Enter");
  const page = app.page.getByRole("region", { name: "Pull requests and issues" });
  await expect(page.getByText("Waiting for review (1)")).toBeVisible();
  const status = page.getByRole("combobox", { name: "Review status" });
  await status.selectOption("Approved");
  await expect(page.getByRole("button", { name: /#7 Add API/ })).toHaveCount(0);
  await status.selectOption("Waiting for review");
  await page.getByRole("button", { name: /#7 Add API/ }).click();
  await expect(page.getByRole("status").filter({ hasText: "required" })).toHaveText("1 required check failed.");
  await page.getByRole("button", { name: "Checks: 1 passed, 1 failed, 0 running" }).click();
  const checks = app.page.getByRole("list", { name: "Checks" });
  await expect(checks.getByRole("listitem")).toHaveText(["passedbuild", "failedtest"]);
  await app.page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Merge" }).click();
  await expect(app.page.getByRole("menuitem", { name: "Squash and merge" })).toBeDisabled();
  await expect(app.page.getByRole("menuitem", { name: "Merge when ready (auto-merge)" })).toBeEnabled();
  await app.quit();
});

for (const reviewer of ["codex", "claude"])
  test(`a read-only ${reviewer} tour follows the PR head and marks a guide stale after a push`, async ({ launch }) => {
    const { home, env } = ghHome(PR_ANSWERS);
    const bin = join(home, "bin");
    const exe = process.platform === "win32" ? ".exe" : "";
    execFileSync("rustc", ["e2e/fixtures/forge-reviewer.rs", "-o", join(bin, "codex" + exe)]);
    copyFileSync(join(bin, "codex" + exe), join(bin, "claude" + exe));
    const repo = join(home, "repo");
    mkdirSync(join(repo, "src"), { recursive: true });
    const git = (...args: string[]) =>
      execFileSync(
        "git",
        ["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false", ...args],
        { cwd: repo, encoding: "utf8" },
      ).trim();
    git("init", "-q", "-b", "main");
    writeFileSync(join(repo, "src/api.rs"), "fn a() {}\nfn b() {}\nfn c() {}\nfn d() {}\nfn e() {}\n");
    mkdirSync(join(repo, ".codex"));
    writeFileSync(join(repo, ".codex/config.toml"), "# local settings");
    git("add", "-f", ".");
    git("commit", "-qm", "first");
    const refresh = () =>
      writeFileSync(join(bin, "answer-1"), JSON.stringify({ ...PR, headRefOid: git("rev-parse", "HEAD") }));
    refresh();
    writeFileSync(join(repo, ".env"), "UNTRACKED=1");
    writeFileSync(join(repo, "src/api.rs"), "local changes");
    seedIndex(home, [{ id: "a", title: "A", cwd: repo, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] }]);
    writeFileSync(
      join(home, ".agents", "app", "forge.json"),
      JSON.stringify({
        review_guides: true,
        review_guide_model: reviewer + ":test-reviewer",
        review_guide_instructions: "Check the API",
      }),
    );
    const app = await launch(home, env);
    await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
    await app.page.keyboard.press("ControlOrMeta+k");
    await app.page.keyboard.type("Show pull requests");
    await app.page.keyboard.press("Enter");
    const page = app.page.getByRole("region", { name: "Pull requests and issues" });
    await page.getByRole("button", { name: /#7 Add API/ }).click();
    await page.getByRole("tab", { name: "Code" }).click();
    await page.getByRole("button", { name: "Guide me through it" }).click();
    const notes = ["the new function", "its helper", "the last one"];
    for (const [at, note] of notes.entries()) {
      if (at > 0) await page.getByRole("button", { name: "Next" }).click();
      await expect(page.getByRole("status").filter({ hasText: "Stop" })).toHaveText(
        `Stop ${at + 1}/3: src/api.rs:${at + 2}`,
      );
      const comment = page.locator("[data-slot=diff-review-comment]");
      await expect(comment).toContainText(note);
      await expect(comment).toBeInViewport();
      await expect(comment.getByRole("button")).toHaveCount(0);
    }
    await expect(page.getByRole("button", { name: "Next" })).toBeDisabled();
    const afterReview = () =>
      expect(readFileSync(join(bin, "review-path"), "utf8").split("\n").filter(existsSync)).toEqual([]);
    afterReview();
    await page.getByRole("tab", { name: "Guide", exact: true }).click();
    await expect(page.getByText("Look closely", { exact: true })).toBeVisible();
    git("commit", "--allow-empty", "-qm", "second");
    refresh();
    await page.getByRole("button", { name: "Link to this session" }).click();
    const rewrite = page.getByRole("button", { name: "Rewrite guide" });
    await expect(rewrite).toBeDisabled();
    await page.getByRole("button", { name: "Load new commits" }).click();
    const warning = page.getByText("New commits were pushed since this guide was written.");
    await expect(warning).toBeVisible();
    await rewrite.click();
    await expect(warning).toHaveCount(0);
    afterReview();
    expect(readFileSync(join(repo, "src/api.rs"), "utf8")).toBe("local changes");
    await app.quit();
  });

test("linking an issue to a session stores the link in the index", async ({ launch }) => {
  const { home, env } = ghHome([
    ["issue list", [ISSUE]],
    ["issue view 12", ISSUE],
    ["pr list", []],
  ]);
  const app = await launch(home, env);
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  await app.page.keyboard.press("ControlOrMeta+k");
  await app.page.keyboard.type("Show issues");
  await app.page.keyboard.press("Enter");
  const page = app.page.getByRole("region", { name: "Pull requests and issues" });
  await page.getByRole("button", { name: /#12 Crash on start/ }).click();
  await expect(page.getByText("It crashes.")).toBeVisible();
  await page.getByRole("button", { name: "Link to this session" }).click();
  await expect(page.getByRole("button", { name: "Linked to this session" })).toBeDisabled();
  const records = readIndex(home).filter((record) => record.id === "a");
  expect(records.at(-1)?.links).toEqual([["issue", 12]]);
  await app.quit();
});

test("WIN-41, WIN-45: new conversation tabs open from the keyboard, show their data and reopen in reverse order", async ({
  launch,
}) => {
  const { home, env } = ghHome(PR_ANSWERS);
  const event = { type: "tool_call", status: "completed", input: {}, content: [], locations: [] };
  seedSession(home, "a", [
    { seq: 1, at: 1, event: { ...event, id: "worker", kind: "subagent", title: "Check the release" } },
    { seq: 2, at: 2, event: { ...event, id: "step", parent: "worker", kind: "execute", title: "Read changelog" } },
  ]);
  const app = await launch(home, env);
  const { page } = app;
  const tab = (key: string) => page.locator(`[data-tab="${key}:a"]`);
  const item = (name: string) => page.getByRole("menuitem", { name, exact: true });
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  await page.keyboard.press("ControlOrMeta+t");
  for (const name of [
    "Browser",
    "Terminal",
    "Files",
    "Diff",
    "Pull request",
    "Linked items",
    "Subagents",
    "Side chat",
  ]) {
    await expect(item(name)).toBeEnabled();
  }
  await item("Diff").click();
  await expect(tab("review_diff")).toHaveAttribute("aria-selected", "true");
  await expect(page.getByTestId("review_diff")).toBeVisible();
  await page.keyboard.press("ControlOrMeta+t");
  await item("Pull request").click();
  const forge = page.getByRole("region", { name: "Pull requests and issues" });
  await forge.getByRole("button", { name: /#7 Add API/ }).click();
  await forge.getByRole("button", { name: "Link to this session" }).click();
  await expect(forge.getByRole("button", { name: "Linked to this session" })).toBeDisabled();
  await page.keyboard.press("ControlOrMeta+t");
  await item("Linked items").click();
  const links = page.locator('[data-tab-content="linked_items:a"]').getByRole("region", { name: "Linked items" });
  await links.getByRole("button", { name: /PR #7 Add API/ }).click();
  await expect(forge.getByRole("button", { name: "Linked to this session" })).toBeDisabled();
  await forge.getByRole("button", { name: "Done" }).click();
  await expect(links).toBeVisible();
  await page.keyboard.press("ControlOrMeta+t");
  await item("Subagents").click();
  const list = page.locator('[data-tab-content="subagents:a"]').getByRole("region", { name: "Subagents" });
  await list.getByText("Check the release", { exact: false }).first().click();
  await expect(list.getByText(/Read changelog/)).toBeVisible();
  const keys = ["subagents", "linked_items", "pull_request", "review_diff"];
  for (const key of keys) {
    await tab(key).click();
    await page.keyboard.press("ControlOrMeta+w");
    await expect(tab(key)).toHaveCount(0);
  }
  for (const key of keys.reverse()) {
    await page.keyboard.press("ControlOrMeta+Shift+t");
    await expect(tab(key)).toHaveAttribute("aria-selected", "true");
    if (key === "pull_request") await expect(forge.getByRole("article", { name: "#7" })).toContainText("Add API");
  }
  await expect(list).toContainText("Check the release");
  await app.quit();
});

test("WIN-45: a projectless chat hides project-specific commands from the panel menu", async ({ launch }) => {
  const home = newHome();
  const scratch = join(home, ".agents", "app", "scratch");
  mkdirSync(scratch, { recursive: true });
  seedIndex(home, [
    {
      id: "scratch",
      title: "Scratch",
      cwd: scratch,
      project: scratch,
      updated: 1,
      command: [process.env.ADE_APP!, "--fake-agent"],
    },
  ]);
  const app = await launch(home);
  const { page } = app;

  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "scratch");
  await page.keyboard.press("ControlOrMeta+t");
  await expect(page.getByRole("menuitem", { name: "Subagents", exact: true })).toBeVisible();
  for (const name of ["Diff", "Pull request", "Linked items", "Issues"]) {
    await expect(page.getByRole("menuitem", { name, exact: true })).toHaveCount(0);
  }
  await page.keyboard.press("Escape");
  await app.quit();
});

test("FORGE-02: GitHub device sign-in keeps the private grant outside the window and supports sign-out", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "Uses a local POSIX curl fixture");
  const { home, env } = ghHome([]);
  writeFileSync(
    join(home, "bin", "curl"),
    `#!/bin/sh
body=$(cat)
case "$*" in
  *github.com/login/device/code) echo '{"device_code":"test-device-only","user_code":"ABCD-EFGH","verification_uri":"https://github.com/login/device","expires_in":120,"interval":5}' ;;
  *github.com/login/oauth/access_token) case "$body" in
    *test-device-only*) echo '{"access_token":"sample-local-only","expires_in":3600}' ;;
    *) exit 1 ;;
  esac ;;
  *) exit 1 ;;
esac
`,
    { mode: 0o755 },
  );
  const app = await launch(home, { ...env, AGENT_FEATURE_FLAGS: "github_app_client_id=fixture" });
  const page = app.page;
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  await page.keyboard.press("ControlOrMeta+Comma");
  await page
    .getByRole("navigation", { name: "Settings pages" })
    .getByRole("button", { name: "Source control", exact: true })
    .click();
  const begin = page.getByRole("button", { name: "Sign in with GitHub App" });
  await begin.click();
  await expect(page.getByText("ABCD-EFGH")).toBeVisible();
  await expect(page.locator("body")).not.toContainText("test-device-only");
  const end = page.getByRole("button", { name: "Sign out of GitHub App" });
  await expect(end).toBeVisible({ timeout: 16000 });
  await expect(page.locator("body")).not.toContainText("sample-local-only");
  await end.click();
  await expect(begin).toBeVisible();
});

test("only a pending agent link request can be answered and a dismissed request stays dismissed after restart", async ({
  launch,
}) => {
  const { home, env } = ghHome([
    ["pr view 7", PR],
    ["pr list", [PR]],
    ["issue list", []],
  ]);
  seedSession(home, "a", [
    { seq: 0, at: 1, event: { type: "link_request", kind: "pr", number: 7 } },
    { seq: 1, at: 2, event: { type: "link_request", kind: "issue", number: 12 } },
  ]);
  const app = await launch(home, env);
  const { page } = app;
  const chat = page.getByTestId("chat");
  await expect(chat).toHaveAttribute("data-thread", "a");
  const answer = (seq: number) =>
    invoke(page, "forge_answer_link", { id: "a", kind: "pr", number: 7, seq, linked: true });
  await expect(answer(1)).rejects.toThrow("no longer pending");
  await chat.getByRole("button", { name: "Link", exact: true }).first().click();
  await expect(chat.getByText("Linked", { exact: true })).toBeVisible();
  await chat.getByRole("button", { name: "Dismiss", exact: true }).last().click();
  await expect(chat.getByText("Dismissed", { exact: true })).toBeVisible();
  await expect(answer(0)).rejects.toThrow("no longer pending");
  await app.quit();
  const again = await launch(home, env);
  const after = again.page.getByTestId("chat");
  await expect(after.getByText("Linked", { exact: true })).toBeVisible();
  await expect(after.getByText("Dismissed", { exact: true })).toBeVisible();
  await expect(after.getByRole("button", { name: "Link", exact: true })).toHaveCount(0);
  expect(
    readIndex(home)
      .filter((entry) => entry.id === "a" && entry.kind === undefined)
      .at(-1)?.links,
  ).toEqual([["pr", 7]]);
  await again.quit();
});
