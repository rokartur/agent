import { rowMenu, seedPrefs, recordCopies } from "./sidebar-helpers";
import { png } from "./media-fixtures";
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
    await expect(diff.getByTestId("agent-attribution-query.sql")).toHaveAttribute("title", "Agent-authored lines: 2");
    const written = app.page.getByRole("img", { name: "Written by the agent" });
    await expect(diff.locator("[data-new-line]").filter({ has: written })).toHaveText([/new comment/]);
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

function reviewFixture(home: string, cwd: string) {
  seedIndex(home, [
    { id: "s", title: "Review test", cwd, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
}

test("DIFF-01: no repository is an ordinary empty state, and Mod+D toggles it", async ({ launch }) => {
  const home = newHome();
  reviewFixture(home, home);
  const { page } = await launch(home);
  const panel = page.getByTestId("diff");
  await expect(panel.getByText("No repository", { exact: true })).toBeVisible();
  await expect(panel.getByRole("alert")).toHaveCount(0);
  await page.keyboard.press("ControlOrMeta+d");
  await expect(panel).toBeHidden();
  await page.keyboard.press("ControlOrMeta+d");
  await expect(panel).toBeVisible();
});

test("DIFF-01 DIFF-02: compare detached HEAD with selected bases, checkout and up to 100 commits", async ({
  launch,
}) => {
  const home = newHome();
  const repo = join(home, "repo");
  const git = initGitRepo(repo);
  writeFileSync(join(repo, "start.txt"), "base\n");
  git("add", ".");
  git("commit", "-qm", "start");
  const history = Array.from(
    { length: 101 },
    (_, index) =>
      "commit refs/heads/main\ncommitter Test <test@example.invalid> " +
      (1600000000 + index) +
      " +0000\ndata 3\nlog\n" +
      (index === 0 ? "from refs/heads/main^0\n" : "") +
      "\n",
  ).join("");
  execFileSync("git", ["fast-import", "--quiet"], { cwd: repo, input: history });
  git("switch", "-qc", "feature");
  writeFileSync(join(repo, "feature.txt"), "feature\n");
  git("add", ".");
  git("commit", "-qm", "feature change");
  git("switch", "-q", "--detach", "HEAD");
  const other = join(home, "other");
  git("worktree", "add", "-q", other, "main");
  writeFileSync(join(other, "external.txt"), "other checkout\n");
  writeFileSync(join(repo, "extra.txt"), "local addition\n");
  reviewFixture(home, repo);
  const { page } = await launch(home);
  const diff = page.getByTestId("diff");
  await diff.getByRole("tab", { name: "/git" }).click();
  await expect(diff.getByText("detached HEAD", { exact: true })).toBeVisible();
  const scope = diff.getByLabel("Git scope");
  await scope.selectOption("branch");
  await diff.getByLabel("Diff base").selectOption("main");
  const files = diff.locator("[data-slot=diff-review-files]");
  await expect(files).toContainText("feature.txt");
  await diff.getByLabel("Diff base").selectOption("feature");
  await expect(files).not.toContainText("feature.txt");
  await expect(files).toContainText("extra.txt");
  await scope.selectOption("commit");
  await expect(diff.getByLabel("Commit selector").locator("option")).toHaveCount(100);
  await expect(files).toContainText("feature.txt");
  await expect(files).not.toContainText("extra.txt");
  await scope.selectOption("uncommitted");
  const picker = diff.getByLabel("Repository checkout");
  await picker.selectOption({ index: 1 });
  await expect(files).toContainText("external.txt");
  await expect(files).not.toContainText("extra.txt");
});

test("DIFF-04: more than 300 untracked files and a 3 MiB patch leave loaded files searchable", async ({ launch }) => {
  const home = newHome(),
    repo = join(home, "repo");
  const git = initGitRepo(repo);
  writeFileSync(join(repo, "a.txt"), "before\n");
  git("add", ".");
  git("commit", "-qm", "start");
  for (let i = 0; i < 302; i++) writeFileSync(join(repo, "z" + i + ".txt"), "tiny\n");
  writeFileSync(join(repo, "a.txt"), "CheckLoaded\n" + ("x".repeat(511) + "\n").repeat(6200));
  reviewFixture(home, repo);
  const { page } = await launch(home);
  const diff = page.getByTestId("diff");
  await diff.getByRole("tab", { name: "/git" }).click();
  await expect(diff).toContainText("cut at 3 MiB", { timeout: 15000 });
  await expect(diff).toContainText("untracked omitted");
  await diff.getByTestId("review-root").focus();
  await page.keyboard.press("ControlOrMeta+f");
  await diff.getByLabel("Search diff lines").fill("CHECKloaded");
  await expect(diff.getByRole("search")).toContainText("1/1");
  await expect(diff.locator("[data-search-hit]")).toContainText("CheckLoaded");
});

test("DIFF-08: show actual before and after pixels side by side for working tree, index and disk", async ({
  launch,
}) => {
  const home = newHome(),
    repo = join(home, "repo");
  const git = initGitRepo(repo);
  const file = join(repo, "picture.png");
  writeFileSync(file, png(23, 10, [225, 0, 0]));
  git("add", ".");
  git("commit", "-qm", "base");
  writeFileSync(file, png(17, 12, [0, 225, 0]));
  git("add", ".");
  writeFileSync(file, png(32, 14, [0, 0, 225]));
  reviewFixture(home, repo);
  const { page } = await launch(home);
  const diff = page.getByTestId("diff");
  await diff.getByRole("tab", { name: "/git" }).click();
  const pair = diff.getByRole("region", { name: "Image comparison for picture.png" });
  const before = pair.getByRole("img", { name: "Before" });
  const after = pair.getByRole("img", { name: "After" });
  await expect(before).toHaveJSProperty("naturalWidth", 23);
  await expect(after).toHaveJSProperty("naturalWidth", 32);
  const a = await before.boundingBox(),
    b = await after.boundingBox();
  expect(a!.x + a!.width).toBeLessThan(b!.x);
  await diff.getByLabel("Git scope").selectOption("staged");
  await expect(before).toHaveJSProperty("naturalWidth", 23);
  await expect(after).toHaveJSProperty("naturalWidth", 17);
  await diff.getByLabel("Git scope").selectOption("unstaged");
  await expect(before).toHaveJSProperty("naturalWidth", 17);
  await expect(after).toHaveJSProperty("naturalWidth", 32);
});

test("DIFF-03: device settings, palette, whitespace, test files, copy, folding and Mod+F", async ({ launch }) => {
  const home = newHome(),
    repo = join(home, "repo");
  const git = initGitRepo(repo);
  for (const name of ["note.test.ts", "ws.ts", "main.ts"]) writeFileSync(join(repo, name), "var a = 1;\n");
  git("add", ".");
  git("commit", "-qm", "start");
  writeFileSync(join(repo, "ws.ts"), "var  a = 1;\n");
  writeFileSync(join(repo, "main.ts"), "var a = 9;\n");
  writeFileSync(join(repo, "note.test.ts"), "var a = 2;\n");
  reviewFixture(home, repo);
  const { page } = await launch(home);
  const diff = page.getByTestId("diff");
  await expect(diff.getByTestId("review-file-actions-ws.ts")).toBeVisible();
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("region", { name: "Settings" });
  await settings.getByRole("tab", { name: "This device" }).click();
  await settings.getByRole("button", { name: "General", exact: true }).click();
  await settings.getByRole("combobox", { name: "Diff colors" }).click({ timeout: 3000 });
  await page.getByRole("option", { name: "Blue and orange" }).click();
  for (const name of ["Hide whitespace changes", "Collapse files by default"])
    await settings.getByRole("switch", { name }).click({ timeout: 3000 });
  await page.keyboard.press("Escape");
  await expect(settings).toHaveCount(0);
  await expect(diff.getByTestId("review-root")).toHaveAttribute("data-diff-colors", "blue-orange");
  await expect(diff.getByTestId("review-file-actions-ws.ts")).toHaveCount(0);
  await expect(diff.getByTestId("review-file-actions-note.test.ts")).toBeVisible();
  await diff.getByRole("button", { name: "Hide test files" }).click();
  await expect(diff.getByTestId("review-file-actions-note.test.ts")).toHaveCount(0);
  const copies = await recordCopies(page);
  const copy = diff.getByRole("button", { name: "Copy path main.ts" });
  await copy.click();
  await expect(copy).toContainText("Copied");
  expect(await copies()).toEqual(["main.ts"]);
  await expect(diff.getByRole("button", { name: "Expand main.ts" })).toHaveAttribute("aria-expanded", "false");
  await page.keyboard.press("ControlOrMeta+f");
  await diff.getByLabel("Search diff lines").fill("VAR A = 9");
  await expect(diff.locator("[data-search-hit]")).toContainText("var a = 9");
  await expect(diff.getByRole("button", { name: "Collapse main.ts" })).toHaveAttribute("aria-expanded", "true");
});

test("DIFF-02: unresolved merge, nested changes and +/- totals survive the conflict", async ({ launch }) => {
  const home = newHome(),
    repo = join(home, "repo");
  const git = initGitRepo(repo);
  mkdirSync(join(repo, "src"));
  const file = join(repo, "src/conflict.txt");
  const clean = join(repo, "src/clean.txt");
  writeFileSync(file, "base\n");
  writeFileSync(clean, "old\n");
  git("add", ".");
  git("commit", "-qm", "base");
  git("switch", "-qc", "feature");
  writeFileSync(file, "one\n");
  git("commit", "-qam", "one");
  git("switch", "-q", "main");
  writeFileSync(file, "two\n");
  git("commit", "-qam", "two");
  expect(() => git("merge", "feature")).toThrow();
  writeFileSync(clean, "new\nmore\n");
  reviewFixture(home, repo);
  const { page } = await launch(home);
  const diff = page.getByTestId("diff");
  await expect(diff.getByText("1 conflicted", { exact: true })).toBeVisible();
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Emulation.setDeviceMetricsOverride", {
    width: 2100,
    height: 950,
    deviceScaleFactor: 1,
    mobile: false,
  });
  const divider = page.getByRole("separator", { name: "Resize workspace panel" });
  const rect = (await divider.boundingBox())!;
  await page.mouse.move(rect.x + 2, rect.y + 100);
  await page.mouse.down();
  await page.mouse.move(rect.x - 500, rect.y + 100, { steps: 10 });
  await page.mouse.up();
  const files = diff.getByTestId("review-git-sidebar");
  await expect(files.getByLabel("Stage src/conflict.txt")).toBeDisabled();
  await expect(files).toContainText("clean.txt+2 -1");
  const folder = files.locator("summary").filter({ hasText: "src" });
  await folder.click({ timeout: 3000 });
  await expect(files.getByLabel("Stage src/conflict.txt")).toBeHidden();
  await folder.click();
  await expect(files.getByLabel("Stage src/conflict.txt")).toBeVisible();
});

test("DIFF-03: switching Unified to Split retains the visible location in a long diff", async ({ launch }) => {
  const home = newHome(),
    repo = join(home, "repo");
  const git = initGitRepo(repo);
  const name = join(repo, "layout.txt");
  const lines = Array.from({ length: 220 }, (_, index) => "before " + index + "\n");
  writeFileSync(name, lines.join(""));
  git("add", ".");
  git("commit", "-qm", "start");
  writeFileSync(name, lines.map((line, i) => (i % 20 < 7 ? "after " + i + "\n" : line)).join(""));
  reviewFixture(home, repo);
  const { page } = await launch(home);
  const diff = page.getByTestId("diff");
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Emulation.setDeviceMetricsOverride", {
    width: 2100,
    height: 950,
    deviceScaleFactor: 1,
    mobile: false,
  });
  const divider = page.getByRole("separator", { name: "Resize workspace panel" });
  await expect(divider).toBeVisible();
  const rect = (await divider.boundingBox())!;
  await page.mouse.move(rect.x + 2, rect.y + 100);
  await page.mouse.down();
  await page.mouse.move(rect.x - 560, rect.y + 100, { steps: 10 });
  await page.mouse.up();
  const target = diff.getByText("after 122", { exact: true });
  // Lines out of view are not drawn, so the wheel looks for the line and then takes it to the middle.
  const files = (await diff.locator('[data-slot="diff-review-files"]').boundingBox())!;
  await page.mouse.move(files.x + files.width / 2, files.y + files.height / 2);
  await expect(async () => {
    await page.mouse.wheel(0, 400);
    await expect(target).toBeInViewport({ timeout: 100 });
  }).toPass({ timeout: 20_000 });
  const found = (await target.boundingBox())!;
  await page.mouse.wheel(0, found.y - files.y - files.height / 2);
  await expect(target).toBeInViewport();
  await diff.locator('[aria-label="Split"]').click({ timeout: 3000 });
  await expect(diff.locator('[data-line^="new:"]').first()).toBeVisible();
  await expect(target).toBeInViewport();
  await diff.locator('[aria-label="Unified"]').click({ timeout: 3000 });
  await expect(target).toBeInViewport();
});

