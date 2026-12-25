// The packaged worktree commands against real, isolated Git repositories.
import type { Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, readdirSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, removeHome, seedIndex, show, test as base } from "./app";

type Done = {
  kind: "done";
  outcome: {
    kind: string;
    worktree?: { path: string; branch: string };
    failure?: { exit_code: number | null; log: string | null };
    setup_failure?: { exit_code: number | null; log: string | null } | null;
    log?: string | null;
    cancelled?: { rolled_back: boolean };
  };
};
type Message = { job: string; seq: number; event: { kind: string } };

const test = base.extend<{ project: { home: string; repo: string } }>({
  // oxlint-disable-next-line no-empty-pattern
  project: async ({}, use) => {
    const home = newHome();
    const repo = join(realpathSync(home), "repo");
    mkdirSync(repo);
    git(repo, "init", "-q", "-b", "main");
    git(repo, "config", "user.email", "t@example.com");
    git(repo, "config", "user.name", "t");
    writeFileSync(join(repo, "README.md"), "hello\n");
    git(repo, "add", ".");
    git(repo, "commit", "-q", "-m", "first");
    try {
      await use({ home, repo });
    } finally {
      removeHome(home);
    }
  },
});

function git(cwd: string, ...args: string[]) {
  return execFileSync("git", args, { cwd, encoding: "utf8" }).trim();
}

function setup(repo: string, script: string) {
  writeFileSync(join(repo, "agent.json"), JSON.stringify({ scripts: { setup: script } }));
  git(repo, "add", "agent.json");
  git(repo, "commit", "-q", "-m", "scripts");
}

const newPick = { mode: "new", start_from: "main", prefix: null, repositories: [] };

/** Starts a creation and waits for its last event; the events are what the panel would have shown. */
async function create(
  app: Page,
  repo: string,
  id: string,
  consent: string | null,
  onStart?: (job: string) => Promise<void>,
) {
  const { job } = (await invoke(app, "worktree_job_start", { project: repo, pick: newPick, id, consent })) as {
    job: string;
  };
  await onStart?.(job);
  let events: Message[] = [];
  await expect
    .poll(async () => {
      events = (await invoke(app, "worktree_job_events", { job, since: 0 })) as Message[];
      return events.some((message) => message.event.kind === "done");
    })
    .toBe(true);
  const done = events.find((message) => message.event.kind === "done")!.event as unknown as Done;
  return { job, events, outcome: done.outcome };
}

test("a folder that is not a repository offers Local only, and a repository offers all three", async ({
  launch,
  project,
}) => {
  const { page: app } = await launch(project.home);
  const plain = join(project.home, "plain");
  mkdirSync(plain);
  expect(((await invoke(app, "worktree_options", { project: plain })) as { modes: string[] }).modes).toEqual(["local"]);
  expect(((await invoke(app, "worktree_options", { project: project.repo })) as { modes: string[] }).modes).toEqual([
    "local",
    "new",
  ]);
  const existing = join(realpathSync(project.home), "existing");
  git(project.repo, "worktree", "add", "-q", "-b", "existing", existing, "main");
  const options = (await invoke(app, "worktree_options", { project: project.repo })) as {
    modes: string[];
    refs: { name: string }[];
    start_from: string;
  };
  expect(options.modes).toEqual(["local", "new", "existing"]);
  expect(options.refs.map((ref) => ref.name)).toContain("main");
  expect(options.start_from).toBe("main");
});

test("a plan writes nothing and names the branch, the folder and the script that needs approval", async ({
  launch,
  project,
}) => {
  setup(project.repo, "echo hi > setup.out");
  const { page: app } = await launch(project.home);
  const plan = (await invoke(app, "worktree_plan", { project: project.repo, pick: newPick, id: "plan1" })) as {
    branch: string;
    path: string;
    setup: { script: string; approved: boolean } | null;
    problems: string[];
  };
  expect(plan.problems).toEqual([]);
  expect(plan.branch).toMatch(/plan1$/);
  expect(plan.setup).toMatchObject({ script: "echo hi > setup.out", approved: false });
  expect(existsSync(plan.path)).toBe(false);
  expect(git(project.repo, "branch", "--list")).not.toContain("plan1");
});

test("an id that would become a path or a branch is refused", async ({ launch, project }) => {
  const { page: app } = await launch(project.home);
  await expect(
    invoke(app, "worktree_job_start", { project: project.repo, pick: newPick, id: "../evil", consent: null }),
  ).rejects.toThrow(/not a valid session id/);
  await expect(invoke(app, "worktree_job_log", { job: "../../etc/passwd", offset: 0 })).rejects.toBeTruthy();
});

