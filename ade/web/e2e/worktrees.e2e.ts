// The packaged worktree commands against real, isolated Git repositories.
import type { Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, test as base } from "./app";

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
      rmSync(home, { recursive: true, force: true, maxRetries: 5 });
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
