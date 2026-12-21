// The project script editor through the packaged commands, against real, isolated Git repositories under a home of
// the test's own. Not run on the machine that wrote it (see plans/ade-t3-evidence/project-settings.md): it needs the
// built app with the four project_settings_* commands registered.
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, readdirSync, realpathSync, symlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, invoke, newHome, seedIndex, test, type Launch } from "./app";

type Snapshot = {
  revision: string;
  scripts: { id: string; name: string; command: string; source: string; approval: { approved: boolean } }[];
  write_blocked: string | null;
};
type Preview = {
  token: string;
  file: string;
  unchanged: boolean;
  needs_acknowledgement: boolean;
  diff: { kind: string; text: string }[];
};

const script = {
  name: "Test",
  command: "echo ok > ran.txt",
  icon: "play",
  run_on_worktree_create: false,
  wait_for_setup: false,
  run_on_settle: false,
  stop_on_settle: false,
  preview_url: null,
  auto_open_preview: false,
};

function git(cwd: string, ...args: string[]) {
  return execFileSync("git", args, { cwd, encoding: "utf8" }).trim();
}

/** A repository with one session in it; the page names the session, Rust finds the folder. */
async function fixture(launch: Launch, files: Record<string, string> = {}) {
  const home = newHome();
  const repo = join(realpathSync(home), "repo");
  mkdirSync(repo);
  git(repo, "init", "-q", "-b", "main");
  git(repo, "config", "user.email", "t@example.com");
  git(repo, "config", "user.name", "t");
  writeFileSync(join(repo, "README.md"), "hello\n");
  for (const [name, text] of Object.entries(files)) writeFileSync(join(repo, name), text);
  git(repo, "add", ".");
  git(repo, "commit", "-q", "-m", "first");
  seedIndex(home, [{ id: "a", title: "A", cwd: repo, updated: 1, command: [] }]);
  const app = await launch(home);
  const target = { session: "a" };
  const read = () => invoke(app.page, "project_settings_read", { target }) as Promise<Snapshot>;
  const preview = (revision: string, change: unknown) =>
    invoke(app.page, "project_settings_preview", { target, revision, change }) as Promise<Preview>;
  const apply = (token: string, acknowledged = false) =>
    invoke(app.page, "project_settings_apply", { target, token, acknowledged }) as Promise<Snapshot>;
  return { home, repo, app, page: app.page as Page, read, preview, apply, target };
}

test("adding an action writes only after the review, and never runs or approves it", async ({ launch }) => {
  const f = await fixture(launch, { "t3.json": '{\n  "keep": {"b": 1, "a": 2},\n  "scripts": []\n}\n' });
  const before = readFileSync(join(f.repo, "t3.json"), "utf8");
  const snapshot = await f.read();
  // Auto-run is the case that requires approval. A manual-only script has no standing approval field.
  const review = await f.preview(snapshot.revision, {
    kind: "add",
    script: { ...script, run_on_worktree_create: true },
  });
  // The review wrote nothing.
  expect(readFileSync(join(f.repo, "t3.json"), "utf8")).toBe(before);
  expect(review.diff.some((line) => line.kind === "add")).toBe(true);
  const after = await f.apply(review.token);
  expect(after.scripts.map((s) => s.name)).toContain("Test");
  const written = readFileSync(join(f.repo, "t3.json"), "utf8");
  // Unknown keys and their order survive; the script is in.
  expect(written.indexOf('"keep"')).toBeLessThan(written.indexOf('"scripts"'));
  expect(written).toContain('"b": 1');
  expect(JSON.parse(written).scripts[0].command).toBe(script.command);
  // Saving is not running, and not approving.
  expect(existsSync(join(f.repo, "ran.txt"))).toBe(false);
  expect(after.scripts.find((s) => s.name === "Test")!.approval.approved).toBe(false);
  await f.app.quit();
});

test("a review token is single use", async ({ launch }) => {
  const f = await fixture(launch);
  const review = await f.preview((await f.read()).revision, { kind: "add", script });
  await f.apply(review.token);
  await expect(f.apply(review.token)).rejects.toThrow();
  expect(JSON.parse(readFileSync(join(f.repo, "t3.json"), "utf8")).scripts).toHaveLength(1);
  await f.app.quit();
});