test("without consent the script is not run; with the exact text it is, and the log is kept", async ({
  launch,
  project,
}) => {
  setup(project.repo, "echo ran > setup.out");
  const { page: app } = await launch(project.home);
  const skipped = await create(app, project.repo, "skip1", null);
  expect(skipped.outcome.kind).toBe("created");
  expect(existsSync(join(skipped.outcome.worktree!.path, "setup.out"))).toBe(false);

  const approved = await create(app, project.repo, "run1", "echo ran > setup.out");
  expect(approved.outcome.kind).toBe("created");
  expect(readFileSync(join(approved.outcome.worktree!.path, "setup.out"), "utf8")).toBe("ran\n");
  expect(approved.events.map((message) => message.seq)).toEqual(approved.events.map((_, index) => index));
});

test("a consent for other text than the file holds does not run it", async ({ launch, project }) => {
  setup(project.repo, "echo real > setup.out");
  const { page: app } = await launch(project.home);
  const request = { project: project.repo, pick: newPick, id: "other1" };
  const planned = (await invoke(app, "worktree_plan", request)) as { path: string };
  const before = git(project.repo, "worktree", "list", "--porcelain");
  await expect(
    invoke(app, "worktree_job_start", { ...request, consent: "echo something else > setup.out" }),
  ).rejects.toThrow(/setup script changed/i);
  expect(existsSync(join(planned.path, "setup.out"))).toBe(false);
  expect(existsSync(planned.path)).toBe(false);
  expect(git(project.repo, "worktree", "list", "--porcelain")).toBe(before);
  expect(git(project.repo, "branch", "--list")).not.toContain("other1");
  expect(await invoke(app, "worktree_jobs", {})).toEqual([]);
});

test("a failing script reports its exit code and log, and keeps the worktree", async ({ launch, project }) => {
  setup(project.repo, "echo about to fail; exit 3");
  const { page: app } = await launch(project.home);
  const result = await create(app, project.repo, "fail1", "echo about to fail; exit 3");
  expect(result.outcome.kind).toBe("created");
  expect(result.outcome.setup_failure?.exit_code).toBe(3);
  const log = result.outcome.setup_failure?.log;
  expect(log).toBeTruthy();
  expect(readFileSync(log!, "utf8")).toContain("about to fail");
  expect(existsSync(result.outcome.worktree!.path)).toBe(true);
});

test("cancelling a running script stops it and removes what it made", async ({ launch, project }) => {
  setup(project.repo, "sleep 60");
  const { page: app } = await launch(project.home);
  const started = Date.now();
  const result = await create(app, project.repo, "cancel1", "sleep 60", async (job) => {
    await expect
      .poll(async () =>
        ((await invoke(app, "worktree_job_events", { job, since: 0 })) as Message[]).some(
          (message) => message.event.kind === "ready",
        ),
      )
      .toBe(true);
    expect(await invoke(app, "worktree_job_cancel", { job })).toBe(true);
  });
  expect(Date.now() - started).toBeLessThan(30_000);
  expect(result.outcome.kind).toBe("cancelled");
  expect(result.outcome.cancelled?.rolled_back).toBe(true);
  expect(git(project.repo, "worktree", "list")).not.toContain("cancel1");
  expect(git(project.repo, "branch", "--list")).not.toContain("cancel1");
});

test("a worktree with unsaved work is only removed after the list of what is lost is confirmed", async ({
  launch,
  project,
}) => {
  const { page: app } = await launch(project.home);
  const made = await create(app, project.repo, "remove1", null);
  const path = made.outcome.worktree!.path;
  writeFileSync(join(path, "notes.txt"), "mine\n");
  const entries = (await invoke(app, "worktree_inventory", { project: project.repo })) as {
    path: string;
    kind: string;
  }[];
  // git worktree list resolves symlinks, including /tmp on macOS, while the app preserves the user's HOME.
  expect(entries.map((entry) => realpathSync(entry.path))).toContain(realpathSync(path));
  expect(entries.find((entry) => realpathSync(entry.path) === realpathSync(path))?.kind).toBe("orphan");

  const first = (await invoke(app, "worktree_remove", {
    project: project.repo,
    path,
    confirmed: [],
    consent: null,
  })) as { removed: boolean; confirm: string[] };
  expect(first.removed).toBe(false);
  expect(first.confirm.join("\n")).toContain("notes.txt");
  expect(existsSync(join(path, "notes.txt"))).toBe(true);

  const second = (await invoke(app, "worktree_remove", {
    project: project.repo,
    path,
    confirmed: first.confirm,
    consent: null,
  })) as { removed: boolean };
  expect(second.removed).toBe(true);
  expect(existsSync(path)).toBe(false);
});

