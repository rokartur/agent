// The pull request panel against a fake gh that records its calls.
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { basename, delimiter, join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, newHome, seedIndex, test } from "./app";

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

async function openPage(app: { page: Page }) {
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  await app.page.keyboard.press("ControlOrMeta+k");
  await app.page.keyboard.type("Show pull requests");
  await app.page.keyboard.press("Enter");
  return app.page.getByRole("region", { name: "Pull requests and issues" });
}

test("the pull requests open in a modal, which Escape and a press beside it close", async ({ launch }) => {
  const { home, env } = ghHome(ANSWERS);
  const app = await launch(home, env);
  const page = await openPage(app);
  const modal = app.page.getByRole("dialog", { name: "Pull requests and issues" });
  await expect(modal.getByRole("button", { name: /#7 Add API/ })).toBeVisible();
  await expect(app.page.getByTestId("chat"), "the session stays below it").toBeVisible();
  await app.page.keyboard.press("Escape");
  await expect(modal).toHaveCount(0);
  await openPage(app);
  await expect(modal).toBeVisible();
  await app.page.mouse.click(8, 300);
  await expect(page).toHaveCount(0);
  await openPage(app);
  await page.getByRole("button", { name: /#7 Add API/ }).click();
  await page.getByRole("button", { name: "Edit description", exact: true }).first().click();
  await app.page.mouse.click(8, 300);
  await app.page.waitForTimeout(500);
  await expect(modal, "an edit under way keeps it open").toBeVisible();
  await modal.getByRole("button", { name: "Done", exact: true }).click();
  await expect(modal).toHaveCount(0);
  await app.quit();
});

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

test("a thread's card names its folder, computer, branch and model, and its pull requests as one stack", async ({
  launch,
}) => {
  const top = { ...pr(8, "Use the API"), baseRefName: "branch-7" };
  const { home, env } = ghHome([
    ["pr view 7", pr(7, "Add API")],
    ["pr view 8", top],
  ]);
  execFileSync("git", ["init", "-q", "-b", "topic"], { cwd: home });
  execFileSync("git", ["remote", "add", "origin", "https://github.com/me/api.git"], { cwd: home });
  const links = [
    ["pr", 8],
    ["pr", 7],
  ];
  const command = [process.env.ADE_APP!, "--fake-agent"];
  seedIndex(home, [{ id: "a", title: "A long way", cwd: home, updated: 1, command, links }]);
  const app = await launch(home, { ...env, ADE_FAKE_MODELS: "fable" });
  const { page } = app;
  await page.getByRole("textbox", { name: "Message", exact: true }).fill("Hello");
  await page.keyboard.press("Enter");
  await expect(page.getByTestId("chat")).toContainText("Hello");
  await page.locator('[data-session="a"]').first().hover();
  const card = page.locator('[data-card="a"]');
  await expect(card).toContainText("A long way");
  await expect(card.locator('[data-fact="project"]')).toContainText(basename(home));
  await expect(card.locator('[data-fact="computer"]')).not.toHaveText("");
  await expect(card.locator('[data-fact="branch"]')).toHaveText("topic");
  await expect(card.locator('[data-fact="model"]')).toHaveText("fable");
  const stack = card.locator("[data-stack]");
  await expect(stack).toContainText("2 pull requests");
  await expect(stack.locator("[data-pull-request]")).toHaveText([/#7.*Add API/, /#8.*Use the API/]);
  await app.quit();
});