test("a file that changed after the review is not overwritten", async ({ launch }) => {
  const f = await fixture(launch, { "t3.json": '{"scripts": []}\n' });
  const review = await f.preview((await f.read()).revision, { kind: "add", script });
  const theirs = '{"scripts": [], "other": true}\n';
  writeFileSync(join(f.repo, "t3.json"), theirs);
  await expect(f.apply(review.token)).rejects.toThrow(/changed/i);
  expect(readFileSync(join(f.repo, "t3.json"), "utf8")).toBe(theirs);
  await f.app.quit();
});

test("a stale revision is refused at the review", async ({ launch }) => {
  const f = await fixture(launch, { "t3.json": '{"scripts": []}\n' });
  const { revision } = await f.read();
  writeFileSync(join(f.repo, "t3.json"), '{"scripts": [], "x": 1}\n');
  await expect(f.preview(revision, { kind: "add", script })).rejects.toThrow(/changed/i);
  await f.app.quit();
});

test("deleting needs the acknowledgement, and then removes only that action", async ({ launch }) => {
  const keep = { name: "Keep", command: "true" };
  const f = await fixture(launch, {
    "t3.json": JSON.stringify({ scripts: [{ name: "Clean", command: "rm -rf dist" }, keep] }, null, 2) + "\n",
  });
  const snapshot = await f.read();
  const id = snapshot.scripts.find((s) => s.name === "Clean")!.id;
  const review = await f.preview(snapshot.revision, { kind: "delete", id });
  expect(review.needs_acknowledgement).toBe(true);
  await expect(f.apply(review.token, false)).rejects.toThrow();
  expect(readFileSync(join(f.repo, "t3.json"), "utf8")).toContain("Clean");
  // A refused apply keeps the review: the same token goes through with the yes.
  const after = await f.apply(review.token, true);
  expect(after.scripts.map((s) => s.name)).toEqual(["Keep"]);
  await f.app.quit();
});

test("a symlinked t3.json is never written through", async ({ launch }) => {
  const home = newHome();
  const outside = join(realpathSync(home), "outside.json");
  writeFileSync(outside, '{"scripts": []}\n');
  const repo = join(realpathSync(home), "repo");
  mkdirSync(repo);
  git(repo, "init", "-q", "-b", "main");
  symlinkSync(outside, join(repo, "t3.json"));
  seedIndex(home, [{ id: "a", title: "A", cwd: repo, updated: 1, command: [] }]);
  const app = await launch(home);
  const target = { session: "a" };
  const snapshot = (await invoke(app.page, "project_settings_read", { target })) as Snapshot;
  expect(snapshot.write_blocked).toBeTruthy();
  await expect(
    invoke(app.page, "project_settings_preview", {
      target,
      revision: snapshot.revision,
      change: { kind: "add", script },
    }),
  ).rejects.toThrow();
  expect(readFileSync(outside, "utf8")).toBe('{"scripts": []}\n');
  await app.quit();
});

test("broken JSON is reported and left alone", async ({ launch }) => {
  const f = await fixture(launch, { "t3.json": '{"scripts": [' });
  const snapshot = await f.read();
  expect(snapshot.write_blocked).toBeTruthy();
  await expect(f.preview(snapshot.revision, { kind: "add", script })).rejects.toThrow();
  expect(readFileSync(join(f.repo, "t3.json"), "utf8")).toBe('{"scripts": [');
  // No temp file is left behind either.
  expect(readdirSync(f.repo).filter((name) => name.includes(".tmp"))).toEqual([]);
  await f.app.quit();
});

test("a session id that is not one is refused, and no path from the page is used", async ({ launch }) => {
  const f = await fixture(launch);
  for (const session of ["../a", "nope", "a/../a"]) {
    await expect(invoke(f.page, "project_settings_read", { target: { session } })).rejects.toThrow();
  }
  await expect(invoke(f.page, "project_settings_read", { target: { project: "/etc" } })).rejects.toThrow();
  await f.app.quit();
});
