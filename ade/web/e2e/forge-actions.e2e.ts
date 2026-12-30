// The forge page's actions against a fake gh that records its calls (T3-126…130): nothing is sent before the
// confirmation Rust asks for, Escape cancels, a Shift-drag selects rows to close together, and a view is kept.
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { delimiter, join } from "node:path";
import { memoryClipboard } from "./desktop-fixtures";
import { expect, invoke, newHome, readIndex, seedIndex, test, type Launch } from "./app";
import { choose as pick, more, offers, openComment, openReview, sendComment, submitReview } from "./forge-page";
import { fakeTools, removeFakeTools } from "./media-fixtures";

const ghName = process.platform === "win32" ? "gh.exe" : "gh";
let compiledGh: string | undefined;

const pr = (number: number, title: string) => ({
  number,
  title,
  url: `https://github.com/me/api/pull/${number}`,
  author: { login: "ann" },
  headRefName: `branch-${number}`,
  headRefOid: `oid${number}`,
  baseRefName: "main",
  state: "OPEN",
  mergeStateStatus: "CLEAN",
  reviewDecision: "APPROVED",
  isDraft: false,
  statusCheckRollup: [{ name: "build", conclusion: "SUCCESS" }],
  files: [{ path: "src/api.rs", additions: 1, deletions: 0 }],
  comments: [],
  reviews: [],
});
const DIFF =
  "diff --git a/src/api.rs b/src/api.rs\n--- a/src/api.rs\n+++ b/src/api.rs\n@@ -1 +1,2 @@\n fn a() {}\n+fn b() {}\n";
const THREADS = { data: { repository: { pullRequest: { reviewThreads: { nodes: [] }, files: { nodes: [] } } } } };

type Answer = [prefix: string, reply: unknown];
/** Answers for the fakes: a changed one is replaced whole, so no read sees half of it. */
function record(bin: string, answers: Answer[]) {
  answers.forEach(([, reply], index) => {
    const path = join(bin, `answer-${index}`);
    writeFileSync(`${path}.next`, typeof reply === "string" ? reply : JSON.stringify(reply));
    renameSync(`${path}.next`, path);
  });
  writeFileSync(join(bin, "commands"), answers.map(([prefix]) => prefix).join("\n"));
}

function ghHome(answers: Answer[]) {
  const home = newHome();
  const bin = join(home, "bin");
  mkdirSync(bin);
  if (!compiledGh) {
    compiledGh = join(newHome(), ghName);
    execFileSync("rustc", ["e2e/fixtures/forge-gh.rs", "-o", compiledGh]);
  }
  copyFileSync(compiledGh, join(bin, ghName));
  record(bin, answers);
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] }]);
  const calls = () => (existsSync(join(bin, "calls")) ? readFileSync(join(bin, "calls"), "utf8").split("\n") : []);
  return { home, env: { PATH: `${bin}${delimiter}${process.env.PATH}` }, calls };
}

const ANSWERS: Answer[] = [
  ["pr list", [pr(7, "Add API"), pr(8, "Fix typo"), pr(9, "Bump deps")]],
  ["pr view 7", pr(7, "Add API")],
  ["pr view 8", pr(8, "Fix typo")],
  ["pr view 9", pr(9, "Bump deps")],
  ["pr diff", DIFF],
  ["api graphql", THREADS],
  ["pr merge", ""],
  ["pr close", ""],
];

async function openPage(app: { page: import("@playwright/test").Page }) {
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  await app.page.keyboard.press("ControlOrMeta+k");
  await app.page.keyboard.type("Show pull requests");
  await app.page.keyboard.press("Enter");
  return app.page.getByRole("region", { name: "Pull requests and issues" });
}

