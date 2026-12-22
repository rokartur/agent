import { memoryClipboard } from "./desktop-fixtures";
// The forge page's actions against a fake gh that records its calls (T3-126…130): nothing is sent before the
// confirmation Rust asks for, Escape cancels, a Shift-drag selects rows to close together, and a view is kept.
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { delimiter, join } from "node:path";
import { expect, invoke, newHome, readIndex, seedIndex, test } from "./app";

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

function ghHome(answers: [string, unknown][]) {
  const home = newHome();
  const bin = join(home, "bin");
  mkdirSync(bin);
  if (!compiledGh) {
    compiledGh = join(newHome(), ghName);
    execFileSync("rustc", ["e2e/fixtures/forge-gh.rs", "-o", compiledGh]);
  }
  copyFileSync(compiledGh, join(bin, ghName));
  writeFileSync(join(bin, "commands"), answers.map(([prefix]) => prefix).join("\n"));
  answers.forEach(([, reply], index) => {
    writeFileSync(join(bin, `answer-${index}`), typeof reply === "string" ? reply : JSON.stringify(reply));
  });
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] }]);
  const calls = () => (existsSync(join(bin, "calls")) ? readFileSync(join(bin, "calls"), "utf8").split("\n") : []);
  return { home, env: { PATH: `${bin}${delimiter}${process.env.PATH}` }, calls };
}

const ANSWERS: [string, unknown][] = [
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

test("a merge asks first: Escape sends nothing, Confirm merges with the method picked", async ({ launch }) => {
  const { home, env, calls } = ghHome(ANSWERS);
  const app = await launch(home, env);
  const page = await openPage(app);
  await page.getByRole("button", { name: /#7 Add API/ }).click();
  await expect(page.getByRole("status").filter({ hasText: "Ready" })).toHaveText("Ready to merge.");
  const merge = async () => {
    await page.getByRole("button", { name: "Merge", exact: true }).click();
    await app.page.getByRole("menuitem", { name: "Squash and merge" }).click();
  };
  await merge();
  const ask = page.getByRole("alertdialog", { name: "Merge #7?" });
  await expect(ask).toBeVisible();
  await app.page.keyboard.press("Escape");
  await expect(ask).toHaveCount(0);
  expect(calls().filter((call) => call.startsWith("pr merge"))).toEqual([]);
  await merge();
  await ask.getByRole("button", { name: "Confirm" }).click();
  await expect(ask).toHaveCount(0);
  await expect.poll(() => calls().filter((call) => call.startsWith("pr merge"))).toHaveLength(1);
  expect(calls().find((call) => call.startsWith("pr merge"))).toContain("pr merge 7 --squash");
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
    const action = region.getByRole("button", { name: work ? "Work on PR" : "Explain this PR", exact: true });
    await expect(action).toBeEnabled();
    await page.keyboard.press("ControlOrMeta+Shift+k");
    await expect.poll(copied).toEqual(["#7"]);
    await action.click();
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
  await button("Link to this session").click();
  await expect(button("Load new commits")).toBeVisible();
  await expect(button("Work on PR")).toBeDisabled();
  await button("Load new commits").click();
  await expect(button("Linked to this session")).toBeVisible();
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
