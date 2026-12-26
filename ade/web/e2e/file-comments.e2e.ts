import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, newHome, readSession, seedIndex, test, type Launch } from "./app";

async function setup(launch: Launch) {
  const home = newHome();
  const cwd = join(home, "repo");
  mkdirSync(cwd);
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=Sample", "-c", "user.email=test@example.invalid", ...args], {
      cwd,
      env: { ...process.env, HOME: home, GIT_CONFIG_NOSYSTEM: "1" },
    });
  const md = "# Checklist\n\nRead the document\nand file a report.\n\n## End\n";
  git("init", "-q", "-b", "main");
  writeFileSync(join(cwd, "notes.md"), md);
  writeFileSync(join(cwd, "change.txt"), "old line\n");
  git("add", ".");
  git("commit", "-qm", "sample");
  writeFileSync(join(cwd, "change.txt"), "new line\n");
  seedIndex(home, [
    { id: "file-review", title: "File review", cwd, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
  const app = await launch(home, { ADE_FAKE_DICTATION: "who gets the report" }, { inheritEnv: false });
  const { page } = app;
  const files = page.getByTestId("files");
  const diff = page.getByTestId("diff");
  const messages = () =>
    readSession(home, "file-review")
      .map(({ event }) => event as { type: string; text?: string })
      .filter((event) => event.type === "user" && event.text?.includes("Review comments"))
      .map((event) => event.text!);
  const showFiles = () => page.locator('[data-tab="files"]').click();
  const showDiff = () => page.locator('[data-tab="diff"]').click();
  return { app, page, files, diff, cwd, md, messages, showFiles, showDiff };
}

test("a Markdown block and a changed line join the same uncommitted review without changing the file", async ({
  launch,
}) => {
  const { app, page, files, diff, cwd, md, messages, showFiles, showDiff } = await setup(launch);
  await diff.getByText("new line", { exact: true }).click();
  await page.keyboard.press("c");
  await page.keyboard.type("Keep this change");
  await diff.getByRole("button", { name: "Send comment" }).click();
  await expect(diff.getByRole("button", { name: "Send 1 comment" })).toBeVisible();
  await showFiles();
  await files.getByRole("treeitem", { name: /notes\.md/ }).click();
  await files.getByRole("button", { name: "Show rendered Markdown" }).click();
  const paragraph = files.getByText("Read the document and file a report.", { exact: true });
  await paragraph.hover();
  await files.getByRole("button", { name: "Comment on this block" }).click();
  const dialog = page.getByRole("dialog", { name: "Add review comment" });
  await expect(dialog).toContainText("notes.md:3-4");
  const field = dialog.getByRole("textbox", { name: "Review comment" });
  await expect(field).toBeFocused();
  await expect(dialog.getByRole("button", { name: "Add comment" })).toBeDisabled();
  await field.fill("Explain");
  await expect(dialog.getByRole("button", { name: "Start voice input" })).toBeVisible();
  // By default a press of 300 ms is push-to-talk, and a busy runner takes that long over a short one.
  await page.evaluate(() =>
    localStorage.setItem("agent.media.prefs.v1", JSON.stringify({ voiceShortcutMode: "toggle" })),
  );
  await field.press("ControlOrMeta+Shift+D");
  await expect(dialog.getByRole("button", { name: "Stop voice input" })).toBeVisible();
  await field.press("Escape");
  await expect(field).toHaveValue("Explain");
  await expect(dialog.getByRole("button", { name: "Start voice input" })).toBeVisible();
  await field.press("ControlOrMeta+Shift+D");
  await expect(dialog.getByRole("button", { name: "Stop voice input" })).toBeVisible();
  await field.press("ControlOrMeta+Shift+D");
  await expect(field).toHaveValue("Explain who gets the report");
  await field.press("ControlOrMeta+Enter");
  await expect(dialog).toHaveCount(0);
  await expect(files.getByRole("button", { name: "Send 2 comments" })).toBeVisible();
  expect(messages()).toEqual([]);
  await showDiff();
  await diff.getByRole("tab", { name: "/changes" }).click();
  await expect(diff.getByTestId("review-comments-bar")).toHaveCount(0);
  await diff.getByRole("tab", { name: "/git" }).click();
  await diff.getByRole("button", { name: "Send 2 comments" }).click();
  await expect.poll(messages).toHaveLength(1);
  expect(messages()[0]).toContain("- change.txt:1: Keep this change");
  expect(messages()[0]).toContain("- notes.md:3-4: Explain who gets the report");
  await showFiles();
  await expect(files.getByRole("button", { name: "Send 2 comments" })).toHaveCount(0);
  expect(readFileSync(join(cwd, "notes.md"), "utf8")).toBe(md);
  expect(await app.quit()).toBe(0);
});

test("comments in the source editor follow the selected lines, support cancellation, deletion and sending", async ({
  launch,
}) => {
  const { app, page, files, cwd, md, messages, showFiles } = await setup(launch);
  await showFiles();
  await files.getByRole("treeitem", { name: /notes\.md/ }).click();
  const editor = files.locator(".cm-content");
  await editor.focus();
  await page.keyboard.press("ControlOrMeta+Home");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Shift+ArrowDown");
  await page.keyboard.press("Shift+ArrowDown");
  const add = files.getByRole("button", { name: "Comment on selected lines" });
  const dialog = page.getByRole("dialog", { name: "Add review comment" });
  await add.click();
  const field = dialog.getByRole("textbox", { name: "Review comment" });
  await expect(dialog).toContainText("notes.md:3-4");
  await field.fill("Canceled");
  await field.press("Escape");
  await expect(dialog).toHaveCount(0);
  await add.click();
  await expect(field).toHaveValue("");
  await field.fill("Delete this draft");
  await dialog.getByRole("button", { name: "Add comment" }).click();
  await files.getByRole("button", { name: "Delete comment on notes.md:3-4" }).click();
  await expect(files.getByRole("button", { name: "Send 1 comment" })).toHaveCount(0);
  await add.click();
  await field.fill("Check instructions");
  await dialog.getByRole("button", { name: "Add comment" }).click();
  await files.getByRole("button", { name: "Send 1 comment" }).click();
  await expect.poll(messages).toHaveLength(1);
  expect(messages()[0]).toContain("- notes.md:3-4: Check instructions");
  expect(messages()[0]).not.toMatch(/Canceled|Delete this/);
  expect(readFileSync(join(cwd, "notes.md"), "utf8")).toBe(md);
  expect(await app.quit()).toBe(0);
});
