import { execFileSync } from "node:child_process";
import { chmodSync, mkdirSync, unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, newHome, readSession, seedIndex, seedSession, test } from "./app";

function initGitRepo(dir: string, branch = "main") {
  mkdirSync(dir, { recursive: true });
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=test", "-c", "user.email=test@example.invalid", ...args], {
      cwd: dir,
      encoding: "utf8",
    });
  git("init", "-q", "-b", branch);
  git("config", "user.name", "Test");
  git("config", "user.email", "test@example.invalid");
  return git;
}

test("review preserves /changes vs /git distinction, SQL patch anchors, find-in-diff, and line comments", async ({
  launch,
}) => {
  const home = newHome();
  const repo = join(home, "repo");
  const git = initGitRepo(repo, "feature/review");
  writeFileSync(join(repo, "query.sql"), "select 1;\n-- old comment\n");
  writeFileSync(join(repo, "query.test.ts"), "export const ok = true;\n");
  git("add", ".");
  git("commit", "-qm", "base");

  // Agent wrote query.sql in turn 1; human/git pull added pulled.txt outside agent writes.
  writeFileSync(join(repo, "query.sql"), "select 1;\n-- new comment\n");
  writeFileSync(join(repo, "query.test.ts"), "export const ok = false;\n");
  writeFileSync(join(repo, "pulled.txt"), "external pull change\n");

  seedIndex(home, [
    { id: "review-1", title: "Review", cwd: repo, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
  seedSession(home, "review-1", [
    { seq: 1, at: 1000, event: { type: "user", text: "Update SQL comment", attachments: [] } },
    { seq: 2, at: 1001, event: { type: "turn_start" } },
    {
      seq: 3,
      at: 1002,
      event: { type: "wrote", path: join(repo, "query.sql"), first: 1, removed: 1, added: 1, hashes: [] },
    },
    { seq: 4, at: 1003, event: { type: "turn_end", stop_reason: "end_turn", tokens: null } },
  ]);

  const app = await launch(home);
  try {
    const diff = app.page.getByTestId("diff");
    await expect(diff.getByRole("tab", { name: "/changes" })).toBeVisible();
    await expect(diff.getByRole("tab", { name: "/git" })).toBeVisible();

    // Hide test files toggle hides query.test.ts.
    await expect(diff.locator("[data-slot=diff-review-file-header]")).toContainText(["query.sql"]);
    await diff.getByRole("button", { name: "Hide test files" }).click();
    await expect(diff.locator("[data-slot=diff-review-file-header]")).not.toContainText(["query.test.ts"]);
    await diff.getByRole("button", { name: "Hide test files" }).click();

    // Find in diff (mod+f) finds SQL comment case-insensitively and closes cleanly with Escape.
    await diff.getByRole("button", { name: "Find in diff" }).click();
    const search = diff.getByRole("search", { name: "Find in diff" });
    await search.getByRole("textbox").fill("NEW COMMENT");
    await expect(search).toContainText("1/1");
    await search.getByRole("textbox").press("Escape");
    await expect(search).toHaveCount(0);

    // Leave a line comment on the SQL line resembling a patch header and send it.
    await diff.getByText("-- new comment", { exact: true }).click();
    await app.page.keyboard.press("c");
    await app.page.keyboard.type("keep this SQL comment");
    await diff.getByRole("button", { name: "Send comment" }).click();
    await diff.getByRole("button", { name: "Send 1 comment" }).click();
    await expect
      .poll(
        () =>
          readSession(home, "review-1")
            .map(({ event }) => event as { type: string; text?: string })
            .find((event) => event.type === "user" && event.text?.includes("Review comments"))?.text,
      )
      .toContain("- query.sql:2: keep this SQL comment");

    await diff.getByRole("tab", { name: "/changes" }).click();
    await expect(diff.locator("[data-slot=diff-review-file-header]")).toHaveText([/query\.sql/]);
    await expect(diff.locator("[data-slot=diff-review-file-header]")).not.toContainText(["pulled.txt"]);
  } finally {
    await app.quit();
  }
});

test("hunk staging, protected branch confirmation, and pre-commit hook error recovery preserve user work", async ({
  launch,
}) => {
  const home = newHome();
  const repo = join(home, "repo-commit");
  const git = initGitRepo(repo, "main");
  const lines = Array.from({ length: 20 }, (_, i) => `line ${i + 1}`).join("\n") + "\n";
  writeFileSync(join(repo, "notes.txt"), lines);
  git("add", ".");
  git("commit", "-qm", "initial");

  // Create two separate hunks in notes.txt.
  writeFileSync(
    join(repo, "notes.txt"),
    lines.replace("line 2\n", "line 2 updated\n").replace("line 18\n", "line 18 updated\n"),
  );

  // Install a failing pre-commit hook to exercise error recovery.
  const hook = join(repo, ".git", "hooks", "pre-commit");
  writeFileSync(hook, "#!/bin/sh\necho 'pre-commit check failed' >&2\nexit 1\n");
  if (process.platform !== "win32") chmodSync(hook, 0o755);

  seedIndex(home, [
    { id: "commit-1", title: "Commit", cwd: repo, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);

  const app = await launch(home);
  try {
    const diff = app.page.getByTestId("diff");
    await diff.getByRole("tab", { name: "/git" }).click();
    await diff.getByLabel("Git scope").selectOption("unstaged");

    // Stage only hunk 2 (line 18).
    await diff.getByRole("button", { name: "Stage hunk 2 in notes.txt" }).click();
    await expect.poll(() => git("diff", "--cached", "--", "notes.txt")).toContain("+line 18 updated");
    expect(git("diff", "--", "notes.txt")).toContain("+line 2 updated");

    // Attempt commit on protected branch 'main' -> confirmation dialog opens.
    const messageBox = diff.getByLabel("Commit message");
    await messageBox.fill("feat: stage second hunk");
    await diff.getByRole("button", { name: /Commit staged/ }).click();
    const dialog = app.page.getByRole("alertdialog");
    await expect(dialog).toContainText("Commit directly to main?");
    await dialog.getByRole("button", { name: "Commit to main" }).click();

    // Failing pre-commit hook preserves message and staged hunk, displays stderr + Retry button.
    const errorBanner = diff.getByTestId("review-commit-error");
    await expect(errorBanner).toContainText("Commit rejected by a Git hook.");
    await expect(errorBanner).toContainText("pre-commit check failed");
    await expect(errorBanner).toContainText("preserved");
    await expect(messageBox).toHaveValue("feat: stage second hunk");
    expect(git("diff", "--cached", "--", "notes.txt")).toContain("+line 18 updated");

    // Fix hook and retry commit -> succeeds and clears message.
    unlinkSync(hook);
    await errorBanner.getByRole("button", { name: "Retry commit" }).click();
    const retryDialog = app.page.getByRole("alertdialog");
    await retryDialog.getByRole("button", { name: "Commit to main" }).click();
    await expect(diff.getByTestId("review-commit-success")).toContainText("feat: stage second hunk");
    await expect(messageBox).toHaveValue("");
    expect(git("log", "-1", "--pretty=%s").trim()).toBe("feat: stage second hunk");
  } finally {
    await app.quit();
  }
});

test("eval-builder action is accessible beside review controls", async ({ launch }) => {
  const home = newHome();
  const repo = join(home, "repo-eval");
  const git = initGitRepo(repo, "feature/eval");
  writeFileSync(join(repo, "lib.ts"), "export const a = 1;\n");
  git("add", ".");
  git("commit", "-qm", "base");
  writeFileSync(join(repo, "lib.ts"), "export const a = 2;\n");

  seedIndex(home, [
    { id: "eval-1", title: "Eval", cwd: repo, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);

  const app = await launch(home);
  try {
    const diff = app.page.getByTestId("diff");
    await diff.getByRole("button", { name: "Eval Builder" }).click();
    await expect(app.page.getByRole("menuitem", { name: "Run /eval-builder (code review)" })).toBeVisible();
    await expect(app.page.getByRole("menuitem", { name: "Run /eval-builder reviewer (auto-mode)" })).toBeVisible();
  } finally {
    await app.quit();
  }
});
