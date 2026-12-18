import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, writeFileSync } from "node:fs";
import { delimiter, join } from "node:path";
import { expect, newHome, readIndex, seedIndex, test } from "./app";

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

test("the selected pull request keeps its own path through a branching stack", async ({ launch }) => {
  const parent = { ...PR, number: 3, title: "Foundation", headRefName: "foundation" };
  const sibling = { ...PR, number: 4, title: "Sibling", headRefName: "sibling", baseRefName: "foundation" };
  const selected = { ...PR, baseRefName: "foundation" };
  const child = { ...PR, number: 8, title: "Client", headRefName: "client", baseRefName: "api" };
  const { home, env } = ghHome([
    ["pr list", [parent, sibling, selected, child]],
    ["pr view 7", selected],
    ["pr view 8", child],
    ["pr diff", DIFF],
    ["api graphql", THREADS],
  ]);
  const app = await launch(home, env);
  try {
    await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
    await app.page.keyboard.press("ControlOrMeta+k");
    await app.page.keyboard.type("Show pull requests");
    await app.page.keyboard.press("Enter");
    const page = app.page.getByRole("region", { name: "Pull requests and issues" });
    const row = page.getByRole("button", { name: /#7 Add API/ });
    await expect(row).toContainText("2/3");
    await row.click();
    await page.getByRole("button", { name: "2/3", exact: true }).click();
    const stack = app.page.getByRole("list", { name: "Stack" });
    await expect(stack.getByRole("button")).toHaveText([
      "#3 Foundation onto main",
      "#7 Add API onto foundation",
      "#8 Client onto api",
    ]);
    await stack.getByRole("button", { name: /#8 Client/ }).click();
    await expect(page.getByRole("button", { name: "3/3", exact: true })).toBeVisible();
  } finally {
    await app.quit();
  }
});

test("a fake side turn with three stops steps the diff to each file and line", async ({ launch }) => {
  const { home, env } = ghHome(PR_ANSWERS);
  const reply = "src/api.rs:2: the new function\nsrc/api.rs:3: its helper\nsrc/api.rs:4: the last one\n";
  const app = await launch(home, { ...env, ADE_FAKE_REPLY: reply });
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
  }
  await expect(page.getByRole("button", { name: "Next" })).toBeDisabled();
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