test("a folder that vanished is forgotten without deleting anything else", async ({ launch, project }) => {
  const { page: app } = await launch(project.home);
  const made = await create(app, project.repo, "gone1", null);
  rmSync(made.outcome.worktree!.path, { recursive: true, force: true });
  const pruned = (await invoke(app, "worktree_prune", { project: project.repo })) as { entries: number };
  expect(pruned.entries).toBeGreaterThanOrEqual(1);
  expect(git(project.repo, "worktree", "list")).not.toContain("gone1");
  expect(existsSync(join(project.repo, "README.md"))).toBe(true);
});

test("an approval covers exactly the text it was given for, and revoking asks again", async ({ launch, project }) => {
  setup(project.repo, "echo a");
  const { page: app } = await launch(project.home);
  await invoke(app, "worktree_approve", { project: project.repo, script: "echo a" });
  let scripts = (await invoke(app, "worktree_approvals", { project: project.repo })) as {
    script: string;
    approved: boolean;
  }[];
  expect(scripts.find((script) => script.script === "echo a")?.approved).toBe(true);
  await expect(
    invoke(app, "worktree_approve", { project: project.repo, script: "echo not in the file" }),
  ).rejects.toBeTruthy();
  expect(await invoke(app, "worktree_revoke", { project: project.repo, script: "echo a" })).toBe(true);
  scripts = (await invoke(app, "worktree_approvals", { project: project.repo })) as typeof scripts;
  expect(scripts.find((script) => script.script === "echo a")?.approved).toBe(false);
});

test("BAR-17 while cleanup holds a linked worktree the menu and a stale action both refuse it", async ({
  launch,
  project,
}) => {
  test.skip(process.platform === "win32", "Uses a POSIX cleanup script.");
  const { home, repo } = project;
  const marker = join(home, "cleanup-started"),
    release = join(home, "cleanup-done");
  const cleanup =
    'touch "$HOME/cleanup-started"; for i in 1 2 3 4 5 6 7 8 9 10 11 12; do test -f "$HOME/cleanup-done" && break; sleep 1; done';
  writeFileSync(join(repo, "agent.json"), JSON.stringify({ scripts: { cleanup } }));
  git(repo, "add", "agent.json");
  git(repo, "commit", "-qm", "test cleanup");
  const first = await launch(home);
  const made = await create(first.page, repo, "bar17", null);
  const { path, branch } = made.outcome.worktree!;
  await invoke(first.page, "worktree_approve", { project: repo, script: cleanup });
  await first.quit();
  seedIndex(home, [
    { id: "a", cwd: path, project: repo, title: "On branch", command: [], updated: 1, section: "settled" },
  ]);
  const app = await launch(home);
  const { page } = app;
  const header = page.getByRole("button", { name: /^Thread actions for / });
  const action = page.getByRole("menuitem", { name: "New thread on " + branch, exact: true });
  await header.click();
  await expect(action).toBeVisible();
  // The kit's menu ignores an Escape in its first frames.
  await expect(async () => {
    await page.keyboard.press("Escape");
    await expect(action).toHaveCount(0, { timeout: 500 });
  }).toPass();
  const rules = { settled_days: 0, inactive_days: null, merged: false, keep: "uncommitted" };
  const reviewed = (await invoke(page, "worktree_sweep", { project: repo, rules, apply: false })) as {
    confirmation: string | null;
  }[];
  expect(reviewed[0]?.confirmation).toBeTruthy();
  const sweep = invoke(page, "worktree_sweep", {
    project: repo,
    rules,
    apply: true,
    confirmed: [reviewed[0]?.confirmation],
  });
  try {
    await expect.poll(() => existsSync(marker)).toBe(true);
    expect(git(path, "branch", "--show-current")).toBe(branch);
    await header.click();
    await expect(page.getByRole("menuitem", { name: "Find in thread" })).toBeVisible();
    expect(await invoke(page, "can_start_session_on_branch", { source: "a", branch })).toBe(false);
    await expect(action).toHaveCount(0);
    await expect(invoke(page, "start_session_on_branch", { source: "a", branch })).rejects.toThrow(
      /missing|removed|changed/,
    );
  } finally {
    writeFileSync(release, "done");
    await sweep;
  }
  expect(existsSync(path)).toBe(false);
  await app.quit();
});