test("a merge asks first: Escape, a press elsewhere and time send nothing, a second press merges", async ({
  launch,
}) => {
  const { home, env, calls } = ghHome(ANSWERS);
  const app = await launch(home, env);
  const page = await openPage(app);
  await page.getByRole("button", { name: /#7 Add API/ }).click();
  await expect(page.getByRole("status").filter({ hasText: "Ready" })).toHaveText("Ready to merge.");
  const merge = page.getByRole("button", { name: "Squash and merge", exact: true });
  const confirm = page.getByRole("button", { name: "Confirm merge?", exact: true });
  await merge.click();
  await expect(confirm).toBeVisible();
  await app.page.keyboard.press("Escape");
  await expect(confirm).toHaveCount(0);
  await merge.click();
  await page.getByRole("tab", { name: "Timeline", exact: true }).click();
  await expect(confirm, "a press elsewhere lets it go").toHaveCount(0);
  await merge.click();
  await expect(confirm).toBeVisible();
  await expect(confirm, "so does time").toHaveCount(0);
  expect(calls().filter((call) => call.startsWith("pr merge"))).toEqual([]);
  await merge.click();
  await confirm.click();
  await expect(confirm).toHaveCount(0);
  await expect.poll(() => calls().filter((call) => call.startsWith("pr merge"))).toHaveLength(1);
  expect(calls().find((call) => call.startsWith("pr merge"))).toContain("pr merge 7 --squash");
  await app.quit();
});

test("FORGE-09: Merge stack merges three layers bottom first, once GitHub has worked out the last of them", async ({
  launch,
}) => {
  const layer = (number: number, headRefName: string, baseRefName: string, mergeStateStatus = "CLEAN") => ({
    ...pr(number, `Part ${number}`),
    headRefName,
    baseRefName,
    mergeStateStatus,
  });
  const answers = (last: string): Answer[] => [
    ["pr list", [layer(7, "one", "main"), layer(8, "two", "one"), layer(9, "three", "two")]],
    ["pr view 7", layer(7, "one", "main")],
    ["pr view 8", layer(8, "two", "one")],
    ["pr view 9", layer(9, "three", "two", last)],
    ["pr diff", DIFF],
    ["api graphql", THREADS],
    ["pr edit", ""],
    ["pr merge", ""],
  ];
  const { home, env, calls } = ghHome(answers("UNKNOWN"));
  const app = await launch(home, env);
  const page = await openPage(app);
  await page.getByRole("button", { name: /#9 Part 9/ }).click();
  await page.getByRole("button", { name: "3/3", exact: true }).click();
  await app.page.getByRole("button", { name: "Merge stack" }).click();
  const ask = app.page.getByRole("alertdialog", { name: "Merge 3 pull requests?" });
  await expect(ask).toContainText("#7, #8, #9");
  const looked = () => calls().filter((call) => call.startsWith("pr view 9")).length;
  const before = looked();
  await ask.getByRole("button", { name: "Confirm" }).click();
  await expect.poll(looked).toBeGreaterThan(before);
  const writes = () => calls().filter((call) => /^pr (?:merge|edit)/.test(call));
  expect(writes(), "nothing merges before every layer is known").toEqual([]);
  record(join(home, "bin"), answers("CLEAN"));
  await expect(app.page.getByRole("status", { name: "Result" })).toHaveText("Merged #7, #8, #9.", { timeout: 15_000 });
  expect(writes()).toEqual([
    "pr merge 7 --squash --match-head-commit=oid7",
    "pr edit 8 --base=main",
    "pr merge 8 --squash --match-head-commit=oid8",
    "pr edit 9 --base=main",
    "pr merge 9 --squash --match-head-commit=oid9",
  ]);
  await app.quit();
});

test("a Shift-drag selects rows, Escape clears them, and Close selected asks once for all", async ({ launch }) => {
  const { home, env, calls } = ghHome(ANSWERS);
  const app = await launch(home, env);
  const page = await openPage(app);
  const row = (name: RegExp) => page.getByRole("button", { name });
  const drag = async () => {
    await app.page.keyboard.down("Shift");
    await row(/#9 Bump deps/).hover();
    await app.page.mouse.down();
    await row(/#8 Fix typo/).hover();
    await app.page.mouse.up();
    await app.page.keyboard.up("Shift");
  };
  await drag();
  const selection = page.getByRole("group", { name: "Selection" });
  await expect(selection).toContainText("2 selected");
  await expect(row(/#7 Add API/)).not.toHaveAttribute("aria-pressed", "true");
  await app.page.keyboard.press("Escape");
  await expect(selection).toHaveCount(0);
  await drag();
  await selection.getByRole("button", { name: "Close selected" }).click();
  const ask = page.getByRole("alertdialog", { name: "Close 2 pull requests?" });
  await expect(ask).toContainText("#8, #9");
  expect(calls().filter((call) => call.startsWith("pr close"))).toEqual([]);
  await ask.getByRole("button", { name: "Confirm" }).click();
  await expect.poll(() => calls().filter((call) => call.startsWith("pr close")).length).toBe(2);
  await expect(selection).toHaveCount(0);
  await app.quit();
});

test("a named view keeps the filters and comes back from Saved views", async ({ launch }) => {
  const { home, env } = ghHome(ANSWERS);
  const app = await launch(home, env);
  const page = await openPage(app);
  await page.getByRole("combobox", { name: "Sort by" }).selectOption("title");
  await page.getByRole("textbox", { name: "Filter" }).fill("typo");
  await page.getByRole("textbox", { name: "View name" }).fill("Typos");
  await page.getByRole("button", { name: "Save view" }).click();
  const views = page.getByRole("combobox", { name: "Saved views" });
  await expect(views).toBeVisible();
  await page.getByRole("textbox", { name: "Filter" }).fill("");
  await expect(page.getByRole("button", { name: /#7 Add API/ })).toBeVisible();
  await views.selectOption("Typos");
  await expect(page.getByRole("textbox", { name: "Filter" })).toHaveValue("typo");
  await expect(page.getByRole("button", { name: /#7 Add API/ })).toHaveCount(0);
  await expect(page.getByRole("button", { name: /#8 Fix typo/ })).toBeVisible();
  await app.quit();
});

for (const kind of ["Pull requests", "Issues"] as const) {
  test(`NAV-21: ${kind} restore, update and delete named filters and report obsolete values`, async ({ launch }) => {
    const issue = {
      number: 12,
      title: "Crash on start",
      author: { login: "ann" },
      state: "OPEN",
      labels: [],
      comments: [],
      body: "Crash",
      url: "https://github.com/me/api/issues/12",
    };
    const { home, env } = ghHome([...ANSWERS, ["issue list", [issue]]]);
    const start = async () => {
      const app = await launch(home, env);
      const page = await openPage(app);
      if (kind === "Issues") await page.getByRole("tab", { name: "Issues", exact: true }).click();
      const pick = (name: string) => page.getByRole("combobox", { name, exact: true });
      await expect(pick("Author").locator('option[value="ann"]')).toHaveCount(1);
      const filter = page.getByRole("textbox", { name: "Filter" });
      return { app, page, pick, filter };
    };
    const first = await start();
    await first.pick("Author").selectOption("ann");
    await first.pick("Sort by").selectOption("number");
    if (kind === "Pull requests") {
      await first.pick("Group by").selectOption("author");
      await first.pick("Review status").selectOption("Approved");
    }
    await first.filter.fill("a");
    await first.page.getByRole("textbox", { name: "View name" }).fill("Recent");
    await first.page.getByRole("button", { name: "Save view", exact: true }).click();
    await expect(first.pick("Saved views")).toBeVisible();
    await first.filter.fill("");
    await first.pick("Author").selectOption("");
    await first.pick("Sort by").selectOption("updated");
    if (kind === "Pull requests") {
      await first.pick("Group by").selectOption("none");
      await first.pick("Review status").selectOption("");
    }
    await first.pick("Saved views").selectOption("Recent");
    await expect(first.filter).toHaveValue("a");
    await expect(first.pick("Author")).toHaveValue("ann");
    await expect(first.pick("Sort by")).toHaveValue("number");
    if (kind === "Pull requests") {
      await expect(first.pick("Group by")).toHaveValue("author");
      await expect(first.pick("Review status")).toHaveValue("Approved");
    }
    await first.pick("Sort by").selectOption("title");
    await first.page.getByRole("button", { name: "Update view" }).click();
    await expect(first.page.getByText("View updated.")).toBeVisible();
    const settings = (await invoke(first.app.page, "forge_settings")) as { views: { author: string; label: string }[] };
    expect(settings.views).toHaveLength(1);
    settings.views[0]!.author = "former-contributor";
    settings.views[0]!.label = "retired";
    await invoke(first.app.page, "forge_settings_save", { settings });
    await first.app.quit();
    const restored = await start();
    await restored.pick("Saved views").selectOption("Recent");
    await expect(restored.page.getByText("Skipped unavailable filters: author, label.")).toBeVisible();
    await expect(restored.pick("Author")).toHaveValue("");
    await expect(restored.pick("Label")).toHaveValue("");
    await expect(restored.pick("Sort by")).toHaveValue("title");
    await expect(restored.filter).toHaveValue("a");
    await expect(
      restored.page.getByRole("button", { name: kind === "Issues" ? /#12 Crash/ : /#7 Add API/ }),
    ).toBeVisible();
    await restored.page.getByRole("button", { name: "Delete view" }).click();
    await expect(restored.pick("Saved views")).toHaveCount(0);
    expect(await invoke(restored.app.page, "forge_settings")).toMatchObject({ views: [] });
    await restored.app.quit();
  });
}

for (const work of [true, false])
  test(`a pull request opens a linked unsent draft in ${work ? "an isolated checkout of the exact PR head" : "another selected repository"}`, async ({
    launch,
  }) => {
    const { home, env } = ghHome(ANSWERS);
    const repo = join(home, "repo"),
      second = join(home, "second"),
      fork = join(home, "fork");
    mkdirSync(repo);
    mkdirSync(second);
    const git = (cwd: string, ...args: string[]) =>
      execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@t", ...args], { cwd, encoding: "utf8" }).trim();
    const script = "echo unexpected > ran.txt";
    git(repo, "init", "-q", "-b", "main");
    writeFileSync(join(repo, "agent.json"), JSON.stringify({ scripts: { setup: script } }));
    git(repo, "add", ".");
    git(repo, "commit", "-qm", "base");
    git(repo, "branch", "branch-7");
    git(home, "clone", "-q", repo, fork);
    writeFileSync(join(fork, "feature.txt"), "PR head");
    git(fork, "add", ".");
    git(fork, "commit", "-qm", "change");
    git(repo, "remote", "add", "origin", fork);
    const revision = git(fork, "rev-parse", "HEAD");
    writeFileSync(
      join(home, "bin", "answer-1"),
      JSON.stringify({ ...pr(7, "Add API"), headRefOid: revision, isCrossRepository: true }),
    );
    seedIndex(home, [
      { id: "a", title: "A", cwd: repo, updated: 2, command: [process.env.ADE_APP!, "--fake-agent"] },
      { id: "b", title: "B", cwd: second, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] },
    ]);
    const app = await launch(home, env);
    const { page } = app;
    const copied = await memoryClipboard(page);
    const region = await openPage(app);
    if (work) await invoke(page, "worktree_approve", { project: repo, script });
    else await region.getByRole("combobox", { name: "Repository" }).selectOption(second);
    await region.getByRole("button", { name: /#7 Add API/ }).click();
    const article = region.getByRole("article", { name: "#7" });
    const task = work ? "Work on PR" : "Explain this PR";
    await expect(await more(page, article, task)).toBeEnabled();
    await page.keyboard.press("Escape");
    await page.keyboard.press("ControlOrMeta+Shift+k");
    await expect.poll(copied).toEqual(["#7"]);
    await pick(page, article, task);
    const chat = page.getByTestId("chat");
    await expect(chat).not.toHaveAttribute("data-thread", "a");
    await expect(chat.getByRole("textbox", { name: "Message", exact: true })).toHaveValue(
      work ? /Work on pull request #7/ : /Explain pull request #7/,
    );
    const id = await chat.getAttribute("data-thread");
    const latest = () =>
      readIndex(home)
        .filter((entry) => entry.id === id && entry.kind === undefined)
        .at(-1);
    if (work) await expect.poll(() => latest()?.setup_status).toBe("ready");
    expect(latest()?.links).toEqual([["pr", 7]]);
    const cwd = String(latest()?.cwd);
    if (work) {
      expect(cwd).not.toBe(repo);
      expect(git(cwd, "rev-parse", "HEAD")).toBe(revision);
      expect(git(repo, "rev-parse", "branch-7")).not.toBe(revision);
      expect(existsSync(join(cwd, "ran.txt"))).toBe(false);
    } else expect(cwd).toBe(second);
    await app.quit();
  });

test("the PR keeps a reviewed file separate from a changed file after a push and previews the artifact", async ({
  launch,
}) => {
  const item = { ...pr(7, "Add API"), files: [{ path: "src/api.rs" }, { path: "guide.md" }] };
  const details = (changed: boolean) => ({
    data: {
      repository: {
        pullRequest: {
          reviewThreads: { nodes: [] },
          files: {
            nodes: [
              { path: "src/api.rs", viewerViewedState: changed ? "DISMISSED" : "VIEWED" },
              { path: "guide.md", viewerViewedState: "VIEWED" },
            ],
          },
        },
      },
    },
  });
  const { home, env } = ghHome([
    ["pr view 7", item],
    ["api graphql", details(false)],
    ["api -H", "# Guide for reviewers"],
    ...ANSWERS.filter(([key]) => key !== "pr view 7" && key !== "api graphql"),
  ]);
  const app = await launch(home, env);
  const region = await openPage(app);
  await region.getByRole("button", { name: /#7 Add API/ }).click();
  const button = (name: string) => region.getByRole("button", { name, exact: true });
  const tab = (name: string) => region.getByRole("tab", { name, exact: true });
  await tab("Timeline").click();
  await expect(tab("Timeline")).toHaveAttribute("aria-selected", "true");
  await tab("Code").click();
  await expect(region.getByText("Viewed 2/2 files")).toBeVisible();
  writeFileSync(join(home, "bin", "answer-0"), JSON.stringify({ ...item, headRefOid: "next" }));
  writeFileSync(join(home, "bin", "answer-1"), JSON.stringify(details(true)));
  await pick(app.page, region, "Link to this session");
  await expect(button("Load new commits")).toBeVisible();
  await expect(await more(app.page, region, "Work on PR")).toBeDisabled();
  await app.page.keyboard.press("Escape");
  await button("Load new commits").click();
  await offers(app.page, region, "Unlink from this session");
  await region.getByText("Viewed 1/2 files").click();
  await expect(region.getByRole("checkbox", { name: "src/api.rs Changed" })).not.toBeChecked();
  await expect(region.getByRole("checkbox", { name: "guide.md" })).toBeChecked();
  expect(
    readIndex(home)
      .filter((entry) => entry.id === "a" && entry.kind === undefined)
      .at(-1)?.links,
  ).toEqual([["pr", 7]]);
  await tab("Artifacts").click();
  await button("guide.md").click();
  await expect(region.getByRole("heading", { name: "Guide for reviewers" })).toBeVisible();
  await button("Source").click();
  await expect(region.getByText("# Guide for reviewers", { exact: true })).toBeVisible();
  await button("Preview").click();
  await expect(region.getByRole("heading", { name: "Guide for reviewers" })).toBeVisible();
  await app.quit();
});

test("missing gh and a folder without a remote keep the project controls available", async ({ launch }) => {
  const home = newHome();
  const bin = join(home, "empty-bin");
  mkdirSync(bin);
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] }]);
  const app = await launch(home, { PATH: bin });
  const region = await openPage(app);
  await expect(region.getByText(/This folder has no Git remote/)).toBeVisible();
  await expect(region.getByText(/Install the GitHub CLI/)).toBeVisible({ timeout: 15000 });
  await region.getByRole("tab", { name: "Issues", exact: true }).click();
  await expect(region.getByRole("tab", { name: "Issues", exact: true })).toHaveAttribute("aria-selected", "true");
  await app.quit();
});

test("the pull request tab is named after it, folds its head over a long text, and hides bots and resolved threads", async ({
  launch,
}) => {
  const said = (id: string, login: string, body: string) => ({ id, author: { login }, body });
  const nodes = (body: string) => ({ nodes: [said("PRRC_" + body, "bob", body)] });
  const pullRequest = {
    comments: {
      nodes: [
        { id: "IC_1", author: { __typename: "User" } },
        { id: "IC_2", author: { __typename: "Bot" } },
      ],
    },
    reviewThreads: {
      nodes: [{ id: "PRRT_1", isResolved: true, path: "src/api.rs", line: 2, comments: nodes("Why?") }],
    },
    files: { nodes: [] },
  };
  const item = {
    ...pr(7, "Add API"),
    body: Array.from({ length: 60 }, (_, at) => `Paragraph ${at}.`).join("\n\n"),
    comments: [said("IC_1", "bob", "Looks close"), said("IC_2", "robot", "Coverage 81%")],
  };
  const { home, env } = ghHome([
    ["pr view 7", item],
    ["api graphql", { data: { repository: { pullRequest } } }],
    ...ANSWERS,
  ]);
  const app = await launch(home, env);
  const { page } = app;
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  await page.keyboard.press("ControlOrMeta+t");
  await page.getByRole("menuitem", { name: "Pull request", exact: true }).click();
  const region = page.getByRole("region", { name: "Pull requests and issues" });
  const tab = page.locator('[data-tab="pull_request:a"]');
  await expect(tab).toContainText("Pull request");
  await region.getByRole("button", { name: /#7 Add API/ }).click();
  await expect(tab).toContainText("#7");

  const command = region.getByRole("button", { name: "Copy gh pr checkout 7", exact: true });
  await expect(command).toBeVisible();
  const box = (await region.getByText("Paragraph 5.").boundingBox())!;
  await page.mouse.move(box.x + 10, box.y + 5);
  await page.mouse.wheel(0, 400);
  await expect(command).toHaveCount(0);
  await expect(region.getByRole("button", { name: "Open on GitHub", exact: true })).toBeVisible();
  await page.mouse.wheel(0, -5000);
  await expect(command).toBeVisible();

  await region.getByRole("button", { name: "Description", exact: true }).click();
  await expect(region.getByText("Paragraph 5.")).toHaveCount(0);
  await region.getByRole("button", { name: "Comments (3)", exact: true }).click();
  const comments = region.getByRole("list", { name: "Comments", exact: true });
  await expect(comments.getByRole("listitem")).toHaveCount(1);
  await expect(comments).toContainText("Looks close");
  await region.getByRole("button", { name: "2 hidden", exact: true }).click();
  await page.getByRole("menuitemcheckbox", { name: "Bot comments" }).click();
  await page.getByRole("menuitemcheckbox", { name: "Resolved threads" }).click();
  await page.keyboard.press("Escape");
  await expect(comments.getByRole("listitem")).toHaveCount(3);

  await region.getByRole("button", { name: "Back to the list" }).click();
  await expect(region.getByRole("button", { name: /#8 Fix typo/ })).toBeVisible();
  await expect(tab).toContainText("Pull request");
  await app.quit();
});

test("FORGE-07: a review the host refuses keeps its line comments and text through tabs and a restart, and goes once", async ({
  launch,
}) => {
  const reviews = "api --method=POST repos/{owner}/{repo}/pulls/7/reviews";
  const { home, env, calls } = ghHome([...ANSWERS, [reviews, {}], ["pr comment 7", ""]]);
  const bin = join(home, "bin");
  const failure = (index: number) => join(bin, `fail-${index}`);
  writeFileSync(failure(ANSWERS.length), "HTTP 502: Bad Gateway");
  writeFileSync(failure(ANSWERS.length + 1), "HTTP 502: Bad Gateway");
  const sent = () => calls().filter((call) => call.startsWith(reviews)).length;
  const open = async () => {
    const app = await launch(home, env);
    const page = await openPage(app);
    await page.getByRole("button", { name: /#7 Add API/ }).click();
    const tab = (name: string) => page.getByRole("tab", { name, exact: true }).click();
    return { app, page, tab, review: () => openReview(app.page, page) };
  };
  const first = await open();
  await first.tab("Code");
  await first.page.getByText("fn b() {}").click();
  await first.app.page.keyboard.press("c");
  await first.app.page.keyboard.type("Cover this with a test");
  await first.page.getByRole("button", { name: "Send comment" }).click();
  await expect(first.page.locator("[data-slot=diff-review-comment]")).toContainText("Cover this with a test");
  const waiting = "1 draft line comment will be sent with the review.";
  let text = await first.review();
  await expect(first.app.page.getByText(waiting)).toBeVisible();
  await text.fill("Almost there");
  await submitReview(first.app.page, "request-changes");
  const alert = first.page.getByRole("alert");
  await expect(alert).toContainText("Bad Gateway");
  await expect(alert).toContainText("Your draft comments are kept.");
  expect(sent()).toBe(1);
  await expect(text).toHaveValue("Almost there");
  await expect(first.app.page.getByText(waiting)).toBeVisible();
  // Another tab and the list, then back.
  await first.app.page.keyboard.press("Escape");
  await first.tab("Summary");
  await first.page.getByRole("button", { name: /#8 Fix typo/ }).click();
  await expect(first.page.getByRole("article", { name: "#8" })).toContainText("Fix typo");
  text = await first.review();
  await expect(text).toHaveValue("");
  await expect(first.app.page.getByText(waiting)).toHaveCount(0);
  await first.app.page.keyboard.press("Escape");
  await first.page.getByRole("button", { name: /#7 Add API/ }).click();
  await expect(first.page.getByRole("article", { name: "#7" })).toContainText("Add API");
  text = await first.review();
  await expect(text).toHaveValue("Almost there");
  await first.app.quit();

  const second = await open();
  await second.tab("Code");
  await expect(second.page.locator("[data-slot=diff-review-comment]")).toContainText("Cover this with a test");
  text = await second.review();
  await expect(text).toHaveValue("Almost there");
  rmSync(failure(ANSWERS.length));
  await submitReview(second.app.page, "request-changes");
  await expect(second.page.getByRole("status", { name: "Result" })).toHaveText("Sent the review with 1 line comment.");
  expect(JSON.parse(readFileSync(join(bin, "last-input"), "utf8"))).toEqual({
    event: "REQUEST_CHANGES",
    body: "Almost there",
    commit_id: "oid7",
    comments: [{ path: "src/api.rs", line: 2, side: "RIGHT", body: "Cover this with a test" }],
  });
  expect(sent()).toBe(2);
  // A plain comment the host refuses stays in its field as well.
  text = await openComment(second.app.page, second.page);
  await expect(text).toHaveValue("");
  await expect(second.app.page.getByText(waiting)).toHaveCount(0);
  await text.fill("One more thing");
  await sendComment(second.app.page).click();
  await expect(second.page.getByRole("alert")).toContainText("Bad Gateway");
  await expect(text).toHaveValue("One more thing");
  rmSync(failure(ANSWERS.length + 1));
  await sendComment(second.app.page).click();
  await expect(text, "the bubble closes once the comment is out").toHaveCount(0);
  await expect(await openComment(second.app.page, second.page)).toHaveValue("");
  await second.app.quit();
});

/** The recorded home with `answers` before the usual ones, and the page of pull request 7. */
async function openSeven(
  launch: Launch,
  answers: Answer[],
  more: Record<string, string> = {},
  setUp?: (home: string) => void,
) {
  const { home, env, calls } = ghHome(answers);
  setUp?.(home);
  const app = await launch(home, { ...env, ...more });
  const region = await openPage(app);
  await region.getByRole("button", { name: /#7 / }).click();
  const detail = region.getByRole("article", { name: "#7" });
  const result = region.getByRole("status", { name: "Result" });
  const button = (name: string) => detail.getByRole("button", { name, exact: true });
  /** Does `act`, waits for what the page then says and gives the last call that `mine` picks. */
  const does = async (act: () => Promise<void>, says: string, mine: (call: string) => boolean) => {
    const before = calls().filter(mine).length;
    await act();
    await expect(result).toHaveText(says);
    const made = calls().filter(mine);
    expect(made).toHaveLength(before + 1);
    return made.at(-1);
  };
  const choose = (item: string) => pick(app.page, detail, item);
  const menu = async () => {
    await button("More").click();
    const names = await app.page.getByRole("menuitem").allTextContents();
    await app.page.keyboard.press("Escape");
    return names;
  };
  const bin = join(home, "bin");
  return { home, bin, app, region, detail, button, does, choose, menu, calls };
}

test("FORGE-07: replies, threads, reactions, a comment's text and every field of the pull request are changed from its page", async ({
  launch,
}) => {
  const comment = { id: "IC_1", author: { login: "bob" }, body: "Looks close" };
  const item = {
    ...pr(7, "Add API"),
    body: "Old text",
    comments: [comment, { id: "IC_2", author: { login: "me" }, body: "Mine" }],
    reviewRequests: [{ login: "cat" }],
    labels: [{ name: "bug" }],
  };
  const heart = (mine: boolean) => [{ content: "HEART", viewerHasReacted: mine, users: { totalCount: mine ? 2 : 1 } }];
  const read = (mine: boolean, isResolved: boolean): Answer[] => {
    const comments = {
      nodes: [
        { id: "IC_1", viewerCanUpdate: false, reactionGroups: heart(mine) },
        { id: "IC_2", viewerCanUpdate: true, reactionGroups: [] },
      ],
    };
    const line = { id: "PRRC_1", author: { login: "me" }, body: "Why?", viewerCanUpdate: true };
    const threads = [
      { id: "PRRT_0", isResolved: false, path: "guide.md", line: 1, comments: { nodes: [] } },
      { id: "PRRT_1", isResolved, path: "src/api.rs", line: 2, comments: { nodes: [line] } },
    ];
    const pullRequest = { comments, reviewThreads: { nodes: threads }, files: { nodes: [] } };
    return [
      ["api graphql -f", { data: {} }],
      ["api graphql", { data: { repository: { pullRequest } } }],
      ["pr view 7", item],
      ["pr edit 7", ""],
      ...ANSWERS,
    ];
  };
  const { app, bin, calls, detail, button, does } = await openSeven(launch, read(false, false));
  const mutation = (call: string) => call.startsWith("api graphql -f");
  const edit = (call: string) => call.startsWith("pr edit 7");
  await detail.getByRole("tab", { name: "Timeline", exact: true }).click();
  const said = detail.getByRole("list", { name: "Timeline", exact: true }).getByRole("listitem");
  const [thread, own, theirs] = [said.filter({ hasText: "src/api.rs" }), said.nth(2), said.nth(3)];
  await expect(theirs).toContainText("Looks close");

  await thread.getByRole("textbox", { name: "Reply on src/api.rs" }).fill("Because $x is `null`");
  await expect(detail.getByRole("textbox", { name: "Reply on guide.md" })).toHaveValue("");
  const reads = () => calls().filter((call) => call.startsWith("api graphql") && !mutation(call)).length;
  const read0 = reads();
  const reply = await does(() => thread.getByRole("button", { name: "Reply" }).click(), "Replied.", mutation);
  expect(reply).toContain("addPullRequestReviewThreadReply");
  expect(reply).toMatch(/-f id=PRRT_1 -f body=Because \$x is `null`$/);
  await expect(thread.getByRole("textbox", { name: "Reply on src/api.rs" })).toHaveValue("");

  // What the host has after a change is what the page shows next, so the read that followed the reply ends first.
  await expect.poll(reads).toBeGreaterThan(read0);
  await app.page.waitForTimeout(500);
  await expect(thread.getByRole("button", { name: "Resolve", exact: true })).toBeEnabled();
  record(bin, read(true, true));
  const resolved = await does(
    () => thread.getByRole("button", { name: "Resolve", exact: true }).click(),
    "Resolved the thread.",
    mutation,
  );
  expect(resolved).toMatch(/resolveReviewThread.*-f id=PRRT_1$/);
  const react = theirs.getByRole("button", { name: "Heart 2" });
  await expect(react).toHaveAttribute("aria-pressed", "true");
  const reopened = await does(
    () => thread.getByRole("button", { name: "Unresolve", exact: true }).click(),
    "Reopened the thread.",
    mutation,
  );
  expect(reopened).toContain("unresolveReviewThread");
  const taken = await does(() => react.click(), "Removed the reaction.", mutation);
  expect(taken).toMatch(/removeReaction\(input:\{subjectId:\$id,content:HEART\}.*-f id=IC_1$/);
  const added = await does(
    async () => {
      await theirs.getByRole("button", { name: "React" }).click();
      await app.page.getByRole("menuitem", { name: "Rocket" }).click();
    },
    "Reacted.",
    mutation,
  );
  expect(added).toMatch(/addReaction\(input:\{subjectId:\$id,content:ROCKET\}.*-f id=IC_1$/);

  // Another's comment is not the viewer's to change; the own one is, here or on a line.
  await expect(theirs.getByRole("button", { name: "Edit", exact: true })).toHaveCount(0);
  const change = async (place: typeof own, text: string) => {
    await place.getByRole("button", { name: "Edit", exact: true }).click();
    await place.getByRole("textbox", { name: "Edit comment" }).fill(text);
    return does(() => place.getByRole("button", { name: "Save comment" }).click(), "Saved the comment.", mutation);
  };
  const changed = await change(own, "Mine, better");
  expect(changed).toMatch(/updateIssueComment.*-f id=IC_2 -f body=Mine, better$/);
  expect(await change(thread, "Why so?")).toMatch(/updatePullRequestReviewComment.*-f id=PRRC_1 -f body=Why so\?$/);

  await detail.getByRole("tab", { name: "Summary", exact: true }).click();
  const press = (name: string) => app.page.getByRole("button", { name, exact: true }).click();
  /** Changes a field behind the button `opens`, and closes what the button opened. */
  const field = async (opens: string, label: string, action: string, text: string, says: string) => {
    await button(opens).click();
    await app.page.getByRole("textbox", { name: label, exact: true }).fill(text);
    const row = app.page.locator(`[data-field="${label}"]`);
    const sent = await does(() => row.getByRole("button", { name: action, exact: true }).click(), says, edit);
    await app.page.keyboard.press("Escape");
    return sent;
  };
  expect(await field("Edit title", "Title", "Rename", "--draft", "Renamed.")).toBe("pr edit 7 --title=--draft");
  const base = await field("Base branch: main", "Base branch", "Change base", "next", "#7 now merges into next.");
  expect(base).toBe("pr edit 7 --base=next");
  const asked = await field("Edit reviewers", "Reviewer", "Add", "dan", "Asked dan for a review.");
  expect(asked).toBe("pr edit 7 --add-reviewer=dan");
  const tagged = await field("Edit labels", "Label", "Add", "api", "Added the label api.");
  expect(tagged).toBe("pr edit 7 --add-label=api");
  const drop = async (opens: string, name: string, says: string) => {
    await button(opens).click();
    const sent = await does(() => press(`Remove ${name}`), says, edit);
    await app.page.keyboard.press("Escape");
    return sent;
  };
  const dropped = await drop("Edit reviewers", "cat", "cat is no longer asked for a review.");
  expect(dropped).toBe("pr edit 7 --remove-reviewer=cat");
  expect(await drop("Edit labels", "bug", "Removed the label bug.")).toBe("pr edit 7 --remove-label=bug");
  await button("Edit description").click();
  await detail.getByRole("textbox", { name: "Description" }).fill("New text");
  const described = await does(() => button("Save description").click(), "Saved the description.", edit);
  expect(described).toBe("pr edit 7 --body=New text");
  await expect(detail.getByRole("textbox", { name: "Description" })).toHaveCount(0);
  await app.quit();
});

test("FORGE-09: the tab of a linked pull request is named after the layer picked from its stack", async ({
  launch,
}) => {
  const layers = [
    { ...pr(7, "Part 7"), headRefName: "one" },
    { ...pr(8, "Part 8"), headRefName: "two", baseRefName: "one" },
  ];
  const { home, env } = ghHome([
    ["pr list", layers],
    ["pr view 7", layers[0]],
    ["pr view 8", layers[1]],
    ["pr diff", DIFF],
    ["api graphql", THREADS],
  ]);
  const app = await launch(home, env);
  const { page } = app;
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  await page.keyboard.press("ControlOrMeta+t");
  await page.getByRole("menuitem", { name: "Pull request", exact: true }).click();
  const forge = page.getByRole("region", { name: "Pull requests and issues" });
  await forge.getByRole("button", { name: /#7 Part 7/ }).click();
  await pick(page, forge, "Link to this session");
  await offers(page, forge, "Unlink from this session");
  await page.keyboard.press("ControlOrMeta+t");
  await page.getByRole("menuitem", { name: "Linked items", exact: true }).click();
  const links = page.locator('[data-tab-content="linked_items:a"]');
  await links.getByRole("button", { name: /PR #7 Part 7/ }).click();
  const tab = page.locator('[data-tab="linked_items:a"]');
  await expect(tab).toContainText("#7");
  await links.getByRole("button", { name: "1/2", exact: true }).click();
  await page.getByRole("button", { name: /^#8 Part 8/ }).click();
  await expect(links.getByRole("article", { name: "#8" })).toBeVisible();
  await expect(tab).toContainText("#8");
  await links.getByRole("button", { name: "Back to the list" }).click();
  await expect(tab).toContainText("Linked items");
  await app.quit();
});

test("each press of Show more adds to a long timeline", async ({ launch }) => {
  const comments = Array.from({ length: 45 }, (_, at) => ({
    id: `IC_${at}`,
    author: { login: "bob" },
    body: `Note ${at}`,
    createdAt: new Date(Date.UTC(2026, 0, 1, 0, at)).toISOString(),
  }));
  const { home, env } = ghHome([["pr view 7", { ...pr(7, "Add API"), comments }], ...ANSWERS]);
  const app = await launch(home, env);
  const region = await openPage(app);
  await region.getByRole("button", { name: /#7 Add API/ }).click();
  await region.getByRole("tab", { name: "Timeline", exact: true }).click();
  const rows = region.getByRole("list", { name: "Timeline", exact: true }).getByRole("listitem");
  await expect(rows).toHaveCount(30);
  await region.getByRole("button", { name: "Show 10 more", exact: true }).click();
  await expect(rows).toHaveCount(40);
  await app.quit();
});

test("FORGE-08: a merge or an approval after a push is refused until the new commits are loaded", async ({
  launch,
}) => {
  const at = (headRefOid: string): Answer[] => [
    ["pr view 7", { ...pr(7, "Add API"), headRefOid }],
    ["api --method=POST repos/{owner}/{repo}/pulls/7/reviews", {}],
    ...ANSWERS,
  ];
  const { app, bin, region, detail, button, choose, calls } = await openSeven(launch, at("oid7"));
  await expect(detail.getByRole("status").filter({ hasText: "Ready" })).toHaveText("Ready to merge.");
  record(bin, at("pushed"));
  await choose("Merge");
  const merge = async () => {
    await button("Merge").click();
    await button("Confirm merge?").click();
  };
  await merge();
  await expect(region.getByRole("alert").filter({ hasText: "Nothing was changed" })).toContainText("Load new commits");
  const merges = () => calls().filter((call) => call.startsWith("pr merge"));
  expect(merges()).toEqual([]);
  // An approval without a word would cover the commits nobody here has seen, so it is refused as well.
  const reviews = "api --method=POST repos/{owner}/{repo}/pulls/7/reviews";
  const approvals = () => calls().filter((call) => call.startsWith(reviews) || call.startsWith("pr review"));
  await openReview(app.page, detail);
  await submitReview(app.page, "approve");
  await expect(region.getByRole("alert").filter({ hasText: "send the review" })).toContainText("Load new commits");
  expect(approvals()).toEqual([]);
  await app.page.keyboard.press("Escape");
  // The keyboard leaves a merge pressed once waiting for its second press, which was meant for the old commits.
  await button("Merge").click();
  await expect(button("Confirm merge?")).toBeVisible();
  await button("Load new commits").focus();
  await app.page.keyboard.press("Enter");
  await expect(button("Load new commits")).toHaveCount(0);
  expect(await button("Confirm merge?").count(), "it is not left to run out").toBe(0);
  await openReview(app.page, detail);
  await submitReview(app.page, "approve");
  await expect(region.getByRole("status", { name: "Result" })).toHaveText("Sent the review.");
  expect(approvals()).toHaveLength(1);
  await merge();
  await expect(region.getByRole("status", { name: "Result" })).toHaveText("Merged #7.");
  expect(merges()).toEqual(["pr merge 7 --merge --match-head-commit=pushed"]);
  await app.quit();
});

test("FORGE-08: every other action of the menus sends its own command, and asks first where it cannot be taken back", async ({
  launch,
}) => {
  const queued = (isInMergeQueue: boolean) => ({
    data: {
      repository: { pullRequest: { id: "PR_7", isInMergeQueue, reviewThreads: { nodes: [] }, files: { nodes: [] } } },
    },
  });
  const repo = "repos/{owner}/{repo}";
  const as = (fields: Record<string, unknown>, inQueue = false): Answer[] => [
    ["pr view 7", { ...pr(7, "Add API"), ...fields }],
    ["api graphql -f", { data: {} }],
    ["api graphql", queued(inQueue)],
    [`api ${repo}/actions/runs`, { workflow_runs: [{ id: 41 }, { id: 42 }] }],
    ["api --method=PATCH", ""],
    ["api --method=POST", ""],
    ["api --method=DELETE", ""],
    ["pr ready 7", ""],
    ["pr reopen 7", ""],
    ["pr update-branch 7", ""],
    ["pr revert 7", "https://github.com/me/api/pull/10"],
    ...ANSWERS,
  ];
  const { app, bin, region, button, does, choose, menu } = await openSeven(launch, as({ mergeStateStatus: "BLOCKED" }));
  const write = (call: string) =>
    /^(pr (merge|ready|reopen|close|revert|update-branch) |api --method|api graphql -f )/.test(call);
  const fork = { isCrossRepository: true, maintainerCanModify: false };
  /** Shows the pull request with `fields`: any action reads it again. */
  const show = async (fields: Record<string, unknown>, item: string, inQueue = false) => {
    record(bin, as(fields, inQueue));
    const names = await menu();
    await choose(names.includes("Link to this session") ? "Link to this session" : "Unlink from this session");
    await expect.poll(menu).toContain(item);
  };
  const confirmed = (name: string, act: () => Promise<void>) => async () => {
    await act();
    await region.getByRole("alertdialog", { name }).getByRole("button", { name: "Confirm" }).click();
  };
  const twice = (name: string, sure: string) => async () => {
    await button(name).click();
    await button(sure).click();
  };

  const updated = await does(() => choose("Update branch"), "Updated the branch of #7.", write);
  expect(updated).toBe("pr update-branch 7");
  const later = twice("Auto-merge", "Confirm auto-merge?");
  const auto = await does(later, "#7 merges once its requirements pass.", write);
  expect(auto).toBe("pr merge 7 --squash --auto --match-head-commit=oid7");
  const queue = "Remove from queue";
  await show({ autoMergeRequest: {} }, queue);
  const off = await does(() => choose(queue), "#7 no longer merges on its own.", write);
  expect(off).toBe("pr merge 7 --disable-auto");
  await show({ autoMergeRequest: null }, queue, true);
  const left = await does(() => choose(queue), "#7 left the merge queue.", write);
  expect(left).toMatch(/dequeuePullRequest.*-f id=PR_7$/);

  await show({}, "Convert to draft");
  expect(await does(() => choose("Convert to draft"), "#7 is a draft.", write)).toBe("pr ready 7 --undo");
  await show({ isDraft: true }, "Ready for review");
  expect(await does(() => choose("Ready for review"), "#7 is ready for review.", write)).toBe("pr ready 7");

  await show(fork, "Allow edits from maintainers");
  const allow = await does(() => choose("Allow edits from maintainers"), "Maintainers can edit the branch.", write);
  expect(allow).toBe(`api --method=PATCH ${repo}/pulls/7 -F maintainer_can_modify=true`);
  await show({ ...fork, maintainerCanModify: true }, "Disallow edits from maintainers");
  const deny = () => choose("Disallow edits from maintainers");
  const denied = await does(deny, "Maintainers can no longer edit the branch.", write);
  expect(denied).toBe(`api --method=PATCH ${repo}/pulls/7 -F maintainer_can_modify=false`);
  const approve = confirmed("Approve the workflows of #7 to run?", () => choose("Approve workflows to run"));
  await approve();
  await expect(region.getByRole("status", { name: "Result" })).toHaveText("Approved 2 workflow runs.");

  await show({}, "Close pull request");
  await choose("Rebase and merge");
  const rebase = twice("Rebase and merge", "Confirm merge?");
  const rebased = await does(rebase, "Merged #7.", write);
  expect(rebased).toBe("pr merge 7 --rebase --match-head-commit=oid7");
  const close = confirmed("Close #7?", () => choose("Close pull request"));
  expect(await does(close, "Closed #7.", write)).toBe("pr close 7");
  await show({ state: "CLOSED" }, "Reopen");
  expect(await does(() => choose("Reopen"), "Reopened #7.", write)).toBe("pr reopen 7");
  await show({ state: "MERGED" }, "Revert PR");
  const revert = confirmed("Open a pull request that reverts #7?", () => choose("Revert PR"));
  expect(await does(revert, "Opened a revert of #7.", write)).toBe("pr revert 7");
  const remove = confirmed("Delete the branch branch-7?", () => choose("Delete branch"));
  const deleted = await does(remove, "Deleted branch-7 on the host. Your local branch is kept.", write);
  expect(deleted).toBe(`api --method=DELETE ${repo}/git/refs/heads/branch-7`);
  await app.quit();
});

test("FORGE-07: Azure DevOps shows the conversation, edits the fields and leads to the host to write a comment", async ({
  launch,
}) => {
  const git = (cwd: string, ...args: string[]) =>
    execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@t", ...args], { cwd, encoding: "utf8" }).trim();
  const answers: Answer[] = [];
  const setUp = (home: string) => {
    const bin = join(home, "bin");
    copyFileSync(compiledGh!, join(bin, process.platform === "win32" ? "az.exe" : "az"));
    if (process.platform === "win32") writeFileSync(join(bin, "az.cmd"), '@"%~dp0az.exe" %*\r\n');
    git(home, "init", "-q", "-b", "main");
    writeFileSync(join(home, "guide.txt"), "base\n");
    git(home, "add", "guide.txt");
    git(home, "commit", "-qm", "base");
    const base = git(home, "rev-parse", "HEAD");
    writeFileSync(join(home, "guide.txt"), "changed\n");
    git(home, "commit", "-qam", "change");
    const head = git(home, "rev-parse", "HEAD");
    git(home, "remote", "add", "origin", "https://dev.azure.com/org/project/_git/api");
    const ann = { displayName: "Ann", uniqueName: "ann@example.com" };
    const pull = {
      pullRequestId: 7,
      title: "Add API",
      description: "Body",
      status: "active",
      mergeStatus: "succeeded",
      createdBy: ann,
      reviewers: [],
      sourceRefName: "refs/heads/topic",
      targetRefName: "refs/heads/main",
      creationDate: "2026-01-01T00:00:00Z",
      lastMergeSourceCommit: { commitId: head },
      repository: { name: "api", webUrl: "https://dev.azure.com/org/project/_git/api", project: { name: "project" } },
    };
    const said = (content: string) => ({ id: 1, content, commentType: "text", author: ann });
    const threads = [
      { id: 1, comments: [said("Looks close")] },
      {
        id: 2,
        status: "fixed",
        threadContext: { filePath: "/guide.txt", rightFileStart: { line: 1 } },
        comments: [said("Why?")],
      },
    ];
    const iteration = { sourceRefCommit: { commitId: head }, commonRefCommit: { commitId: base } };
    const detect = "--detect true";
    const part = `devops invoke ${detect} --area git --resource`;
    answers.push(
      [`repos pr list ${detect}`, [pull]],
      [`repos pr show ${detect} --id 7`, pull],
      [`repos pr policy list ${detect} --id 7`, []],
      [`${part} pullRequestIterations`, { value: [iteration] }],
      [`${part} pullRequestThreads`, { value: threads }],
      [`${part} pullRequestLabels`, { value: [] }],
      [`repos pr update ${detect} --id 7 --status completed`, { status: "completed" }],
      [`repos pr update ${detect} --id 7`, { status: "active" }],
    );
    record(bin, answers);
  };
  // What the system would open is recorded instead.
  const tools = fakeTools();
  const more = { ADE_MEDIA_TOOLS: tools.dir };
  const { app, bin, detail, button, does, menu } = await openSeven(launch, answers, more, setUp);
  await detail.getByRole("tab", { name: "Timeline", exact: true }).click();
  const said = detail.getByRole("list", { name: "Timeline", exact: true }).getByRole("listitem");
  const comment = said.filter({ hasText: "Looks close" });
  const thread = said.filter({ hasText: "guide.txt:1" });
  await expect(thread.getByText("Resolved")).toBeVisible();
  for (const place of [comment, thread]) {
    await expect(place.getByRole("button", { name: "Edit on the host", exact: true })).toBeVisible();
    await expect(place.getByRole("button")).toHaveCount(1);
  }
  await button("Edit on the host").last().click();
  await button("Comment or review").click();
  await expect(app.page.getByText("Comments and reviews here are written on the host.")).toBeVisible();
  await expect(app.page.getByRole("textbox", { name: "Review comment" })).toHaveCount(0);
  await app.page.getByRole("button", { name: "Comment on the host", exact: true }).click();
  const page = "https://dev.azure.com/org/project/_git/api/pullrequest/7";
  await expect.poll(tools.opened).toEqual([page, page]);
  await app.page.keyboard.press("Escape");

  await detail.getByRole("tab", { name: "Code", exact: true }).click();
  await expect(detail.getByText("changed", { exact: true })).toBeVisible();
  await detail.getByRole("tab", { name: "Summary", exact: true }).click();
  const update = (call: string) => call.startsWith("repos pr update");
  await button("Edit title").click();
  await detail.getByRole("textbox", { name: "Title", exact: true }).fill("@title");
  const renamed = await does(() => button("Rename").click(), "Renamed.", update);
  expect(renamed).toContain("--title=@-");
  expect(readFileSync(join(bin, "last-input"), "utf8")).toBe("@title");
  await expect(button("Base branch: main"), "Azure CLI does not change it").toHaveCount(0);
  const offered = await menu();
  expect(offered).toEqual(expect.arrayContaining(["Convert to draft", "Copy link", "Close pull request"]));
  expect(offered).not.toContain("Update branch");
  await button("More").click();
  await expect(app.page.getByRole("menuitemradio")).toHaveText(["Merge", "Squash and merge"]);
  await app.page.keyboard.press("Escape");
  await button("Squash and merge").click();
  const merged = await does(() => button("Confirm merge?").click(), "Merged #7.", update);
  expect(merged).toContain("--status completed --squash true");
  await app.quit();
  removeFakeTools();
});

test("FORGE-08: Bitbucket merges and declines, and offers no Reopen for a declined pull request", async ({
  launch,
}) => {
  const api = "https://api.bitbucket.org/2.0/repositories/me/api/pullrequests";
  const side = (branch: string, hash: string) => ({
    branch: { name: branch },
    commit: { hash },
    repository: { full_name: "me/api" },
  });
  const at = (state: string): Answer[] => {
    const pull = {
      id: 7,
      title: "Add API",
      description: "Body",
      state,
      author: { nickname: "ann", uuid: "{a}" },
      source: side("topic", "abc123"),
      destination: side("main", "def456"),
      created_on: "2026-01-01T00:00:00.123456+00:00",
      updated_on: "2026-01-02T00:00:00.123456+00:00",
      reviewers: [],
      participants: [],
      links: { html: { href: "https://bitbucket.org/me/api/pull-requests/7" } },
    };
    const said = {
      id: 3,
      content: { raw: "Nice" },
      user: { nickname: "ann", uuid: "{a}" },
      created_on: pull.created_on,
    };
    return [
      [`GET ${api}/7/diff`, DIFF],
      [`GET ${api}/7/comments`, { values: [said] }],
      ...["commits", "statuses", "conflicts"].map((part): Answer => [`GET ${api}/7/${part}`, { values: [] }]),
      ["GET https://api.bitbucket.org/2.0/user", { uuid: "{a}" }],
      [`GET ${api}/7`, pull],
      [`GET ${api}`, { values: [pull] }],
      [`POST ${api}/7/merge`, { ...pull, state: "MERGED" }],
      [`POST ${api}/7/decline`, { ...pull, state: "DECLINED" }],
      [`POST ${api}/7/comments`, {}],
      [`POST ${api}/7/approve`, {}],
    ];
  };
  const setUp = (home: string) => {
    copyFileSync(compiledGh!, join(home, "bin", process.platform === "win32" ? "curl.exe" : "curl"));
    execFileSync("git", ["init", "-q", "-b", "main"], { cwd: home });
    execFileSync("git", ["remote", "add", "origin", "https://bitbucket.org/me/api.git"], { cwd: home });
  };
  const signedIn = { AGENT_BITBUCKET_ACCESS_TOKEN: "fake" };
  const { app, bin, region, detail, button, does, choose, menu, calls } = await openSeven(
    launch,
    at("OPEN"),
    signedIn,
    setUp,
  );
  const post = (call: string) => call.startsWith("POST");
  const confirm = (name: string) => region.getByRole("alertdialog", { name }).getByRole("button", { name: "Confirm" });
  await (await openComment(app.page, detail)).fill("Thanks");
  const commented = await does(() => sendComment(app.page).click(), "Commented.", post);
  expect(commented).toBe(`POST ${api}/7/comments`);
  expect(JSON.parse(readFileSync(join(bin, "last-input"), "utf8"))).toEqual({ content: { raw: "Thanks" } });

  // Bitbucket takes a review one part at a time: what it took before it refused is not written twice.
  const refusal = join(bin, `fail-${at("OPEN").length - 1}`);
  writeFileSync(refusal, "HTTP 502: Bad Gateway");
  await detail.getByRole("tab", { name: "Code", exact: true }).click();
  await detail.getByText("fn b() {}").click();
  await app.page.keyboard.press("c");
  await app.page.keyboard.type("Needs a test");
  await detail.getByRole("button", { name: "Send comment" }).click();
  const review = await openReview(app.page, detail);
  await review.fill("Fine by me");
  await submitReview(app.page, "approve");
  await expect(region.getByRole("alert").filter({ hasText: "2 of 3 parts" })).toContainText("Bad Gateway");
  await expect(review).toHaveValue("");
  await expect(app.page.getByText("will be sent with the review")).toHaveCount(0);
  rmSync(refusal);
  const approved = await does(() => submitReview(app.page, "approve"), "Sent the review.", post);
  expect(approved).toBe(`POST ${api}/7/approve`);
  await button("Squash and merge").click();
  const merged = await does(() => button("Confirm merge?").click(), "Merged #7.", post);
  expect(merged).toBe(`POST ${api}/7/merge`);

  await choose("Close pull request");
  await expect(region.getByRole("alertdialog", { name: "Close #7?" })).toContainText("does not reopen");
  record(bin, at("DECLINED"));
  expect(await does(() => confirm("Close #7?").click(), "Declined #7.", post)).toBe(`POST ${api}/7/decline`);
  const standing = detail.getByRole("status").filter({ hasText: "Bitbucket does not reopen" });
  await expect(standing).toHaveCount(1);
  const left = await menu();
  expect(left).toContain("Copy link");
  for (const gone of ["Reopen", "Close pull request", "Delete branch"]) expect(left).not.toContain(gone);
  // Nor does Rust, whatever asks.
  const before = calls().length;
  const action = { type: "reopen" };
  await expect(
    invoke(app.page, "forge_act", { id: "a", kind: "pull_requests", number: 7, action, confirm: null }),
  ).rejects.toThrow(/Bitbucket does not reopen a declined pull request/);
  expect(calls()).toHaveLength(before);
  await app.quit();
});
