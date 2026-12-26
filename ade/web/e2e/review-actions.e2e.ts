import type { Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, readFileSync, realpathSync, unlinkSync, writeFileSync } from "node:fs";
import { delimiter, join } from "node:path";
import { expect, invoke, newHome, readIndex, seedIndex, test } from "./app";
import { seedPrefs } from "./sidebar-helpers";

function fixture() {
  const home = newHome(),
    repo = join(realpathSync(home), "repo");
  mkdirSync(repo);
  const git = (...args: string[]) => execFileSync("git", args, { cwd: repo, encoding: "utf8" }).trim();
  git("init", "-q", "-b", "main");
  git("config", "user.name", "Test");
  git("config", "user.email", "test@example.invalid");
  writeFileSync(join(repo, "one.txt"), "base\n");
  writeFileSync(join(repo, ".gitignore"), "ignored.cache\n");
  git("add", ".");
  git("commit", "-qm", "base");
  const row = { id: "s", title: "Review", cwd: repo, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] };
  seedIndex(home, [row]);
  seedPrefs(home, { threadDetailsItems: { gitActions: true } });
  return { home, repo, git, row };
}

async function actions(page: Page) {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Emulation.setDeviceMetricsOverride", {
    width: 2200,
    height: 950,
    deviceScaleFactor: 1,
    mobile: false,
  });
  const region = page.getByRole("region", { name: "Git actions", exact: true });
  await expect(region).toBeVisible();
  return region;
}

async function review(page: Page) {
  const diff = page.getByTestId("diff");
  await diff.getByRole("tab", { name: "/git" }).click();
  await diff.getByLabel("Git scope").selectOption("uncommitted");
  return diff;
}

test("DIFF-09 DIFF-10: explicit paths survive an index lock and exclude another staged file", async ({ launch }) => {
  const { home, repo, git } = fixture();
  git("switch", "-qc", "feature");
  writeFileSync(join(repo, "[o]ne.txt"), "before\n");
  git("--literal-pathspecs", "add", "[o]ne.txt");
  git("commit", "-qm", "literal base");
  writeFileSync(join(repo, "one.txt"), "staged\n");
  git("add", "one.txt");
  writeFileSync(join(repo, "[o]ne.txt"), "literal\n");
  const { page } = await launch(home);
  const diff = await review(page);
  await diff.getByLabel("Commit scope").selectOption("paths");
  const commit = diff.getByRole("button", { name: /Commit selected/ });
  await expect(commit).toBeDisabled();
  const file = diff.getByRole("group", { name: "Files to commit" }).getByLabel("[o]ne.txt", { exact: true });
  await file.check();
  const text = diff.getByLabel("Commit message");
  await text.fill("selected only");
  const lock = join(repo, ".git", "index.lock");
  writeFileSync(lock, "");
  await commit.click();
  await expect(diff.getByTestId("review-commit-error")).toContainText(/lock/i);
  await expect(file).toBeChecked();
  await expect(text).toHaveValue("selected only");
  unlinkSync(lock);
  await commit.click();
  await expect(text).toHaveValue("");
  expect(git("show", "--format=", "--name-only", "HEAD")).toBe("[o]ne.txt");
  expect(git("diff", "--cached", "--name-only")).toBe("one.txt");
});

test("DIFF-10: detached HEAD offers a branch before push or PR", async ({ launch }) => {
  const { home, git } = fixture();
  git("switch", "-q", "--detach");
  const { page } = await launch(home);
  const card = await actions(page);
  await expect(card).toContainText("HEAD is detached");
  await expect(card.getByRole("button", { name: "Create branch" })).toBeVisible();
  await expect(card.getByRole("button", { name: /Push|Create PR/ })).toHaveCount(0);
});

test("DIFF-11 DIFF-13: invalid writer fails closed, Write previews the draft and blank submit generates a commit", async ({
  launch,
}) => {
  const { home, git, repo } = fixture();
  git("switch", "-qc", "feature");
  writeFileSync(join(repo, "one.txt"), "changed\n");
  const { page } = await launch(home, { ADE_FAKE_MODELS: "default,writer" });
  const settings = (await invoke(page, "forge_settings")) as Record<string, unknown>;
  await invoke(page, "forge_settings_save", { settings: { ...settings, writer_model: "missing-model-test" } });
  const card = await actions(page);
  await card.getByRole("button", { name: "Commit", exact: true }).click();
  const form = card.getByRole("group", { name: "Commit", exact: true });
  await form.getByRole("button", { name: "Write message" }).click();
  await expect(card).toContainText("missing-model-test");
  expect(git("log", "-1", "--format=%s")).toBe("base");
  await invoke(page, "forge_settings_save", { settings: { ...settings, writer_model: "writer" } });
  await form.getByRole("button", { name: "Write message" }).click();
  const message = form.getByLabel("Commit message");
  await expect(message).not.toHaveValue("");
  const preview = (await message.inputValue()).split("\n")[0];
  await message.fill("");
  await form.getByRole("button", { name: "Commit", exact: true }).click();
  await expect(form).toHaveCount(0);
  expect(git("log", "-1", "--format=%s")).toBe(preview);
});