test("DIFF-07 DIFF-08: voice on removed lines, ranges, session-bound chips, single edit and deletion, sent card", async ({
  launch,
}) => {
  const home = newHome(),
    repo = join(home, "repo");
  const git = initGitRepo(repo);
  const file = join(repo, "lines.txt");
  writeFileSync(file, "before\nfirst\nsecond\nlast\n");
  git("add", ".");
  git("commit", "-qm", "start");
  writeFileSync(file, "after\nnew first\nnew second\nlast\n");
  seedIndex(
    home,
    ["left", "right"].map((id, index) => ({
      id,
      title: "Review " + id,
      cwd: repo,
      updated: 10 - index,
      command: [process.env.ADE_APP!, "--fake-agent"],
    })),
  );
  const { page } = await launch(home, { ADE_FAKE_DICTATION: "spoken note" });
  const diff = page.getByTestId("diff");
  const chat = page.getByTestId("chat");
  const pending = page.getByRole("region", { name: "Pending review comments" });
  const form = diff.locator("[data-slot=diff-review-composer]");
  const send = () => form.getByRole("button", { name: "Send comment", exact: true }).click({ timeout: 3000 });
  await diff.getByText("before", { exact: true }).click({ timeout: 4000 });
  await page.keyboard.press("c");
  await form.getByRole("button", { name: "Start voice input" }).click({ timeout: 3500 });
  await form.getByRole("button", { name: "Stop voice input" }).click({ timeout: 3000 });
  await expect(form.locator("textarea")).toHaveValue("spoken note");
  await send();
  await expect(pending).toContainText("lines.txt:1 (removed)");
  const gutter = (line: string) =>
    diff
      .locator("[data-line]")
      .filter({ has: page.getByText(line, { exact: true }) })
      .locator("[data-slot=code-line-gutter]");
  await gutter("new first").dragTo(gutter("new second"), { timeout: 3000 });
  await form.locator("textarea").fill("range note", { timeout: 3000 });
  await send();
  await expect(pending).toContainText("lines.txt:2-3");
  await diff.getByText("after", { exact: true }).click({ timeout: 3000 });
  await page.keyboard.press("c");
  await form.locator("textarea").fill("delete me", { timeout: 3000 });
  await send();
  await pending.getByRole("button", { name: "Remove review lines.txt:1", exact: true }).click({ timeout: 3000 });
  await expect(pending).not.toContainText("delete me");
  await expect(pending).toContainText("spoken note");
  await pending.getByRole("button", { name: "Edit review lines.txt:2-3" }).click({ timeout: 3000 });
  const editor = page.getByRole("dialog", { name: "Edit review comment" });
  await editor.getByRole("textbox").fill("updated range", { timeout: 3000 });
  await editor.getByRole("button", { name: "Save comment" }).click();
  await page.locator('[data-session="right"]').click({ timeout: 3000 });
  await expect(chat).toHaveAttribute("data-thread", "right");
  await expect(pending).toHaveCount(0);
  await page.locator('[data-session="left"]').click({ timeout: 3000 });
  await expect(chat).toHaveAttribute("data-thread", "left");
  await expect(pending).toContainText("updated range");
  await expect(pending).toContainText("spoken note");
  await pending.getByRole("button", { name: "Send review" }).click();
  await expect(pending).toHaveCount(0);
  await expect(chat.getByText("Review comments", { exact: true })).toBeVisible();
  for (const label of ["lines.txt (removed line 1)", "spoken note", "lines.txt:2-3", "updated range"])
    await expect(chat.getByText(label, { exact: true })).toBeVisible();
  await expect(chat).not.toContainText("delete me");
});

