// A pull request watch in the running app (T3-130), against a fake gh. Rust owns the watch: its own thread reads the
// pull request and wakes the session that asked, so these tests change what the fake gh answers and read the session's
// log and the store's file on disk. The page starts a watch, stops it and shows what it says. Nothing real is read.
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { delimiter, dirname, join } from "node:path";
import { expect, invoke, newHome, readSession, seedIndex, test } from "./app";

const ghName = process.platform === "win32" ? "gh.exe" : "gh";
let compiledGh: string | undefined;
// Every wait of a watch is this long, so a test does not wait two minutes for a read.
const FAST = { ADE_FORGE_WATCH_POLL_MS: "300" };
const SOON = { timeout: 15_000 };

const PASSED = [{ name: "build", conclusion: "SUCCESS" }];
const FAILED = [...PASSED, { name: "test", conclusion: "FAILURE" }];
const pr = (statusCheckRollup: unknown[] = PASSED) => ({
  number: 7,
  title: "Add API",
  url: "https://github.com/me/api/pull/7",
  author: { login: "ann" },
  headRefName: "branch-7",
  headRefOid: "oid7",
  baseRefName: "main",
  state: "OPEN",
  mergeable: "MERGEABLE",
  mergeStateStatus: "CLEAN",
  reviewDecision: "APPROVED",
  isDraft: false,
  statusCheckRollup,
  files: [{ path: "src/api.rs", additions: 1, deletions: 0 }],
  comments: [],
  reviews: [],
  autoMergeRequest: null,
});
const DIFF =
  "diff --git a/src/api.rs b/src/api.rs\n--- a/src/api.rs\n+++ b/src/api.rs\n@@ -1 +1,2 @@\n fn a() {}\n+fn b() {}\n";
const THREADS = { data: { repository: { pullRequest: { reviewThreads: { nodes: [] }, files: { nodes: [] } } } } };
// The first matching prefix wins. `pr view 7` is what a watch reads, and what a test rewrites.
const ANSWERS: [string, unknown][] = [
  ["pr list", [pr()]],
  ["pr view 7", pr()],
  ["api user", "me"],
  ["pr diff", DIFF],
  ["api graphql", THREADS],
];
const VIEW = 1;

/** A home with a fake gh, a folder whose remote is the repository on GitHub, and session `a` in it (and `others`). */
function watchHome(others: [id: string, fields: Record<string, unknown>][] = []) {
  const home = newHome();
  const bin = join(home, "bin");
  mkdirSync(bin);
  if (!compiledGh) {
    compiledGh = join(newHome(), ghName);
    execFileSync("rustc", ["e2e/fixtures/forge-gh.rs", "-o", compiledGh]);
  }
  copyFileSync(compiledGh, join(bin, ghName));
  writeFileSync(join(bin, "commands"), ANSWERS.map(([prefix]) => prefix).join("\n"));
  ANSWERS.forEach(([, reply], index) => {
    writeFileSync(join(bin, `answer-${index}`), typeof reply === "string" ? reply : JSON.stringify(reply));
  });
  // A watch reads the pull request of the folder's own repository, so the folder has a remote to be told from.
  execFileSync("git", ["init", "-q", "-b", "main"], { cwd: home });
  execFileSync("git", ["remote", "add", "origin", "https://github.com/me/api.git"], { cwd: home });
  const command = [process.env.ADE_APP!, "--fake-agent"];
  seedIndex(home, [
    { id: "a", title: "A", cwd: home, updated: 1, command },
    ...others.map(([id, fields]) => ({ id, title: id.toUpperCase(), cwd: home, updated: 1, command, ...fields })),
  ]);
  /** What the next reads of the pull request find: the checks. Replaced whole, so no read sees half of it. */
  const answer = (checks: unknown[]) => {
    const path = join(bin, `answer-${VIEW}`);
    writeFileSync(`${path}.next`, JSON.stringify(pr(checks)));
    renameSync(`${path}.next`, path);
  };
  return { home, env: { PATH: `${bin}${delimiter}${process.env.PATH}`, ...FAST }, answer };
}

