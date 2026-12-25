// The thread details card with everything T3 Code's shows: linked pull requests and issues in each state, the task each
// offers, subagents that run and that finished, automations, tasks, and blocks that move by their grips. A fake gh
// answers; nothing real is read.
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { delimiter, join } from "node:path";
import type { Page } from "@playwright/test";
import { appearanceAgent, release } from "./appearance-agent";
import { expect, invoke, newHome, seedIndex, seedSession, test } from "./app";
import { seedSettings } from "./sidebar-helpers";

const ghName = process.platform === "win32" ? "gh.exe" : "gh";
let compiledGh: string | undefined;

const PASSED = [
  { name: "build", conclusion: "SUCCESS" },
  { name: "test", conclusion: "SUCCESS" },
];
const pull = (number: number, title: string, over: Record<string, unknown> = {}) => ({
  number,
  title,
  state: "OPEN",
  url: `https://github.com/me/api/pull/${number}`,
  isDraft: false,
  headRefName: `change-${number}`,
  baseRefName: "main",
  headRefOid: `oid${number}`,
  mergeable: "MERGEABLE",
  mergeStateStatus: "CLEAN",
  reviewDecision: "APPROVED",
  statusCheckRollup: PASSED,
  additions: 412,
  deletions: 96,
  changedFiles: 3,
  files: [
    { path: "src/card.tsx", additions: 380, deletions: 90 },
    { path: "src/card.test.ts", additions: 24, deletions: 4 },
    { path: "docs/card.md", additions: 8, deletions: 2 },
  ],
  author: { login: "ann" },
  comments: [],
  reviews: [],
  autoMergeRequest: null,
  ...over,
});
const issue = (number: number, title: string, over: Record<string, unknown> = {}) => ({
  number,
  title,
  state: "OPEN",
  url: `https://github.com/me/api/issues/${number}`,
  assignees: [],
  comments: [],
  ...over,
});
const PULLS = [
  pull(102, "chore: bump dependencies", {
    mergeStateStatus: "BLOCKED",
    statusCheckRollup: [PASSED[0], { name: "test", status: "IN_PROGRESS" }],
  }),
  pull(106, "feat(web): show linked pull requests in the thread details card"),
  pull(105, "fix(server): keep the watch after a restart", {
    mergeStateStatus: "UNSTABLE",
    statusCheckRollup: [PASSED[0], { name: "test", conclusion: "FAILURE" }],
  }),
  pull(104, "refactor(forge): read checks once per pull request", {
    mergeable: "CONFLICTING",
    mergeStateStatus: "DIRTY",
  }),
  pull(103, "docs: describe the thread details card", { isDraft: true, mergeStateStatus: "DRAFT" }),
];
const ISSUES = [
  issue(11, "Linked issues do not show in the details card", {
    assignees: [{ login: "ann" }, { login: "bo" }],
    comments: [{}, {}],
  }),
  issue(12, "Checks count is wrong for skipped jobs"),
  issue(13, "Subagents disappear after reload"),
];

function cardHome(extra: Record<string, unknown>[] = [], sidebar: Record<string, unknown> = {}) {
  const home = newHome();
  const bin = join(home, "bin");
  mkdirSync(bin);
  if (!compiledGh) {
    compiledGh = join(newHome(), ghName);
    execFileSync("rustc", ["e2e/fixtures/forge-gh.rs", "-o", compiledGh]);
  }
  copyFileSync(compiledGh, join(bin, ghName));
  const answers: [string, unknown][] = [
    ...PULLS.map((item): [string, unknown] => [`pr view ${item.number}`, item]),
    ...ISSUES.map((item): [string, unknown] => [`issue view ${item.number}`, item]),
    ["pr merge 106", ""],
    ["pr list", PULLS],
    ["api user", "me"],
  ];
  writeFileSync(join(bin, "commands"), answers.map(([prefix]) => prefix).join("\n"));
  answers.forEach(([, reply], index) =>
    writeFileSync(join(bin, `answer-${index}`), typeof reply === "string" ? reply : JSON.stringify(reply)),
  );
  execFileSync("git", ["init", "-q", "-b", "main"], { cwd: home });
  execFileSync("git", ["remote", "add", "origin", "https://github.com/me/api.git"], { cwd: home });
  const command = appearanceAgent(home);
  seedIndex(home, [
    {
      id: "s",
      title: "Card",
      cwd: home,
      updated: 10,
      command,
      branch: "main",
    },
    ...extra.map((row) => ({ cwd: home, updated: 1, command, ...row })),
  ]);
  seedSettings(home, { sidebar });
  return {
    home,
    env: { PATH: `${bin}${delimiter}${process.env.PATH}` },
    calls: () => readFileSync(join(bin, "calls"), "utf8").trim().split("\n"),
  };
}