test("DIFF-12: cancelling an in-flight local push ends its programs and preserves the finished commit", async ({
  launch,
}) => {
  const { home, repo, git } = fixture();
  const bare = join(home, "upstream.git");
  git("init", "--bare", "-q", bare);
  git("remote", "add", "origin", bare);
  git("switch", "-qc", "feature");
  writeFileSync(join(repo, "one.txt"), "changed\n");
  const hook = join(repo, ".git", "hooks", "pre-push");
  // Git for Windows numbers its shell's processes itself, and /proc has the number Windows knows.
  writeFileSync(
    hook,
    `#!/bin/sh
sleep 60 &
for pid in $$ $!; do cat /proc/$pid/winpid 2>/dev/null || echo $pid; done > ../pids.new
mv ../pids.new ../pids
wait
`,
  );
  chmodSync(hook, 0o755);
  const running = () =>
    readFileSync(join(repo, "..", "pids"), "utf8")
      .trim()
      .split(/\s+/)
      .filter((pid) => {
        try {
          return process.kill(Number(pid), 0);
        } catch {
          return false;
        }
      });
  const { page } = await launch(home);
  const card = await actions(page);
  await card.getByRole("button", { name: "Commit & push" }).click();
  const form = card.getByRole("group", { name: "Commit", exact: true });
  await form.getByLabel("Commit message").fill("keep this");
  await form.getByRole("button", { name: "Commit & push" }).click();
  await expect.poll(() => existsSync(join(repo, "..", "pids"))).toBe(true);
  expect(running()).toHaveLength(2);
  await card.getByRole("button", { name: "Cancel", exact: true }).click({ timeout: 8000 });
  await expect.poll(running, { timeout: 2000 }).toEqual([]);
  await expect(card).toContainText(/Push cancelled\. The commit \w+ is kept\./);
  expect(git("log", "-1", "--format=%s")).toBe("keep this");
  expect(git("--git-dir", bare, "branch", "--list")).toBe("");
});

function worktree() {
  const { home, repo, git, row } = fixture();
  const tree = join(realpathSync(home), "tree");
  const script = "printf done > ../cleanup-marker";
  const config = join(repo, "agent.json");
  writeFileSync(config, JSON.stringify({ scripts: { cleanup: script } }));
  git("add", "agent.json");
  git("commit", "-qm", "config");
  git("worktree", "add", "-q", "-b", "feature", tree, "main");
  git("config", "branch.feature.adeStartFrom", "main");
  git("config", "branch.feature.adeBase", git("rev-parse", "HEAD"));
  seedIndex(home, [{ ...row, cwd: tree, project: repo, branch: "feature", working: true }]);
  return { home, repo, tree, git, script, config };
}

test("DIFF-15 DIFF-16: dirty merge stops first, Escape and changed cleanup cancel, discard reports ignored files and opens a fresh thread", async ({
  launch,
}) => {
  const { home, tree, repo, script, config } = worktree();
  writeFileSync(join(tree, "ignored.cache"), "test");
  writeFileSync(join(tree, "draft.txt"), "untracked");
  const { page } = await launch(home);
  const diff = await review(page);
  await diff.getByRole("button", { name: "Merge worktree" }).click();
  await expect(diff.getByRole("alert")).toContainText("uncommitted changes");
  const dialog = page.getByRole("alertdialog");
  await expect(dialog).toHaveCount(0);
  const discard = diff.getByRole("button", { name: "Discard worktree" });
  await discard.click();
  await expect(dialog).toContainText("ignored.cache");
  await expect(dialog).toContainText("draft.txt");
  await expect(dialog).toContainText(script);
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  expect(existsSync(tree)).toBe(true);
  expect(existsSync(join(home, "cleanup-marker"))).toBe(false);
  await discard.click();
  await expect(dialog).toContainText(script);
  const previous = readFileSync(config);
  writeFileSync(config, JSON.stringify({ scripts: { cleanup: "exit 1" } }));
  await dialog.getByRole("button", { name: "Discard and remove" }).click();
  await expect(diff.getByRole("alert")).toContainText("cleanup script changed");
  expect(existsSync(tree)).toBe(true);
  writeFileSync(config, previous);
  await discard.click();
  await dialog.getByRole("button", { name: "Discard and remove" }).click();
  await expect.poll(() => existsSync(tree)).toBe(false);
  expect(readFileSync(join(home, "cleanup-marker"), "utf8")).toBe("done");
  await expect
    .poll(() => readIndex(home))
    .toEqual(
      expect.arrayContaining([
        expect.objectContaining({ id: "s", archived: true }),
        expect.objectContaining({ id: expect.not.stringMatching(/^s$/), cwd: repo }),
      ]),
    );
});

