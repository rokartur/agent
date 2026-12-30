// The packaged worktree commands against real, isolated Git repositories.
import type { Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, removeHome, test as base } from "./app";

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
