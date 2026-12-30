// A pull request watch in the running app (T3-130), against a fake gh. Rust owns the watch: its own thread reads the
// pull request and wakes the session that asked, so these tests change what the fake gh answers and read the session's
// log and the store's file on disk. The page starts a watch, stops it and shows what it says. Nothing real is read.
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, readdirSync, readFileSync, realpathSync, renameSync, writeFileSync } from "node:fs";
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
  ["issue view 12", { number: 12, title: "Keep alignment", state: "OPEN", url: "https://github.com/me/api/issues/12" }],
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
  /** What the next reads of the pull request find: the checks, and `more`. Replaced whole, so no read sees half of it. */
  const answer = (checks: unknown[], more: Record<string, unknown> = {}) => {
    const path = join(bin, `answer-${VIEW}`);
    writeFileSync(`${path}.next`, JSON.stringify({ ...pr(checks), ...more }));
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

test("FORGE-12 FORGE-14: the ACP adapter can only watch and link issues in its own trusted repository", async ({
  launch,
}) => {
  const { home, env } = watchHome();
  const logs = join(home, "adapter");
  mkdirSync(logs, { mode: 0o700 });
  const settings = join(home, ".agents", "settings.json");
  writeFileSync(settings, JSON.stringify({ trusted_projects: [home] }));
  const app = await launch(home, { ...env, ADE_FAKE_DUMP: logs }, { inheritEnv: false });
  try {
    await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
    const adapter = () => readdirSync(logs).find((file) => file.endsWith(".json"));
    await expect.poll(adapter, SOON).toBeTruthy();
    const init = JSON.parse(readFileSync(join(logs, adapter()!), "utf8"));
    const server = init.params.mcpServers.find((s: { name: string }) => s.name === "ade-pull-requests");
    expect(server?.args).toEqual(["--pull-request-mcp"]);
    expect(realpathSync(server.command)).toBe(realpathSync(process.env.ADE_APP!));
    const call = (name: string, args: Record<string, unknown>) => {
      const input =
        JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name, arguments: args } }) + "\n";
      const result = execFileSync(process.env.ADE_APP!, ["--pull-request-mcp"], {
        input,
        encoding: "utf8",
        timeout: 15000,
        env: {
          ...env,
          HOME: home,
          ...Object.fromEntries(server.env.map((v: { name: string; value: string }) => [v.name, v.value])),
        },
      });
      return JSON.parse(result).result;
    };
    expect(call("watch_pull_request", { threadId: "other", number: 7 }).isError).toBe(true);
    expect(call("watch_pull_request", { url: "https://github.com/me/other/pull/7" }).isError).toBe(true);
    expect(saved(home)).toEqual([]);
    expect(call("watch_pull_request", { url: pr().url }).structuredContent).toMatchObject({
      number: 7,
      watching: true,
      wasWatching: false,
    });
    expect(call("watch_pull_request", { number: 7 }).structuredContent).toMatchObject({
      watching: true,
      wasWatching: true,
    });
    expect(saved(home)).toHaveLength(1);
    expect(call("unwatch_pull_request", { number: 7 }).structuredContent).toMatchObject({
      watching: false,
      wasWatching: true,
    });
    expect(saved(home)).toEqual([]);
    expect(await invoke(app.page, "forge_links", { id: "a" })).toEqual([
      expect.objectContaining({ kind: "pr", number: 7, watching: false }),
    ]);
    const url = "https://github.com/me/api/issues/12";
    const region = await openPage(app);
    const linked = region.getByRole("list", { name: "Linked pull requests and issues" });
    await expect(linked).toContainText("PR #7");
    for (const target of [
      { key: "12", threadId: "other" },
      { key: "12", projectId: "outside" },
      { url, key: "9" },
      { url: pr().url },
      { url: "https://github.com/other/api/issues/12" },
      { key: "0" },
    ]) {
      expect(call("link_issue", target).isError).toBe(true);
    }
    expect(call("list_thread_issues", {}).structuredContent).toEqual({ issues: [] });
    expect(call("link_issue", { url }).structuredContent).toMatchObject({ key: "12", url, alreadyLinked: false });
    await expect(linked).toContainText("Issue #12 Keep alignment");
    expect(call("link_issue", { key: "12" }).structuredContent).toMatchObject({ alreadyLinked: true });
    expect(call("list_thread_issues", { threadId: "a" }).structuredContent.issues).toEqual([
      expect.objectContaining({ key: "12", displayKey: "#12", source: "agent", title: "Keep alignment", url }),
    ]);
    expect(await invoke(app.page, "forge_links", { id: "a" })).toContainEqual(
      expect.objectContaining({ kind: "issue", number: 12 }),
    );
    const changeRemote = (repository: string) =>
      execFileSync("git", ["remote", "set-url", "origin", `https://github.com/me/${repository}.git`], { cwd: home });
    changeRemote("another");
    expect(await invoke(app.page, "forge_links", { id: "a" })).toContainEqual(
      expect.objectContaining({
        kind: "issue",
        number: 12,
        title: "Keep alignment",
        error: expect.stringContaining("different remote"),
      }),
    );
    expect(call("unlink_issue", { key: "12" }).isError).toBe(true);
    changeRemote("api");
    expect(call("unlink_issue", { key: "12" }).structuredContent).toMatchObject({ wasLinked: true });
    await expect(linked).not.toContainText("Issue #12");
    expect(call("unlink_issue", { url }).structuredContent).toMatchObject({ wasLinked: false });
    await invoke(app.page, "link_session", { id: "a", kind: "issues", number: 12 });
    expect(call("list_thread_issues", {}).structuredContent.issues).toEqual([
      expect.objectContaining({ source: "manual", key: "12" }),
    ]);
    await invoke(app.page, "unlink_session", { id: "a", kind: "issues", number: 12 });
    expect(call("list_thread_issues", {}).structuredContent).toEqual({ issues: [] });
    const bin = join(home, "bin");
    const gitlabUrl = "https://gitlab.com/group/sub/api/-/issues/12";
    const forgejoApi =
      "api --host https://codeberg.org --method GET https://codeberg.org/api/v1/repos/me/api/issues/12";
    const responses: [string, unknown][] = [
      ...ANSWERS,
      ["api projects/:id/issues/12", { iid: 12, title: "Nested project", web_url: gitlabUrl, state: "opened" }],
      [forgejoApi, { number: 12, title: "Forgejo link", state: "open" }],
      [forgejoApi + "/comments", []],
    ];
    responses.forEach(([, value], index) => writeFileSync(join(bin, "answer-" + index), JSON.stringify(value)));
    writeFileSync(join(bin, "commands"), responses.map(([key]) => key).join("\n"));
    for (const [tool, remote, issueUrl, title] of [
      ["glab", "gitlab.com/group/sub/api", gitlabUrl, "Nested project"],
      ["gt", "codeberg.org/me/api", "https://codeberg.org/me/api/issues/12", "Forgejo link"],
    ]) {
      copyFileSync(join(bin, ghName), join(bin, tool + (process.platform === "win32" ? ".exe" : "")));
      execFileSync("git", ["remote", "set-url", "origin", `https://${remote}.git`], { cwd: home });
      expect(call("link_issue", { url: issueUrl }).structuredContent).toMatchObject({
        alreadyLinked: false,
        url: issueUrl,
      });
      expect(call("list_thread_issues", {}).structuredContent.issues).toEqual([expect.objectContaining({ title })]);
      expect(call("unlink_issue", { key: "12" }).structuredContent).toMatchObject({ wasLinked: true });
    }
    changeRemote("api");
    writeFileSync(settings, JSON.stringify({ trusted_projects: [] }));
    expect(call("link_issue", { url }).isError).toBe(true);
    expect(call("watch_pull_request", { number: 7 }).isError).toBe(true);
    expect(saved(home)).toEqual([]);
  } finally {
    await app.quit();
  }
});
