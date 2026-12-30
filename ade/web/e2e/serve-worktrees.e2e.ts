import type { Locator, Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { invoke, readIndex } from "./app";
import { capture, chat, dialog, openSource, replies, submit } from "./serve-command-fixture";
import { expect, test, transcriptOf, type Shared } from "./serve-fixture";

// sandbox() created this repository and supplied a private Git configuration and an isolated HOME.
function repository({ cwd, env }: Shared) {
  const git = (...args: string[]) => execFileSync("git", args, { cwd, env, encoding: "utf8" }).trim();
  writeFileSync(join(cwd, "tracked.txt"), "Initial contents.\n");
  writeFileSync(join(cwd, ".gitignore"), "ignored.tmp\n");
  git("add", "--", "tracked.txt", ".gitignore");
  git("-c", "user.name=Agent example", "-c", "user.email=example@invalid.test", "commit", "-qm", "Initial fixture");
  git("branch", "spare");
  return git;
}

function logPath(shared: Shared, session: string) {
  return join(shared.home, ".agents", "sessions", session + ".jsonl");
}

async function open(page: Page, command = "/worktree") {
  await submit(page, command + " ");
  const panel = dialog(page, command.split(" ")[0]!);
  await expect(panel).toBeVisible();
  return panel;
}

async function done(panel: Locator) {
  await panel.getByRole("button", { name: "Done" }).click();
  await expect(panel).toHaveCount(0);
}

test("/worktree D asks before removal and checks the list and files again before deleting", async ({ shared }) => {
  const git = repository(shared);
  const checkout = shared.cwd + "-review";
  git("worktree", "add", "-q", "-b", "review", checkout);
  const { page, server } = await openSource(shared);
  const ignored = join(checkout, "ignored.tmp");
  writeFileSync(ignored, "Review before removing.\n");
  const panel = dialog(page, "/worktree");
  const text = panel.locator("pre");
  const branch = panel.getByRole("button", { name: /^review · / });
  const confirm = panel.getByRole("button", { name: "Remove worktree", exact: true });
  const ask = async () => {
    await open(page);
    await expect(panel.getByRole("button", { name: /^Remove / })).toHaveCount(1);
    await branch.press("d");
    await expect(text).toContainText("Remove worktree review at " + checkout + "?");
    await expect(text).toContainText("Its ignored files go with it. The branch stays.");
    await expect(confirm).toBeEnabled();
    expect(existsSync(ignored)).toBe(true);
  };
  await ask();
  await capture(page, "worktree-removal");
  await confirm.dispatchEvent("keydown", { key: "d", code: "KeyD", repeat: true, bubbles: true });
  await expect(confirm).toBeVisible();
  await panel.getByRole("button", { name: "Cancel" }).click();
  await expect(text).toHaveText("Kept the worktree.");
  await done(panel);
  expect(readFileSync(ignored, "utf8")).toContain("Review before removing.");

  await ask();
  git("branch", "new-branch");
  await confirm.click();
  await expect(panel.getByRole("alert")).toContainText("worktree selection changed or expired");
  await done(panel);
  expect(existsSync(ignored)).toBe(true);
  const dirty = join(checkout, "tracked.txt");
  writeFileSync(dirty, "Uncommitted edits.\n");
  await ask();
  await confirm.click();
  await expect(panel.getByRole("alert")).toContainText(/modified|untracked|changes|dirty/);
  await done(panel);
  expect(readFileSync(dirty, "utf8")).toBe("Uncommitted edits.\n");
  writeFileSync(dirty, "Initial contents.\n");
  await ask();
  await page.keyboard.press("d");
  await expect(text).toHaveText("Removed " + checkout);
  await done(panel);
  expect(existsSync(checkout)).toBe(false);
  expect(git("branch", "--list", "review").trim()).toBe("review");
  expect(git("worktree", "list", "--porcelain").match(/^worktree /gm)).toHaveLength(1);
  expect(server.history()).toHaveLength(2);
  expect(shared.model.requests).toHaveLength(1);
});

for (const name of ["Write", "Code"] as const) {
  test(
    "/changes follows the line saved by " + name + " through a manual edit and a full restart",
    async ({ shared }) => {
      repository(shared);
      const { cwd, home, model } = shared;
      if (name === "Code") {
        const settings = join(home, ".agents", "settings.json");
        writeFileSync(settings, JSON.stringify({ ...JSON.parse(readFileSync(settings, "utf8")), code_mode: true }));
      }
      const { app, page, id, server } = await openSource(shared);
      const file = "orchard.md";
      const path = join(cwd, file);
      const first = "123456789\n";
      const manual = "Manually added prefix.\n";
      const content = { file_path: file, content: first };
      const code = 'await tool("Write",' + JSON.stringify(content) + '); throw new Error("After writing");';
      const marks = async (window: Page) =>
        (await transcriptOf(window, id)).records.flatMap((row) => (row.event.type === "wrote" ? [row.event] : []));
      const snapshot = (window: Page) =>
        invoke(window, "review_snapshot", { id, scope: { kind: "session" }, checkout: null, ignoreWhitespace: false });
      model.replies.push(
        { tool: { id: "save-orchard", name, input: name === "Write" ? content : { code } } },
        { text: "Saved the orchard entry." },
      );
      await submit(page, "Write an orchard entry.");
      const allow = chat(page).getByRole("button", { name: "Allow once", exact: true });
      await expect(allow).toBeVisible();
      expect(existsSync(path)).toBe(false);
      await allow.click();
      await expect(replies(page).last()).toContainText("Saved the orchard entry.");
      await expect.poll(() => server.observer.lines.filter((row) => row.turn === "end")).toHaveLength(2);
      expect(readFileSync(path, "utf8")).toBe(first);
      const expected = [{ type: "wrote", path, first: 0, removed: 0, added: 1, hashes: [0xcbf43926] }];
      expect(await marks(page)).toEqual(expected);
      expect(await snapshot(page)).toMatchObject({ authored_files: [file], agent_lines: { [file]: [1] } });
      if (name === "Code") {
        expect(model.requests.at(-1)?.messages.at(-1)?.content).toContainEqual(
          expect.objectContaining({ type: "tool_result", tool_use_id: "save-orchard", is_error: true }),
        );
      }
      const history = server.history();
      await app.quit();
      await shared.stopServer();
      writeFileSync(path, manual + first);
      const reopened = await shared.open();
      await expect(chat(reopened.page)).toHaveAttribute("data-thread", id);
      await expect(replies(reopened.page).last()).toContainText("Saved the orchard entry.");
      const live = await shared.attach();
      expect(live.pid).not.toBe(server.pid);
      expect(live.session).toBe(server.session);
      expect(live.history()).toEqual(history);
      expect(await marks(reopened.page)).toEqual(expected);
      expect(await snapshot(reopened.page)).toMatchObject({ authored_files: [file], agent_lines: { [file]: [2] } });
      expect(JSON.stringify(live.observer.lines)).not.toContain(manual.trim());
      expect(readFileSync(logPath(shared, live.session), "utf8")).not.toContain(manual.trim());
      expect(readFileSync(path, "utf8")).toBe(manual + first);
      expect(model.requests).toHaveLength(3);
    },
  );
}

test("TOOL-03: accept edits still asks before replacing a file outside the project", async ({ shared }) => {
  const file = join(shared.home, "another-project.txt");
  writeFileSync(file, "original");
  const { page, server } = await openSource(shared, { trustProject: true });
  await submit(page, "/permissions edits ");
  await dialog(page, "/permissions").getByRole("button", { name: "Done" }).click();
  await expect(page.getByRole("button", { name: /^Mode: accept edits$/i })).toBeVisible();
  for (const [id, choice] of [
    ["declined", "Reject"],
    ["confirmed", "Allow once"],
  ] as const) {
    shared.model.replies.push({ tool: { name: "Write", id, input: { file_path: file, content: "replacement" } } });
    if (id === "confirmed") shared.model.replies.push({ text: "Finished " + id });
    await submit(page, "Write outside the project " + id);
    const button = chat(page).getByRole("button", { name: choice, exact: true });
    await expect(button).toBeVisible();
    expect(readFileSync(file, "utf8")).toBe("original");
    await button.click();
    if (id === "declined") {
      await expect.poll(() => server.observer.lines.some((line) => line.stopReason === "cancelled")).toBe(true);
    } else await expect(replies(page).last()).toContainText("Finished " + id);
    expect(readFileSync(file, "utf8")).toBe(id === "declined" ? "original" : "replacement");
  }
});

test("DIFF-15: a worktree is discarded while its Agent CLI session and a terminal are open in it", async ({
  shared,
}) => {
  const git = repository(shared);
  const { home, cwd, model } = shared;
  writeFileSync(join(cwd, "t3.json"), JSON.stringify({ defaultThreadEnvMode: "worktree" }));
  const { page } = await shared.open();
  const id = String(await invoke(page, "start_session", { command: ["agent", "serve"], cwd }));
  model.replies.push({ text: "Ready to be thrown away." });
  await invoke(page, "send_prompt", { id, text: "Look around.", attachments: [] });
  const tree = String(readIndex(home).findLast((row) => row.id === id)?.cwd);
  expect(tree).not.toBe(cwd);
  await page.locator(`[data-session="${id}"]`).first().click();
  await expect(replies(page).last()).toContainText("Ready to be thrown away.");
  await page.getByRole("button", { name: "New terminal" }).click();
  await page.locator("[data-terminal]").click();
  await page.keyboard.type("echo open> ignored.tmp\n");
  await expect.poll(() => existsSync(join(tree, "ignored.tmp"))).toBe(true);
  const finish = (confirmed: unknown) =>
    invoke(page, "worktree_finish", { id, merge: false, confirmed }) as Promise<{ removed: boolean }>;
  expect(await finish(await finish(null))).toMatchObject({ removed: true });
  expect(existsSync(tree)).toBe(false);
  expect(git("worktree", "list", "--porcelain").match(/^worktree /gm)).toHaveLength(1);
  expect(git("branch", "--list", "ade/*")).toBe("");
});
