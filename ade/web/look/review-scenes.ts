// The Diff tab and the pull requests and issues, over a real repository and a `gh` that answers from files.
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, writeFileSync } from "node:fs";
import { delimiter, join } from "node:path";
import type { Page } from "@playwright/test";
import { newHome, seedIndex, seedSession } from "../e2e/app";
import { prompt, records, session, turn, type Scene } from "./scenes";

const DATE = "2027-01-01T00:00:00Z";
const lines = (count: number) => Array.from({ length: count }, (_, at) => `line ${at + 1} of the file`);

/** A branch with a staged file, one changed at two places, a renamed and a new one, and a test. */
function review(home: string, files = 0) {
  const repo = join(home, "work", "app");
  mkdirSync(join(repo, "src", "store"), { recursive: true });
  const git = (...args: string[]) =>
    execFileSync("git", ["-C", repo, "-c", "user.name=T", "-c", "user.email=t@t.t", ...args], {
      stdio: "ignore",
      env: { ...process.env, GIT_AUTHOR_DATE: DATE, GIT_COMMITTER_DATE: DATE },
    });
  const write = (path: string, text: string) => writeFileSync(join(repo, path), text);
  git("init", "-b", "main");
  write("README.md", "# Read me\n\nA project.\n");
  write("src/main.ts", `${lines(40).join("\n")}\n`);
  write("src/store/cache.ts", "export const size = 10;\nexport const name = 'cache';\n");
  write("src/store/cache.test.ts", "test('size', () => {});\n");
  for (let at = 0; at < files; at++) write(`src/part-${at}.ts`, `export const part = ${at};\n`);
  git("add", ".");
  git("commit", "-m", "Start");
  git("switch", "-c", "feature/cache");
  const changed = lines(40);
  changed[2] = "a changed line";
  changed.splice(30, 1, "two lines", "\tfor one  ");
  write("src/main.ts", `${changed.join("\n")}\n`);
  write("src/store/cache.ts", "export const size = 20;\nexport const name = 'cache';\n");
  git("add", "src/store/cache.ts");
  write("src/store/cache.test.ts", "test('size', () => expect(size).toBe(20));\n");
  write("notes.md", "A note that is new.\n");
  for (let at = 0; at < files; at++) write(`src/part-${at}.ts`, `export const part = ${at * 2 + 1};\n`);
  seedIndex(home, [session(repo, "t1", "Grow the cache", 1)]);
  seedSession(home, "t1", records([prompt("Grow the cache."), ...turn({ type: "agent_text", text: "Done." })]));
}

type Step = [web: (page: Page) => Promise<void>, gpui: string];
const button = (name: string, role: "button" | "tab" | "combobox" = "button"): Step => [
  async (page) => {
    const found = page.getByRole(role, { name, exact: true }).first();
    if (role === "combobox") await found.focus();
    else await found.click();
    await page.waitForTimeout(400);
  },
  `click label:"${name}" nth=0`,
];
const typed = (text: string): Step => [(page) => page.keyboard.type(text), `type "${text}"`];
const wide: [number, number] = [1700, 900];

const scene = (seed: (home: string) => void, ...steps: Step[]): Scene => ({
  seed,
  size: wide,
  web: async (page) => {
    await page.waitForTimeout(800);
    for (const [act] of steps) await act(page);
  },
  gpui: ["wait 800", ...steps.flatMap(([, line]) => [line, "wait 400"])],
});