const card = (page: Page) => page.getByRole("region", { name: "Thread details", exact: true });
async function wide(page: Page, height = 1400) {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Emulation.setDeviceMetricsOverride", {
    width: 2200,
    height,
    deviceScaleFactor: 2,
    mobile: false,
  });
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "s");
  await expect(card(page)).toBeVisible();
}
async function link(page: Page) {
  for (const { number } of PULLS) await invoke(page, "link_session", { id: "s", kind: "pull_requests", number });
  for (const { number } of ISSUES) await invoke(page, "link_session", { id: "s", kind: "issues", number });
  await page.reload();
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "s");
}

test("linked pull requests and issues show as rows, each with its state and the one step it needs", async ({
  launch,
}) => {
  const { home, env, calls } = cardHome();
  const { page } = await launch(home, env);
  await wide(page);
  await expect(card(page).getByRole("group", { name: "Pull requests" })).toHaveCount(0);
  await link(page);
  await wide(page);
  const pulls = card(page).getByRole("group", { name: "Pull requests" });
  const issues = card(page).getByRole("group", { name: "Issues" });
  const rowOf = (number: number) => pulls.locator(`[data-pull="${number}"]`);
  // One of each until the rest is asked for; the choice stays with the thread.
  await expect(pulls.locator("[data-pull]")).toHaveCount(1, { timeout: 15_000 });
  await expect(rowOf(102)).toContainText("1 running");
  await expect(rowOf(102).getByRole("button", { name: /^(Merge|Fix|Resolve|Ready)/ })).toHaveCount(0);
  await pulls.getByRole("button", { name: "Show 4 more" }).click();
  await issues.getByRole("button", { name: "Show 2 more" }).click();
  await expect(pulls.locator("[data-pull]")).toHaveCount(5);
  await expect(issues.locator("[data-issue]")).toHaveCount(3);
  await expect(rowOf(106).getByRole("button", { name: "Merge #106" })).toBeVisible();
  await expect(rowOf(105)).toContainText("1 failed");
  await expect(rowOf(105).getByRole("button", { name: "Fix #105" })).toBeVisible();
  await expect(rowOf(104).getByRole("button", { name: "Resolve #104" })).toBeVisible();
  await expect(rowOf(104).getByRole("button", { name: /^Open checks/ })).toHaveCount(0);
  await expect(rowOf(103).getByRole("button", { name: "Ready #103" })).toBeVisible();
  await expect(issues.getByRole("img", { name: "Assignees: ann, bo" })).toBeVisible();
  await expect(issues.getByRole("img", { name: "2 comments" })).toBeVisible();
  if (process.env.ADE_SHOTS) await card(page).screenshot({ path: join(process.env.ADE_SHOTS, "links.png") });

  await rowOf(106)
    .getByRole("button", { name: /^Pull request #106, open/ })
    .hover();
  const tip = page.getByRole("tooltip").filter({ hasText: "main ← change-106" });
  await expect(tip).toContainText("All checks passed");
  await expect(tip).toContainText("3 files +412 -96");
  await expect(tip).toContainText("Tests+24-4");
  if (process.env.ADE_SHOTS) await page.screenshot({ path: join(process.env.ADE_SHOTS, "links-tip.png") });

  await rowOf(105)
    .getByRole("button", { name: /^Open checks/ })
    .click();
  await expect(page.getByRole("list", { name: "Checks" }).getByRole("listitem")).toHaveText(["build", "test"]);
  await page.keyboard.press("Escape");

  // Fix writes a task in the composer and sends nothing.
  await rowOf(105).getByRole("button", { name: "Fix #105" }).click();
  const draft = page.getByRole("textbox", { name: "Message", exact: true });
  await expect(draft).toHaveValue(/Fix the failing checks on PR #105[\s\S]*> test/);
  await expect(page.locator('.transcript [data-row="user"]')).toHaveCount(0);

  // A merge asks first, and cancelling sends nothing.
  await rowOf(106).getByRole("button", { name: "Merge #106" }).click();
  const ask = page.getByRole("alertdialog");
  await expect(ask).toContainText("Merge #106?");
  await ask.getByRole("button", { name: "Cancel" }).click();
  await expect(ask).toHaveCount(0);
  expect(calls().filter((call) => call.startsWith("pr merge"))).toEqual([]);
  await rowOf(106).getByRole("button", { name: "Merge #106" }).click();
  await ask.getByRole("button", { name: "Merge", exact: true }).click();
  await expect
    .poll(() => calls().filter((call) => call.startsWith("pr merge 106")), { timeout: 15_000 })
    .toHaveLength(1);
  expect(calls().find((call) => call.startsWith("pr merge 106"))).toContain("--squash");

  // A row opens its pull request in the panel beside the thread.
  await rowOf(104)
    .getByRole("button", { name: /^Pull request #104/ })
    .click();
  await expect(page.locator('[data-tab="linked_items:s"]')).toBeVisible();

  await page.reload();
  await expect(pulls.locator("[data-pull]")).toHaveCount(5, { timeout: 15_000 });
  await pulls.getByRole("button", { name: "Show less" }).click();
  await expect(pulls.locator("[data-pull]")).toHaveCount(1);
});

test("subagents show while they work and fold away when they finish, beside forks and side chats", async ({
  launch,
}) => {
  const { home, env } = cardHome(
    [
      { id: "f", title: "Try a grid layout", forked_from: "s" },
      { id: "c", title: "Why two columns?", forked_from: "s", side: true },
    ],
    { threadDetailsItems: { tasks: true } },
  );
  const at = Date.now() - 60_000;
  seedSession(
    home,
    "s",
    [
      { type: "user", text: "Earlier work", attachments: [] },
      { type: "turn_start" },
      ...["Port the rows", "Check the icons"].flatMap((title, index) => [
        {
          type: "tool_call",
          id: `old-${index}`,
          title,
          kind: "subagent",
          status: "in_progress",
          input: {},
          content: [],
        },
        { type: "tool_update", id: `old-${index}`, status: index ? "failed" : "completed" },
      ]),
      {
        type: "plan",
        entries: [
          { content: "Read the card", status: "completed" },
          { content: "Write the rows", status: "in_progress" },
          { content: "Compare both", status: "pending" },
        ],
      },
      { type: "turn_end", reason: "end_turn" },
    ].map((event, seq) => ({ seq, at: at + seq * 1000, event })),
  );
  const { page } = await launch(home, env);
  await wide(page);
  const lineage = card(page).getByRole("region", { name: "Lineage", exact: true });
  await expect(lineage).toContainText("Try a grid layout");
  await expect(card(page).getByRole("region", { name: "Side chats", exact: true })).toContainText("Why two columns?");
  const previous = lineage.getByRole("button", { name: /^Previous agents/ });
  await expect(previous).toContainText("1 failed");
  await previous.click();
  await expect(lineage.getByRole("list", { name: "Previous agents" }).getByRole("button")).toHaveText([
    "Check the iconsFailed",
    /^Port the rows1s$/,
  ]);

  const tasks = card(page).getByRole("region", { name: "Tasks", exact: true });
  await expect(tasks.getByRole("listitem")).toHaveText(["Running: Write the rows"]);
  await tasks.getByRole("button", { name: "Expand tasks, 1 of 3 completed" }).click();
  await expect(tasks.getByRole("listitem")).toHaveCount(3);

  const turn = invoke(page, "send_prompt", { id: "s", text: "native-team", attachments: [] });
  void turn.catch(() => {});
  await expect(lineage.getByRole("heading")).toHaveText("Lineage · 4 running");
  const worker = lineage.getByRole("button", { name: /^Reviewer 2/ });
  await expect(worker).toContainText(/\d+s/);
  const tip = page.getByRole("tooltip").filter({ hasText: "Read file 2" });
  // The rows still arrive around it, so the pointer comes again when they moved the worker away from under it.
  await expect(async () => {
    await page.mouse.move(0, 0);
    await worker.hover();
    await expect(tip).toBeVisible({ timeout: 1500 });
    // Its time counts on under an open tooltip.
    await page.waitForTimeout(2200);
    await expect(tip).toBeVisible({ timeout: 100 });
  }).toPass({ timeout: 20_000 });
  if (process.env.ADE_SHOTS) await page.screenshot({ path: join(process.env.ADE_SHOTS, "lineage.png") });
  await worker.click();
  await expect(page.locator('[data-tab="subagents:s"]')).toBeVisible();
  release(home);
  const approval = page.getByTestId("chat").getByRole("group", { name: /Reviewer 2 .* Run/ });
  await approval.getByRole("button", { name: "Reject", exact: true }).click();
  await turn;
  await expect(lineage.getByRole("heading")).toHaveText("Lineage");
  await expect(previous).toContainText("6");
});

test("blocks move by their grips, and the card's menu hides them", async ({ launch }) => {
  const { home, env } = cardHome();
  const { page } = await launch(home, env);
  await wide(page);
  const settings = () => JSON.parse(readFileSync(join(home, ".agents", "app", "settings.json"), "utf8")).sidebar;
  const grip = card(page).getByRole("button", { name: "Move Environment in the card" });
  // Each move counts from the order the card shows, which it may draw after it was saved.
  const first = card(page).locator("[data-details-item]:visible").first();
  await expect(first).toHaveAttribute("data-details-item", "environment");
  await grip.press("ArrowDown");
  await expect(first).not.toHaveAttribute("data-details-item", "environment");
  await expect.poll(() => settings()?.threadDetailsOrder?.indexOf("environment") ?? 0).toBeGreaterThan(0);
  await expect(grip).toBeFocused();
  await grip.press("ArrowUp");
  // A block the card does not show, "Open in editor" without an editor, keeps the place it had.
  const shown = () => settings()?.threadDetailsOrder?.filter((id: string) => id !== "openIn");
  await expect.poll(() => shown()?.slice(0, 2)).toEqual(["environment", "workspace"]);
  await expect(first).toHaveAttribute("data-details-item", "environment");
  await card(page)
    .getByRole("button", { name: "Move Changes in the card" })
    .dragTo(card(page).locator('[data-details-item="environment"]'));
  await expect.poll(() => shown()?.slice(0, 2)).toEqual(["changes", "environment"]);

  await card(page).click({ button: "right", position: { x: 140, y: 20 } });
  const menu = page.getByRole("menu", { name: "Show in thread details" });
  await menu.getByText("Changes", { exact: true }).click();
  await expect(card(page).getByRole("button", { name: /^Changes/ })).toHaveCount(0);
  expect(settings().threadDetailsItems).toMatchObject({ changes: false });
});

test("a short window keeps the branch and its pull requests and leaves the rest out", async ({ launch }) => {
  const { home, env } = cardHome([], { threadDetailsItems: { usage: true, context: true, machineLoad: true } });
  const { page } = await launch(home, env);
  await wide(page);
  await expect(card(page)).toHaveAttribute("data-density", "full");
  await wide(page, 330);
  await expect(card(page)).not.toHaveAttribute("data-density", "full");
  await expect(card(page).locator('[data-details-item="environment"]')).toHaveCount(0);
  await expect(card(page).locator('[data-details-item="branch"]')).toBeVisible();
  await wide(page);
  await expect(card(page)).toHaveAttribute("data-density", "full");
});
