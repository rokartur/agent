// The forge page's actions against a fake gh that records its calls (T3-126…130): nothing is sent before the
// confirmation Rust asks for, Escape cancels, a Shift-drag selects rows to close together, and a view is kept.
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { delimiter, join } from "node:path";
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