const watchFile = (home: string) => join(home, ".agents", "app", "forge-watches.json");

type Saved = { session: string; number: number; seen?: { passed: boolean; failed: string[] } };
/** The watches the store's file holds in its current form; none while it is not there or is not that. */
function saved(home: string): Saved[] {
  try {
    const { watches } = JSON.parse(readFileSync(watchFile(home), "utf8")) as { watches?: Saved[] };
    return Array.isArray(watches) ? watches : [];
  } catch {
    return [];
  }
}

/** What the watch said to session `id`, as the session's log on disk has it: each message the watch sent. */
function wakes(home: string, id = "a") {
  try {
    return readSession(home, id)
      .map(({ event }) => event as { type: string; text?: string })
      .filter((event) => event.type === "user" && event.text?.includes("pull request watch"))
      .map((event) => event.text ?? "");
  } catch {
    return [];
  }
}

async function openPage(app: { page: import("@playwright/test").Page }) {
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  await app.page.keyboard.press("ControlOrMeta+k");
  await app.page.keyboard.type("Show pull requests");
  await app.page.keyboard.press("Enter");
  return app.page.getByRole("region", { name: "Pull requests and issues" });
}

/** The page of pull request 7, as the list opens it. */
async function openDetail(app: { page: import("@playwright/test").Page }) {
  const page = await openPage(app);
  await page.getByRole("button", { name: /#7 Add API/ }).click();
  return { page, detail: page.getByRole("article", { name: "#7" }) };
}

test("a failing check wakes the session that asked once, and Stop ends the watch for good", async ({ launch }) => {
  const { home, env, answer } = watchHome();
  const app = await launch(home, env);
  const { page, detail } = await openDetail(app);
  await detail.getByRole("button", { name: "Watch", exact: true }).click();
  await expect(detail.getByRole("button", { name: "Stop watching", exact: true })).toBeVisible(SOON);
  // It is kept in the store's file, with what it saw when it began; that wakes nobody.
  await expect
    .poll(() => saved(home).map((watch) => [watch.session, watch.number, watch.seen?.passed]), SOON)
    .toEqual([["a", 7, true]]);
  expect(wakes(home)).toEqual([]);

  answer(FAILED);
  await expect.poll(() => wakes(home).length, SOON).toBe(1);
  const [wake] = wakes(home);
  expect(wake).toContain("This message comes from Agent's pull request watch");
  expect(wake).toContain("It is not the user's own message.");
  expect(wake).toContain("Pull request #7 (https://github.com/me/api/pull/7) changed:");
  expect(wake).toContain("- A check failed: test.");
  // Once the session heard it, the file moves on and the page shows what the watch last did.
  await expect.poll(() => saved(home)[0]?.seen?.failed, SOON).toEqual(["test"]);
  await expect(detail.getByRole("status", { name: "Watch status" })).toHaveText("A check failed: test.", SOON);
  const linked = page.getByRole("list", { name: "Linked pull requests and issues" });
  await expect(linked.getByRole("status", { name: "Watch of #7" })).toHaveText("A check failed: test.", SOON);
  await app.page.waitForTimeout(1_500);
  expect(wakes(home), "the same failure wakes once").toHaveLength(1);

  await detail.getByRole("button", { name: "Stop watching", exact: true }).click();
  await expect(detail.getByRole("button", { name: "Watch", exact: true })).toBeVisible(SOON);
  await expect.poll(() => saved(home), SOON).toEqual([]);
  answer([...FAILED, { name: "lint", conclusion: "FAILURE" }]);
  await app.page.waitForTimeout(1_500);
  expect(wakes(home), "a stopped watch wakes nobody").toHaveLength(1);
  await app.quit();
});

test("a forged forge-watch event wakes nobody, and archiving the session stops its watch and forgets the record", async ({
  launch,
}) => {
  const { home, env, answer } = watchHome();
  const app = await launch(home, env);
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  await invoke(app.page, "forge_watch", { id: "a", number: 7, on: true });
  await expect.poll(() => saved(home).length, SOON).toBe(1);
  // The page is not given leave to send the event at all. If it were, nothing in Rust listens to it.
  const forged = { session: "a", number: 7, reasons: ["A check failed: forged."], woke: true, ended: "" };
  const sent = await invoke(app.page, "plugin:event|emit", { event: "forge-watch", payload: forged }).then(
    () => "sent",
    (error: unknown) => String(error),
  );
  await app.page.waitForTimeout(1_500);
  expect(wakes(home), `a forged event (${sent}) wakes nobody`).toEqual([]);

  await invoke(app.page, "file_sessions", { ids: ["a"], section: null, archived: true });
  await expect.poll(() => saved(home), SOON).toEqual([]);
  answer(FAILED);
  await app.page.waitForTimeout(1_500);
  expect(wakes(home), "an archived session is not woken").toEqual([]);
  await app.quit();
});

test("a restart brings back the watches whose session is still open, and forgets those it was archived or settled", async ({
  launch,
}) => {
  test.setTimeout(120_000);
  const { home, env, answer } = watchHome([
    ["b", { archived: true }],
    ["c", { section: "settled" }],
  ]);
  const seen = { started: true, head: "oid7", failed: [], passed: true };
  const record = (session: string) => ({
    session,
    number: 7,
    dir: home,
    repo: "github.com/me/api",
    started: Date.now(),
    seen,
  });
  mkdirSync(dirname(watchFile(home)), { recursive: true });
  writeFileSync(watchFile(home), JSON.stringify({ version: 1, watches: [record("a"), record("b"), record("c")] }));
  // What changed while the app was closed.
  answer(FAILED);
  const app = await launch(home, env);
  await expect.poll(() => wakes(home, "a").length, { timeout: 30_000 }).toBe(1);
  expect(wakes(home, "a")[0]).toContain("- A check failed: test.");
  await expect.poll(() => saved(home).map((watch) => watch.session), SOON).toEqual(["a"]);
  await expect.poll(() => saved(home)[0]?.seen?.failed, SOON).toEqual(["test"]);
  expect(wakes(home, "b"), "an archived session is not resumed").toEqual([]);
  expect(wakes(home, "c"), "a settled session is not resumed").toEqual([]);
  await app.quit();
});

test("a file the watch cannot keep whole is left as it is, and Watch says why", async ({ launch }) => {
  const { home, env } = watchHome();
  mkdirSync(dirname(watchFile(home)), { recursive: true });
  const damaged = "{not json";
  writeFileSync(watchFile(home), damaged);
  const app = await launch(home, env);
  const { detail } = await openDetail(app);
  const watch = detail.getByRole("button", { name: "Watch", exact: true });
  await watch.click();
  await expect(detail.getByRole("alert")).toContainText("as it is", SOON);
  expect(readFileSync(watchFile(home), "utf8"), "a damaged file is not overwritten").toBe(damaged);
  await expect(watch).toBeVisible();

  // A file a newer Agent wrote is not touched either.
  const newer = JSON.stringify({ version: 2, watches: [], future: true });
  writeFileSync(watchFile(home), newer);
  await watch.click();
  await expect(detail.getByRole("alert")).toContainText("newer Agent", SOON);
  expect(readFileSync(watchFile(home), "utf8")).toBe(newer);

  // Once the file is fixed the same click works.
  writeFileSync(watchFile(home), JSON.stringify({ version: 1, watches: [] }));
  await watch.click();
  await expect(detail.getByRole("button", { name: "Stop watching", exact: true })).toBeVisible(SOON);
  await expect.poll(() => saved(home).length, SOON).toBe(1);
  await app.quit();
});