test("DIFF-01 DIFF-04: only the selected turn's paths survive an outside merge, and a collapsed match opens", async ({
  launch,
}) => {
  const home = newHome(),
    repo = join(home, "repo");
  const git = initGitRepo(repo);
  for (const name of ["earlier.txt", "latest.txt"]) writeFileSync(join(repo, name), "base\n");
  git("add", ".");
  git("commit", "-qm", "start");
  git("switch", "-qc", "other");
  writeFileSync(join(repo, "outside.txt"), "imported by merge\n");
  git("add", ".");
  git("commit", "-qm", "colleague");
  git("switch", "-q", "main");
  writeFileSync(join(repo, "earlier.txt"), "earlier note\n");
  git("merge", "--quiet", "--no-ff", "--no-edit", "other");
  writeFileSync(join(repo, "latest.txt"), "latest note\n");
  reviewFixture(home, repo);
  const events = ["earlier.txt", "latest.txt"].flatMap((name) => [
    { type: "user", text: "Change " + name, attachments: [] },
    { type: "turn_start" },
    { type: "wrote", path: join(repo, name), first: 0, removed: 1, added: 1, hashes: [] },
    { type: "turn_end", stop_reason: "end_turn", tokens: null },
  ]);
  seedSession(
    home,
    "s",
    events.map((event, seq) => ({ seq, at: 1000 + seq, event })),
  );
  const { page } = await launch(home);
  const diff = page.getByTestId("diff");
  await diff.getByRole("tab", { name: "/changes" }).click();
  const files = diff.locator("[data-slot=diff-review-file-header]");
  await expect(files).toHaveText([/latest\.txt/]);
  await diff.getByLabel("Turn selector").selectOption("0");
  await expect(files).toHaveText([/earlier\.txt/]);
  await diff.getByLabel("Changes scope").selectOption("session");
  await expect(files).toHaveText([/earlier\.txt/, /latest\.txt/]);
  await files.last().locator("button[aria-expanded][aria-controls]").click({ timeout: 3000 });
  await expect(files.last().locator("button[aria-expanded][aria-controls]")).toHaveAttribute("aria-expanded", "false");
  await page.keyboard.press("ControlOrMeta+f");
  await diff.getByLabel("Search diff lines").fill("LATEST NOTE", { timeout: 3000 });
  await expect(files.last().locator("button[aria-expanded][aria-controls]")).toHaveAttribute("aria-expanded", "true");
  await expect(diff.locator("[data-search-hit]")).toContainText("latest note");
});