test("PRJ-21: removing a checkout closes an idle agent in a nested project", async ({ launch, project }) => {
  test.skip(process.platform === "win32", "Uses a POSIX process marker.");
  const app = await launch(project.home);
  const { page } = app;
  const made = await create(page, project.repo, "nested1", null);
  const path = made.outcome.worktree!.path;
  const cwd = join(path, "nested");
  mkdirSync(cwd);
  const marker = join(project.home, "nested-agent.pid");
  const command = ["/bin/sh", "-c", 'echo $$ > "$1"; exec "$2" --fake-agent', "agent", marker, process.env.ADE_APP!];
  const id = await invoke(page, "start_session", { command, cwd });
  await invoke(page, "warm_session", { id });
  const pid = Number(readFileSync(marker, "utf8").trim());
  expect(pid).toBeGreaterThan(1);
  const alive = () => {
    try {
      process.kill(pid, 0);
      return true;
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code === "ESRCH") return false;
      throw error;
    }
  };
  expect(alive()).toBe(true);
  const remove = async (confirmed: string[]) =>
    (await invoke(page, "worktree_remove", { project: project.repo, path, confirmed, consent: null })) as {
      removed: boolean;
      confirm: string[];
    };
  const first = await remove([]);
  if (!first.removed) expect((await remove(first.confirm)).removed).toBe(true);
  expect(existsSync(path)).toBe(false);
  await expect.poll(alive, { timeout: 10000 }).toBe(false);
  await app.quit();
});