test("DIFF-15: merge fast-forwards the target and removes the finished local worktree", async ({ launch }) => {
  const { home, tree, git } = worktree();
  writeFileSync(join(tree, "one.txt"), "finished\n");
  git("-C", tree, "commit", "-qam", "finished");
  const { page } = await launch(home);
  const diff = await review(page);
  await diff.getByRole("button", { name: "Merge worktree" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Merge and remove", exact: true }).click();
  await expect.poll(() => existsSync(tree)).toBe(false);
  expect(git("show", "HEAD:one.txt")).toBe("finished");
});

test("DIFF-15: live turns in this and another session block removal", async ({ launch }) => {
  const { home, tree, repo } = worktree();
  const row = {
    title: "Review",
    cwd: tree,
    project: repo,
    branch: "feature",
    command: [process.env.ADE_APP!, "--fake-agent"],
  };
  seedIndex(home, [
    { ...row, id: "other", updated: 1 },
    { ...row, id: "s", updated: 2 },
  ]);
  const { page } = await launch(home);
  for (const id of ["other", "s"]) {
    const turn = invoke(page, "send_prompt", { id, text: "hold", attachments: [] }).catch(
      (error: Error) => error.message,
    );
    try {
      await expect.poll(() => invoke(page, "working")).toBe(true);
      for (const merge of [true, false]) {
        await expect(invoke(page, "worktree_finish", { id: "s", merge, confirmed: null })).rejects.toThrow(
          id === "s" ? /Wait for this turn/ : /Another session/,
        );
      }
      expect(existsSync(tree)).toBe(true);
    } finally {
      await invoke(page, "cancel_turn", { id });
      await turn;
    }
  }
});

test("DIFF-09 DIFF-12: initialize and inspect both publication choices without sending", async ({ launch }) => {
  const home = newHome();
  const repo = join(home, "plain");
  mkdirSync(repo);
  seedIndex(home, [
    { id: "s", title: "Initialize", cwd: repo, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
  seedPrefs(home, { threadDetailsItems: { gitActions: true } });
  const { page } = await launch(home);
  const card = await actions(page);
  await card.getByRole("button", { name: "Initialize Git" }).click();
  await expect(card).toContainText("Initialized a Git repository on main");
  expect(existsSync(join(repo, ".git", "HEAD"))).toBe(true);
  const git = (...args: string[]) => execFileSync("git", args, { cwd: repo, encoding: "utf8" }).trim();
  git("-c", "user.name=Test", "-c", "user.email=test@example.invalid", "commit", "-qm", "init", "--allow-empty");
  await card.getByRole("button", { name: /Publish repository/ }).click();
  await card.getByLabel("Repository name").fill("local-only");
  for (const isPrivate of [true, false]) {
    await card.getByLabel("Private").setChecked(isPrivate);
    await card.getByRole("button", { name: "Publish", exact: true }).click();
    const question = card.getByRole("alertdialog");
    await expect(question).toContainText(isPrivate ? "as private?" : "as public?");
    await question.getByRole("button", { name: "Cancel" }).click();
  }
  expect(git("remote")).toBe("");
});

test("DIFF-09: stage and unstage a file, confirm discard and commit all remaining changes", async ({ launch }) => {
  const { home, repo, git } = fixture();
  git("switch", "-qc", "feature");
  writeFileSync(join(repo, "one.txt"), "edited\n");
  writeFileSync(join(repo, ".gitignore"), "ignored.cache\nmore\n");
  const { page } = await launch(home);
  await actions(page);
  const diff = await review(page);
  const divider = page.getByRole("separator", { name: "Resize workspace panel" });
  const rect = (await divider.boundingBox())!;
  await page.mouse.move(rect.x + 2, rect.y + 100);
  await page.mouse.down();
  await page.mouse.move(rect.x - 500, rect.y + 100, { steps: 10 });
  await page.mouse.up();
  const files = diff.getByTestId("review-git-sidebar");
  await files.getByLabel("Stage one.txt", { exact: true }).click();
  await expect.poll(() => git("diff", "--cached", "--name-only")).toBe("one.txt");
  await files.getByLabel("Unstage one.txt", { exact: true }).click();
  await expect.poll(() => git("diff", "--cached", "--name-only")).toBe("");
  await files.getByLabel("Discard one.txt").click();
  await files.getByRole("button", { name: "Cancel" }).click();
  expect(readFileSync(join(repo, "one.txt"), "utf8")).toBe("edited\n");
  await files.getByLabel("Discard one.txt").click();
  await files.getByRole("button", { name: "Confirm" }).click();
  await expect.poll(() => readFileSync(join(repo, "one.txt"), "utf8")).toBe("base\n");
  await diff.getByLabel("Commit scope").selectOption("all");
  const message = diff.getByLabel("Commit message");
  await message.fill("all pending changes");
  await diff.getByRole("button", { name: /^Commit all/ }).click();
  await expect(message).toHaveValue("");
  expect(git("show", "--format=", "--name-only", "HEAD")).toBe(".gitignore");
});

test("DIFF-11 DIFF-13: draft and ready PRs against a local bare remote and recorded gh, without a template", async ({
  launch,
}) => {
  const { home, git, repo } = fixture();
  const bare = join(home, "upstream.git");
  git("init", "--bare", "-q", bare);
  git("remote", "add", "origin", bare);
  git("switch", "-qc", "feature");
  writeFileSync(join(repo, "one.txt"), "updated\n");
  git("commit", "-qam", "change");
  git("push", "-q", "-u", "origin", "feature");
  const bin = join(home, "bin");
  mkdirSync(bin);
  execFileSync("rustc", ["e2e/fixtures/gh.rs", "-o", join(bin, process.platform === "win32" ? "gh.exe" : "gh")]);
  const args = "pr create --head=feature --title=Generated --body=Summary";
  writeFileSync(join(bin, "commands"), args + " --draft\n" + args);
  writeFileSync(join(bin, "answer-0"), "https://github.com/example/repo/pull/42");
  writeFileSync(join(bin, "answer-1"), "https://github.com/example/repo/pull/43");
  const { page } = await launch(home, {
    PATH: bin + delimiter + process.env.PATH,
    ADE_FAKE_REPLY: "Generated\n\nSummary",
  });
  const card = await actions(page);
  for (const draft of [true, false]) {
    await card.getByRole("button", { name: "Create PR", exact: true }).click();
    const form = card.getByRole("group", { name: "Create pull request" });
    await form.getByLabel("Draft").setChecked(draft);
    if (!draft) {
      await form.getByRole("button", { name: "Write description" }).click();
      await expect(form.getByLabel("Pull request title")).toHaveValue("Generated");
      await expect(form.getByLabel("Pull request description")).toHaveValue("Summary");
    }
    await form.getByRole("button", { name: "Create PR", exact: true }).click();
    await expect(card).toContainText(draft ? "/pull/42" : "/pull/43");
  }
});

test("DIFF-12 DIFF-14: automatic fast-forward only on a clean default branch, explicit Pull on demand", async ({
  launch,
}) => {
  const { home, git, repo } = fixture();
  const bare = join(home, "upstream.git");
  git("init", "--bare", "-q", "-b", "main", bare);
  git("remote", "add", "origin", bare);
  git("push", "-q", "-u", "origin", "main");
  const other = join(home, "other");
  git("clone", "-q", bare, other);
  const advance = (text: string) => {
    writeFileSync(join(other, "one.txt"), text);
    git("-C", other, "-c", "user.name=Other", "-c", "user.email=other@example.invalid", "commit", "-qam", "advance");
    git("-C", other, "push", "-q");
  };
  advance("second");
  git("switch", "-qc", "feature", "--track", "origin/main");
  const { page } = await launch(home);
  const settings = (await invoke(page, "forge_settings")) as Record<string, unknown>;
  await invoke(page, "forge_settings_save", { settings: { ...settings, auto_pull: true } });
  const auto = () =>
    invoke(page, "forge_git", { scope: { session: "s" }, action: { type: "auto_pull" }, confirm: null });
  await expect(auto()).resolves.toMatchObject({ message: "Not pulled: not on the default branch." });
  git("switch", "-q", "main");
  writeFileSync(join(repo, "draft"), "untracked");
  await expect(auto()).resolves.toMatchObject({ message: expect.stringContaining("local changes") });
  unlinkSync(join(repo, "draft"));
  await expect(auto()).resolves.toMatchObject({ message: "Pulled 1 commit." });
  expect(readFileSync(join(repo, "one.txt"), "utf8")).toBe("second");
  await invoke(page, "forge_settings_save", { settings });
  advance("third");
  const card = await actions(page);
  await card.getByRole("button", { name: "Pull", exact: true }).click();
  await expect(card).toContainText("Pulled.");
  expect(readFileSync(join(repo, "one.txt"), "utf8")).toBe("third");
});

test("TOOL-23: discarding a worktree terminates its idle agent after confirmation", async ({ launch }) => {
  test.skip(process.platform === "win32", "Uses a POSIX wrapper to observe the child PID");
  const { home, tree, repo } = worktree();
  const marker = join(home, "agent.pid");
  const command = ["/bin/sh", "-c", 'echo $$ > "$1"; exec "$2" --fake-agent', "fixture", marker, process.env.ADE_APP!];
  seedIndex(home, [{ id: "s", updated: 2, title: "Discard", cwd: tree, project: repo, branch: "feature", command }]);
  const { page } = await launch(home);
  await invoke(page, "send_prompt", { id: "s", text: "hello", attachments: [] });
  const pid = Number(readFileSync(marker, "utf8").trim());
  expect(pid).toBeGreaterThan(1);
  const finish = (confirmed: unknown) =>
    invoke(page, "worktree_finish", { id: "s", merge: false, confirmed }) as Promise<{ removed: boolean }>;
  const snapshot = await finish(null);
  expect(snapshot.removed).toBe(false);
  expect(process.kill(pid, 0)).toBe(true);
  expect((await finish(snapshot)).removed).toBe(true);
  expect(existsSync(tree)).toBe(false);
  await expect
    .poll(() => {
      try {
        process.kill(pid, 0);
        return false;
      } catch (error) {
        return (error as NodeJS.ErrnoException).code === "ESRCH";
      }
    })
    .toBe(true);
});

test("CHAT-42: declining a pull request push runs no local hooks and keeps the branch local", async ({ launch }) => {
  test.skip(process.platform === "win32", "This fixture uses executable POSIX hooks");
  const { home, git, repo } = fixture();
  const bare = join(home, "bare.git");
  git("init", "--bare", "-q", bare);
  git("remote", "add", "origin", bare);
  git("switch", "-qc", "orchard");
  const hooks = join(repo, ".git", "hooks");
  mkdirSync(hooks, { recursive: true });
  for (const name of ["pre-push", "reference-transaction"]) {
    const file = join(hooks, name);
    writeFileSync(file, "#!/bin/sh\necho ran > hook-ran\n");
    chmodSync(file, 0o755);
  }
  git("config", "hook.orchard.command", "value-must-not-appear");
  const { page } = await launch(home);
  const card = await actions(page);
  await card.getByRole("button", { name: "Create PR", exact: true }).click();
  const form = card.getByRole("group", { name: "Create pull request" });
  await form.getByLabel("Pull request title").fill("Orchard");
  await form.getByRole("button", { name: "Create PR", exact: true }).click();
  const dialog = page.getByRole("alertdialog", { name: /Run local Git hooks when pushing orchard/ });
  await expect(dialog).toContainText(join(hooks, "pre-push"));
  await expect(dialog).toContainText(join(hooks, "reference-transaction"));
  await expect(dialog).toContainText("hook.orchard.command");
  await expect(dialog).not.toContainText("value-must-not-appear");
  await expect(dialog.getByRole("button")).toHaveCount(2);
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(dialog).toHaveCount(0);
  expect(existsSync(join(repo, "hook-ran"))).toBe(false);
  expect(git("--git-dir", bare, "branch", "--list", "orchard")).toBe("");
});

for (const shared of [false, true])
  test(`BAR-43: deletion ${shared ? "keeps a shared checkout" : "rechecks dirty, ignored and newly changed files before removing a worktree"}`, async ({
    launch,
  }) => {
    const { home, repo, git, row } = fixture();
    const tree = join(realpathSync(home), ".agents", "app", "worktrees", "repo", "s");
    mkdirSync(join(tree, ".."), { recursive: true });
    git("worktree", "add", "-q", "-b", "feature", tree, "main");
    git("config", "branch.feature.adeStartFrom", "main");
    git("config", "branch.feature.adeBase", git("rev-parse", "HEAD"));
    const thread = { ...row, cwd: tree, project: repo, branch: "feature", updated: 2 };
    seedIndex(home, [thread, { ...row, id: "keep", title: "Keep", ...(shared ? { cwd: tree, project: repo } : {}) }]);
    writeFileSync(join(tree, "untracked.log"), "keep until confirmation");
    writeFileSync(join(tree, "ignored.cache"), "cache");
    const { page, quit } = await launch(home);
    try {
      const preview = () => invoke(page, "sidebar_views_delete_preview", { ids: ["s"] }) as Promise<unknown[]>;
      const record = () => readIndex(home).some((item) => item.id === "s");
      const dialog = page.getByRole("alertdialog");
      const open = async () => {
        await page.locator('[data-session="s"]').first().click({ button: "right" });
        await page.getByRole("menuitem", { name: "Delete…" }).click();
        await expect(dialog).toContainText('Delete thread "Review"?');
      };
      if (shared) {
        expect(await preview()).toEqual([]);
        await open();
        await dialog.getByRole("button", { name: "Delete", exact: true }).click();
        await expect.poll(record).toBe(false);
        expect(readFileSync(join(tree, "untracked.log"), "utf8")).toBe("keep until confirmation");
        expect(readIndex(home).some((item) => item.id === "keep")).toBe(true);
        return;
      }
      await expect(invoke(page, "sidebar_views_delete", { ids: ["s"] })).rejects.toThrow(/Worktree changes found/);
      expect(record()).toBe(true);
      await open();
      await expect(dialog).toContainText("untracked.log");
      await expect(dialog).toContainText("ignored.cache");
      await dialog.getByRole("button", { name: "Cancel" }).click();
      expect(existsSync(tree)).toBe(true);
      expect(record()).toBe(true);
      for (const path of ["untracked.log", "ignored.cache"]) {
        const confirmed = await preview();
        writeFileSync(join(tree, path), "changed after review");
        await expect(invoke(page, "sidebar_views_delete", { ids: ["s"], confirmed })).rejects.toThrow(
          /no longer match/,
        );
        expect(readFileSync(join(tree, path), "utf8")).toBe("changed after review");
        expect(record()).toBe(true);
      }
      const confirmed = await preview();
      writeFileSync(join(tree, "late.txt"), "stop");
      await expect(invoke(page, "sidebar_views_delete", { ids: ["s"], confirmed })).rejects.toThrow(/no longer match/);
      expect(readFileSync(join(tree, "late.txt"), "utf8")).toBe("stop");
      expect(record()).toBe(true);
      await open();
      await expect(dialog).toContainText("late.txt");
      await dialog.getByRole("button", { name: "Remove worktree and delete" }).click();
      await expect.poll(record).toBe(false);
      expect(existsSync(tree)).toBe(false);
      expect(git("branch", "--list", "feature")).toBe("");
      expect(existsSync(join(repo, "one.txt"))).toBe(true);
    } finally {
      await quit();
    }
  });

test("BAR-43: a pending draft discard restores access when the worktree has become dirty", async ({ launch }) => {
  const { home, repo, git, row } = fixture();
  const tree = join(realpathSync(home), ".agents", "app", "worktrees", "repo", "draft");
  mkdirSync(join(tree, ".."), { recursive: true });
  git("worktree", "add", "-q", "-b", "draft", tree, "main");
  git("config", "branch.draft.adeStartFrom", "main");
  git("config", "branch.draft.adeBase", git("rev-parse", "HEAD"));
  seedIndex(home, [
    { ...row, updated: 2 },
    {
      ...row,
      id: "draft",
      cwd: tree,
      project: repo,
      title: "",
      draft: "Keep this draft",
      sidebar: { discardedAt: new Date(Date.now() - 60000).toISOString() },
    },
  ]);
  writeFileSync(join(tree, "changed.txt"), "keep");
  const { page, quit } = await launch(home);
  try {
    await expect(page.getByTestId("sidebar-draft-row")).toContainText("Keep this draft");
    expect(readFileSync(join(tree, "changed.txt"), "utf8")).toBe("keep");
    const saved = readIndex(home)
      .filter((record) => record.id === "draft")
      .at(-1)!;
    expect(saved.sidebar).not.toHaveProperty("discardedAt");
  } finally {
    await quit();
  }
});