test("DIFF-05: moving a thread replaces the open diff with the destination checkout", async ({ launch }) => {
  const home = newHome();
  const threads = ["source", "destination"].map((name, index) => {
    const cwd = join(home, name);
    const git = initGitRepo(cwd);
    git("commit", "-qm", "start", "--allow-empty");
    writeFileSync(join(cwd, name + ".txt"), name + " only\n");
    return {
      id: name,
      title: name + " thread",
      cwd,
      updated: 20 - index,
      command: [process.env.ADE_APP!, "--fake-agent"],
    };
  });
  seedPrefs(home, { threadGroupsEnabled: true });
  seedIndex(home, threads);
  const { page } = await launch(home);
  const diff = page.getByTestId("diff");
  await expect(diff.getByTestId("review-file-actions-source.txt")).toBeVisible();
  await rowMenu(page, "source", "Organize", "Move to project…");
  const dialog = page.getByRole("dialog", { name: "Move to project" });
  await dialog.getByRole("radio", { name: /destination/ }).click({ timeout: 3000 });
  await dialog.getByRole("button", { name: "Move", exact: true }).click();
  await expect(diff.getByTestId("review-file-actions-destination.txt")).toBeVisible();
  await expect(diff.getByTestId("review-file-actions-source.txt")).toHaveCount(0);
});