test("PRJ-20: review and recheck explicitly selected worktrees while preserving unrelated files", async ({
  launch,
  project,
}) => {
  test.setTimeout(120000);
  const { home, repo } = project;
  const boot = await launch(home);
  const folders: Record<string, string> = {};
  for (const name of ["chosen", "late", "other", "dirty", "orphan", "shared", "active"]) {
    const made = await create(boot.page, repo, name, null);
    folders[name] = made.outcome.worktree!.path;
  }
  await boot.quit();
  const foreign = join(realpathSync(home), "foreign");
  git(repo, "worktree", "add", "-q", "-b", "manual", foreign);
  writeFileSync(join(folders.dirty!, "note.txt"), "secret");
  seedIndex(home, [
    ...["chosen", "late", "other", "dirty", "shared", "active", "shared2"].map((id) => ({
      id,
      cwd: folders[id === "shared2" ? "shared" : id]!,
      project: repo,
      title: id,
      command: [],
      updated: 1,
      section: id === "active" ? "active" : "settled",
    })),
    { id: "main", title: "Main", cwd: repo, updated: 20, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
  const app = await launch(home);
  const { page } = app;
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "main");
  await expect(
    invoke(page, "worktree_sweep", {
      project: repo,
      rules: { settled_days: 0, inactive_days: null, merged: true, keep: "any_local" },
      apply: true,
    }),
  ).rejects.toThrow(/select worktrees/);
  await page.getByRole("button", { name: "Projects", exact: true }).click();
  await page.getByText("Worktrees and script approvals", { exact: true }).click();
  const start = page.getByRole("button", { name: "Delete now…" });
  await start.click();
  const review = page.getByRole("dialog", { name: "Review worktrees" });
  await expect(review.getByRole("checkbox")).toHaveCount(3, { timeout: 20000 });
  await expect(review.getByRole("button", { name: /Review selected/ })).toBeDisabled();
  await review.getByRole("checkbox", { name: folders.chosen!, exact: true }).check();
  await review.getByRole("button", { name: /Review selected/ }).click();
  const confirm = page.getByRole("dialog", { name: "Delete selected worktrees?" });
  await confirm.getByRole("button", { name: "Cancel" }).click();
  expect(existsSync(folders.chosen!)).toBe(true);
  await start.click();
  for (const path of [folders.chosen!, folders.late!])
    await review.getByRole("checkbox", { name: path, exact: true }).check();
  await review.getByRole("button", { name: /Review selected/ }).click();
  writeFileSync(join(folders.late!, "late.txt"), "after review");
  await confirm.getByRole("button", { name: "Delete selected" }).click();
  const report = page.getByRole("dialog", { name: "Cleanup report" });
  await expect(report.getByRole("status")).toContainText("Removed 1 · Kept 6 · Failed 0 · Orphaned 1", {
    timeout: 20000,
  });
  expect(existsSync(folders.chosen!)).toBe(false);
  for (const [name, path] of Object.entries(folders))
    if (name !== "chosen") expect(existsSync(join(path, ".git"))).toBe(true);
  expect(existsSync(join(foreign, ".git"))).toBe(true);
  expect(readFileSync(join(folders.late!, "late.txt"), "utf8")).toBe("after review");
  expect(readFileSync(join(folders.dirty!, "note.txt"), "utf8")).toBe("secret");
  await app.quit();
});

test("PRJ-07: tracked branch, relocation and a diff and cleanup preview in the old worktree after restart", async ({
  launch,
  project,
}) => {
  const { home, repo } = project;
  const root = realpathSync(home),
    first = join(root, "first location"),
    second = join(root, "next location");
  const remote = join(root, "origin.git");
  git(repo, "init", "--bare", "-q", remote);
  git(repo, "remote", "add", "origin", remote);
  git(repo, "push", "-q", "origin", "main:other");
  git(repo, "branch", "--set-upstream-to=origin/other", "main");
  writeFileSync(join(repo, "README.md"), "local only");
  git(repo, "commit", "-qam", "local only");
  writeFileSync(join(repo, "agent.json"), JSON.stringify({ worktreesDirectory: join(root, "untrusted") }));
  const app = await launch(home);
  const options = () => invoke(app.page, "worktree_options", { project: repo });
  expect(await options()).toMatchObject({ default_mode: "local", start_from: "main" });
  writeFileSync(join(repo, "t3.json"), JSON.stringify({ defaultThreadEnvMode: "worktree" }));
  const setPath = (typed: string, project: string | null = null) =>
    invoke(app.page, "set_setting_text", { project, path: ["worktreesDirectory"], typed });
  await expect(setPath("relative")).rejects.toThrow();
  await expect(setPath(first, repo)).rejects.toThrow();
  await setPath(first);
  await invoke(app.page, "set_setting", { project: repo, path: ["newWorktreesStartFromOrigin"], value: true });
  expect(await options()).toMatchObject({ default_mode: "new", start_from: "origin/other" });
  const made = await create(app.page, repo, "oldlocation", null);
  const path = join(first, "repo", "oldlocation");
  expect(made.outcome.worktree?.path).toEqual(path);
  expect(git(path, "rev-parse", "HEAD")).toEqual(git(repo, "rev-parse", "origin/other"));
  mkdirSync(second);
  await setPath(second);
  expect(await invoke(app.page, "worktree_plan", { project: repo, pick: newPick, id: "afterchange" })).toMatchObject({
    path: join(second, "repo", "afterchange"),
  });
  await app.quit();
  expect(
    JSON.parse(readFileSync(join(home, ".agents", "app", "settings.json"), "utf8")).previousWorktreesDirectories,
  ).toEqual([first]);
  seedIndex(home, [
    { id: "oldlocation", cwd: path, project: repo, title: "Old", command: [], updated: 1, section: "settled" },
  ]);
  const restarted = await launch(home);
  const { page } = restarted;
  const preview = () =>
    invoke(page, "worktree_sweep", {
      project: repo,
      rules: { settled_days: 0, inactive_days: null, merged: false, keep: "uncommitted" },
      apply: false,
    }) as Promise<{ confirmation: string | null; path: string }[]>;
  expect((await preview()).find((row) => row.path === path)?.confirmation).toBeTruthy();
  writeFileSync(join(path, "README.md"), "local edit");
  const diff = await invoke(page, "review_snapshot", {
    id: "oldlocation",
    scope: { kind: "uncommitted" },
    checkout: null,
    ignoreWhitespace: false,
  });
  expect(JSON.stringify(diff)).toContain("README.md");
  expect((await preview()).find((row) => row.path === path)?.confirmation).toBeNull();
  expect(readFileSync(join(path, "README.md"), "utf8")).toEqual("local edit");
  await restarted.quit();
});

test("worktreeLayout approvals bind exact bytes and operation before any project command", async ({
  project,
  launch,
}) => {
  test.skip(process.platform === "win32", "POSIX shell fixture");
  const { repo } = project;
  const script =
    'test "$PWD" = "$T3_PROJECT_ROOT" && test "$T3_WORKTREE_PROJECT_PATH" = "$T3_WORKTREE_ROOT" && test "$T3_WORKTREE_REPOSITORIES" = "." && git worktree add -q -b "$T3_WORKTREE_BRANCH" "$T3_WORKTREE_PROJECT_PATH" "$T3_WORKTREE_BASE" && echo "$T3_WORKTREE_BRANCH" > action';
  const remove = "echo removed > removal";
  const config = (text: string) =>
    writeFileSync(join(repo, "t3.json"), JSON.stringify({ worktreeLayout: { create: text, remove } }));
  config(script);
  const { page } = await launch(project.home);
  const approve = (kind: string, text: string) =>
    invoke(page, "worktree_approve", { project: repo, kind, script: text });
  const status = async () =>
    ((await invoke(page, "worktree_approvals", { project: repo })) as { approved: boolean }[]).map((s) => s.approved);
  expect(await status()).toEqual([false, false]);
  const before = await invoke(page, "sessions", {});
  await expect(create(page, repo, "blocked", null)).rejects.toThrow(/worktreeLayout.create/);
  await expect(invoke(page, "start_in_worktree", { project: repo, consent: null, prHead: null })).rejects.toThrow(
    /worktreeLayout.create/,
  );
  expect(await invoke(page, "sessions", {})).toEqual(before);
  expect(existsSync(join(repo, "action"))).toBe(false);
  await approve("worktreeLayout.create", script);
  expect(await status()).toEqual([true, false]);
  config(script + " ");
  await expect(approve("worktreeLayout.create", script)).rejects.toThrow(/changed/);
  expect(await status()).toEqual([false, false]);
  await expect(create(page, repo, "modified", null)).rejects.toThrow(/worktreeLayout.create/);
  expect(existsSync(join(repo, "action"))).toBe(false);
  config(script);
  const result = await create(page, repo, "safe", null);
  expect(result.outcome.kind).toBe("created");
  const path = result.outcome.worktree!.path;
  expect(readFileSync(join(repo, "action"), "utf8").trim()).toBe(result.outcome.worktree!.branch);
  const discard = () => invoke(page, "worktree_remove", { project: repo, path, confirmed: [], consent: null });
  await expect(discard()).rejects.toThrow(/worktreeLayout.remove/);
  expect(existsSync(join(repo, "removal"))).toBe(false);
  await approve("worktreeLayout.remove", remove);
  await discard();
  expect(existsSync(path)).toBe(false);
  expect(readFileSync(join(repo, "removal"), "utf8").trim()).toBe("removed");
  await invoke(page, "worktree_revoke", { project: repo, kind: "worktreeLayout.create", script });
  expect(await status()).toEqual([false, true]);
});

test("PRJ-19: inherited and overridden cleanup rules select only proven candidates", async ({ launch, project }) => {
  test.setTimeout(120000);
  const { home, repo } = project;
  const boot = await launch(home);
  const folders: Record<string, string> = {};
  for (const id of ["settled", "active", "gone", "unowned"]) {
    const result = await create(boot.page, repo, id, null);
    folders[id] = result.outcome.worktree!.path;
  }
  await boot.quit();
  const bin = join(home, "fake-commands");
  mkdirSync(bin);
  execFileSync("rustc", ["e2e/fixtures/forge-gh.rs", "-o", join(bin, process.platform === "win32" ? "gh.exe" : "gh")]);
  writeFileSync(join(bin, "commands"), "pr view 42");
  const pr = (state: string) =>
    writeFileSync(
      join(bin, "answer-0"),
      JSON.stringify({ number: 42, title: "fixture", state, url: "https://github.com/me/api/pull/42" }),
    );
  pr("CLOSED");
  seedIndex(home, [
    ...["settled", "active", "gone"].map((id) => ({
      id,
      cwd: folders[id],
      project: repo,
      title: id,
      command: [],
      updated: 1,
      section: id === "active" ? "active" : "settled",
      links: id === "settled" ? [["pr", 42]] : [],
    })),
    { id: "main", title: "Main", cwd: repo, updated: 20, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
  const app = await launch(home, { PATH: bin + (process.platform === "win32" ? ";" : ":") + process.env.PATH });
  const { page } = app;
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "main");
  const save = (scope: string, settings: unknown) =>
    invoke(page, "worktree_cleanup_rules", { project: repo, scope, settings });
  const config = (extra: object) => ({
    mode: "custom",
    rules: {
      worktreeAfterDays: null,
      worktreeSettledAfterDays: null,
      worktreeUnchanged: false,
      worktreeOnMerge: false,
      worktreeOnDelete: false,
      worktreeKeepWhen: "any-local-files",
      ...extra,
    },
  });
  const review = async () =>
    (
      (await invoke(page, "worktree_sweep", {
        project: repo,
        rules: { settled_days: 0, inactive_days: null, merged: true, keep: "any_local" },
        apply: false,
      })) as { path: string; status: string }[]
    )
      .filter((row) => row.status === "eligible")
      .map((row) => realpathSync(row.path))
      .sort();
  const settled = realpathSync(folders.settled!);
  const gone = realpathSync(folders.gone!);
  const both = [settled, gone].sort();
  await save("environment", config({ worktreeAfterDays: 1 }));
  expect(await review()).toEqual(both);
  await expect(save("project", config({ worktreeAfterDays: 0 }))).rejects.toThrow(/3650/);
  await save("project", { mode: "off" });
  await expect(review()).rejects.toThrow(/off/);
  await save("project", null);
  expect(await review()).toEqual(both);
  await save("project", config({ worktreeSettledAfterDays: 0 }));
  expect(await review()).toEqual(both);
  await save("project", config({ worktreeUnchanged: true }));
  expect(await review()).toEqual(both);
  await save("project", config({ worktreeOnMerge: true }));
  expect(await review()).toEqual([]);
  pr("MERGED");
  expect(await review()).toEqual([settled]);
  await save("project", config({ worktreeOnDelete: true }));
  expect(await review()).toEqual([]);
  await invoke(page, "sidebar_views_delete", { ids: ["gone"] });
  expect(await review()).toEqual([gone]);
  await page.getByRole("button", { name: "Projects", exact: true }).click();
  await page.getByText("Worktrees and script approvals", { exact: true }).click();
  await page.getByText("Worktree cleanup rules", { exact: true }).click();
  await expect(page.getByLabel("Cleanup mode")).toHaveValue("custom");
  await expect(page.getByLabel("Last linked thread deleted")).toBeChecked();
  await page.getByLabel("Cleanup scope").selectOption("environment");
  await expect(page.getByRole("spinbutton", { name: "Inactive days" })).toHaveValue("1");
  await page.getByLabel("Cleanup scope").selectOption("project");
  await page.getByLabel("Cleanup mode").selectOption("off");
  await page.getByRole("button", { name: "Save cleanup rules" }).click();
  await expect(page.getByRole("button", { name: "Delete now…" })).toHaveCount(0);
  for (const folder of Object.values(folders)) expect(existsSync(join(folder, ".git"))).toBe(true);
  await app.quit();
});

test("PRJ-12: Labs controls a copy-on-write checkout and clears only its seed cache", async ({ launch, project }) => {
  test.skip(process.platform !== "darwin", "APFS clonefile is available only on macOS.");
  const { home, repo } = project;
  const cache = join(home, ".agents", "app", "worktree-checkout-cache");
  seedIndex(home, [
    { id: "main", title: "Main", cwd: repo, updated: 20, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
  const app = await launch(home);
  const { page } = app;
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "main");
  await show(page, "/settings/labs#fast-worktree-checkout");
  await page.getByRole("button", { name: "I understand", exact: true }).click();
  const toggle = page.getByRole("switch", { name: "Fast worktree checkout" });
  await expect(toggle).toBeEnabled();
  await expect(toggle).not.toBeChecked();
  const setting = () => invoke(page, "fast_worktree_checkout", { enabled: null });
  await toggle.click();
  await expect(toggle).toBeChecked();
  expect(await setting()).toMatchObject({ enabled: true });
  writeFileSync(join(repo, "README.md"), "private changes");
  const add = async (id: string, fast: boolean) => {
    const { events, outcome } = await create(page, repo, id, null);
    expect(outcome).toMatchObject({ kind: "created" });
    expect(JSON.stringify(events).includes("APFS copy-on-write")).toBe(fast);
    const path = outcome.worktree!.path;
    expect(readFileSync(join(path, "README.md"), "utf8")).toBe("hello\n");
    expect(git(path, "status", "--porcelain")).toBe("");
    return path;
  };
  const path = await add("seed1", true);
  expect(existsSync(cache)).toBe(true);
  writeFileSync(join(path, "README.md"), "edited copy");
  const path2 = await add("seed2", true);
  git(repo, "config", "core.sparseCheckout", "true");
  await add("sparsefallback", false);
  git(repo, "config", "core.sparseCheckout", "false");
  // Exercise an LFS attribute without using an external service or invoking a real LFS binary.
  git(repo, "config", "filter.lfs.process", "");
  git(repo, "config", "filter.lfs.smudge", "cat");
  git(repo, "config", "filter.lfs.clean", "cat");
  git(repo, "config", "filter.lfs.required", "false");
  writeFileSync(join(repo, ".gitattributes"), "*.md filter=lfs\n");
  git(repo, "add", "--", ".gitattributes");
  git(repo, "commit", "-qm", "Filter checkout");
  await add("lfsfallback", false);
  git(repo, "rm", "-q", "--", ".gitattributes");
  git(repo, "commit", "-qm", "No filter");
  await add("newtip", true);
  await toggle.click();
  await expect(toggle).not.toBeChecked();
  await expect.poll(() => existsSync(cache)).toBe(false);
  await add("nocache", false);
  expect(existsSync(cache)).toBe(false);
  expect(readFileSync(join(repo, "README.md"), "utf8")).toBe("private changes");
  expect(readFileSync(join(path, "README.md"), "utf8")).toBe("edited copy");
  expect(readFileSync(join(path2, "README.md"), "utf8")).toBe("hello\n");
  await app.quit();
});

test("PRJ-12: an altered seed falls back to Git and clearing leaves unrelated data alone", async ({
  launch,
  project,
}) => {
  test.skip(process.platform !== "darwin", "APFS requires macOS.");
  const { home, repo } = project;
  const app = await launch(home);
  const { page } = app;
  const cache = join(home, ".agents", "app", "worktree-checkout-cache");
  await invoke(page, "fast_worktree_checkout", { enabled: true });
  const first = await create(page, repo, "original", null);
  expect(first.outcome.kind).toBe("created");
  expect(JSON.stringify(first.events)).toContain("APFS copy-on-write");
  const [slot] = readdirSync(cache);
  const seed = join(cache, slot!, git(repo, "rev-parse", "HEAD"));
  const extra = join(seed, "untracked");
  for (const name of ["extra", "modified"]) {
    if (name === "extra") {
      writeFileSync(extra, "untracked file");
    } else {
      rmSync(extra);
      writeFileSync(join(seed, "README.md"), "not the commit");
    }
    const made = await create(page, repo, name, null);
    expect(made.outcome.kind).toBe("created");
    expect(JSON.stringify(made.events)).not.toContain("APFS copy-on-write");
    expect(existsSync(join(made.outcome.worktree!.path, "untracked"))).toBe(false);
    expect(readFileSync(join(made.outcome.worktree!.path, "README.md"), "utf8")).toBe("hello\n");
    expect(git(made.outcome.worktree!.path, "status", "--porcelain")).toBe("");
  }
  writeFileSync(join(cache, "leave-in-place"), "not part of the checkout cache");
  await invoke(page, "fast_worktree_checkout", { enabled: false });
  expect(readdirSync(cache)).toEqual(["leave-in-place"]);
  expect(readFileSync(join(cache, "leave-in-place"), "utf8")).toBe("not part of the checkout cache");
  expect(git(repo, "worktree", "list", "--porcelain").match(/^worktree /gm)).toHaveLength(4);
  await app.quit();
});

test("BAR-43: a clean Agent worktree is removed, an unrelated Git checkout survives", async ({ launch, project }) => {
  const { home, repo } = project;
  const boot = await launch(home);
  const { outcome } = await create(boot.page, repo, "owned", null);
  expect(outcome.kind).toBe("created");
  const { path, branch } = outcome.worktree!;
  await boot.quit();
  const external = join(home, "external");
  git(repo, "worktree", "add", "-q", "-b", "other", external, "main");
  const command = [process.env.ADE_APP!, "--fake-agent"];
  seedIndex(home, [
    { id: "main", title: "Main", cwd: repo, updated: 3, command },
    { id: "owned", title: "Owned", cwd: path, project: repo, updated: 2, command },
    { id: "other", title: "External", cwd: external, project: repo, updated: 1, command },
  ]);
  const { page, quit } = await launch(home);
  try {
    await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "main");
    const ids = ["owned", "other"];
    const confirmed = await invoke(page, "sidebar_views_delete_preview", { ids });
    expect(confirmed).toEqual([expect.objectContaining({ id: "owned", branch, risk: [], ignored: [] })]);
    expect(existsSync(path)).toBe(true);
    expect(await invoke(page, "sidebar_views_delete", { ids, confirmed })).toEqual(ids);
    expect(existsSync(path)).toBe(false);
    expect(git(repo, "branch", "--list", branch)).toBe("");
    expect(git(external, "branch", "--show-current")).toBe("other");
    expect(readFileSync(join(external, "README.md"), "utf8")).toBe("hello\n");
  } finally {
    await quit();
  }
});