const CHECKS = [
  { name: "build", conclusion: "SUCCESS" },
  { name: "test", conclusion: "FAILURE", detailsUrl: "https://ci/test" },
];
const pull = (number: number, title: string, over: object = {}) => ({
  number,
  title,
  state: "OPEN",
  url: `https://github.com/me/api/pull/${number}`,
  body: "Adds the call.\n\n- [x] tests\n- [ ] docs",
  author: { login: "ann" },
  headRefName: `change-${number}`,
  baseRefName: "main",
  headRefOid: `oid${number}`,
  mergeable: "MERGEABLE",
  mergeStateStatus: "CLEAN",
  reviewDecision: "",
  isDraft: false,
  statusCheckRollup: [CHECKS[0]],
  additions: 3,
  deletions: 1,
  changedFiles: 1,
  files: [{ path: "src/api.rs", additions: 3, deletions: 1 }],
  labels: [],
  comments: [],
  reviews: [],
  createdAt: DATE,
  updatedAt: DATE,
  ...over,
});
const PULLS = [
  pull(7, "Add API", { mergeStateStatus: "BLOCKED", statusCheckRollup: CHECKS }),
  pull(8, "Describe the cache", { reviewDecision: "APPROVED" }),
  pull(9, "Try another store", { isDraft: true }),
];
const ISSUES = [
  {
    number: 12,
    title: "Crash on start",
    author: { login: "ann" },
    state: "OPEN",
    labels: [{ name: "bug", color: "d73a4a" }],
    assignees: [{ login: "bo" }],
    comments: [],
    body: "It crashes.",
    url: "https://github.com/me/api/issues/12",
    createdAt: DATE,
    updatedAt: DATE,
  },
];
const PATCH =
  "diff --git a/src/api.rs b/src/api.rs\n--- a/src/api.rs\n+++ b/src/api.rs\n@@ -1,3 +1,5 @@\n fn a() {}\n-fn old() {}\n+fn b() {}\n+fn c() {}\n+fn d() {}\n fn e() {}\n";

let gh: string | undefined;
function forge(home: string) {
  review(home);
  execFileSync("git", ["-C", join(home, "work", "app"), "remote", "add", "origin", "https://github.com/me/api.git"]);
  const bin = join(home, "bin");
  mkdirSync(bin);
  if (!gh) {
    gh = join(newHome(), "gh");
    execFileSync("rustc", ["e2e/fixtures/forge-gh.rs", "-o", gh]);
  }
  copyFileSync(gh, join(bin, "gh"));
  const threads = { data: { repository: { pullRequest: { reviewThreads: { nodes: [] } } } } };
  const answers: [string, unknown][] = [
    ["pr list", PULLS],
    ["issue list", ISSUES],
    ...PULLS.map((item): [string, unknown] => [`pr view ${item.number}`, item]),
    ["issue view 12", ISSUES[0]],
    ["pr diff", PATCH],
    ["api graphql", threads],
    ["api user", "me"],
  ];
  writeFileSync(join(bin, "commands"), answers.map(([start]) => start).join("\n"));
  answers.forEach(([, reply], at) =>
    writeFileSync(join(bin, `answer-${at}`), typeof reply === "string" ? reply : JSON.stringify(reply)),
  );
}
const forges = (...steps: Step[]): Scene => ({
  ...scene(forge, ...steps),
  size: [1300, 860],
  env: (home) => ({ PATH: `${join(home, "bin")}${delimiter}${process.env.PATH}` }),
});
const item = (name: RegExp, label: string): Step => [
  async (page) => {
    await page.getByRole("button", { name }).first().click();
    await page.waitForTimeout(600);
  },
  `click label:"${label}" nth=0`,
];

export const REVIEW: Record<string, Scene> = {
  diff: scene(review),
  diff_unstaged: scene(review, button("Unstage all")),
  diff_find: scene(review, button("Find in diff"), typed("line 3")),
  diff_changes: scene(review, button("/changes", "tab")),
  diff_long: scene((home) => review(home, 20)),
  diff_narrow: { ...scene(review), size: [1100, 780] },
  forge_pulls: forges(button("Pull requests")),
  forge_pull: forges(button("Pull requests"), item(/#7 Add API/, "#7 Add API")),
  forge_issues: forges(button("Issues")),
  forge_issue: forges(button("Issues"), item(/#12 Crash/, "#12 Crash on start")),
};
