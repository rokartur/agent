import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { backToThread, expect, newHome, readIndex, seedIndex, test, workspaceViewport } from "./app";

function repository(cwd: string) {
  mkdirSync(cwd, { recursive: true });
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@t", ...args], { cwd, encoding: "utf8" }).trim();
  git("init", "-q", "-b", "main");
  writeFileSync(join(cwd, "tracked.txt"), "base");
  git("add", ".");
  git("commit", "-qm", "first");
  git("branch", "stable");
  writeFileSync(join(cwd, "tracked.txt"), "main");
  git("commit", "-qam", "second");
  return git;
}

function source(home: string, cwd: string) {
  seedIndex(home, [
    { id: "from", title: "Original", cwd, command: [process.env.ADE_APP!, "--fake-agent"], updated: 1 },
  ]);
}
const latest = (home: string, id: string) =>
  readIndex(home)
    .filter((entry) => entry.id === id && entry.kind === undefined)
    .at(-1);

for (const width of [1100, 720] as const)
  test(`a chosen ref is previewed before creating the session and a cancelled approval keeps the draft (${width}px)`, async ({
    launch,
  }) => {
    const home = newHome(),
      dir = join(home, "repo");
    const git = repository(dir);
    writeFileSync(join(dir, "agent.json"), JSON.stringify({ scripts: { setup: "echo done > note.txt" } }));
    source(home, dir);
    const app = await launch(home);
    const { page } = app;
    await workspaceViewport(page, width);
    // The initial Diff dock covers the editor when an open desktop workspace is narrowed.
    const sheet = page.getByRole("dialog", { name: "Workspace panel", exact: true });
    if (width === 720 && (await sheet.isVisible())) {
      await page.keyboard.press("Escape");
      await expect(sheet).toHaveCount(0);
    }
    const chat = page.getByTestId("chat");
    const draft = chat.getByRole("textbox", { name: "Message", exact: true });
    await draft.fill("unfinished task");
    await page.getByRole("button", { name: /^Choose workspace, / }).click();
    const dialog = page.getByRole("dialog", { name: "New session workspace" });
    await dialog.getByRole("radio", { name: "New worktree", exact: true }).click();
    await dialog.getByRole("button", { name: /Base branch|Start from/ }).click();
    await page.getByRole("option", { name: /stable/ }).click();
    await expect(dialog).toContainText("stable");
    const create = dialog.getByRole("button", { name: "Create session", exact: true });
    await create.click();
    const approval = page.getByRole("dialog", { name: "Run the setup script?" });
    await expect(approval).toContainText("echo done > note.txt");
    await approval.getByRole("button", { name: "Cancel" }).click();
    await expect(dialog).toBeVisible();
    expect(git("worktree", "list", "--porcelain").match(/^worktree /gm)).toHaveLength(1);
    expect(latest(home, "from")?.draft).toBe("unfinished task");
    await create.click();
    await approval.getByRole("button", { name: "Approve and run" }).click();
    await expect(chat).not.toHaveAttribute("data-thread", "from");
    const id = (await chat.getAttribute("data-thread"))!;
    await expect.poll(() => latest(home, id)?.setup_status).toBe("ready");
    const cwd = String(latest(home, id)?.cwd);
    expect(readFileSync(join(cwd, "tracked.txt"), "utf8")).toBe("base");
    expect(readFileSync(join(cwd, "note.txt"), "utf8").trim()).toBe("done");
    await expect(draft).toHaveValue("unfinished task");
    await backToThread(page);
    await expect(chat).toHaveAttribute("data-thread", "from");
    if (width === 720) await expect(draft).toBeFocused();
    await expect(draft).toHaveValue("unfinished task");
    await app.quit();
  });

test("one session spans only the chosen repositories and the shortcut opens the same controls", async ({ launch }) => {
  const home = newHome(),
    dir = join(home, "suite");
  for (const name of ["web", "api", "other"]) repository(join(dir, name));
  source(home, dir);
  const app = await launch(home);
  const { page } = app;
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "from");
  await page.keyboard.press("ControlOrMeta+Shift+x");
  const dialog = page.getByRole("dialog", { name: "New session workspace" });
  await expect(dialog.getByRole("radio", { name: "New worktree", exact: true })).toHaveAttribute(
    "aria-checked",
    "true",
  );
  for (const name of ["api", "web"]) await dialog.getByRole("checkbox", { name: new RegExp(name) }).check();
  await dialog.getByRole("checkbox", { name: /other/ }).uncheck();
  await dialog.getByRole("button", { name: "Create session", exact: true }).click();
  await expect(page.getByTestId("chat")).not.toHaveAttribute("data-thread", "from");
  const id = (await page.getByTestId("chat").getAttribute("data-thread"))!;
  await expect.poll(() => latest(home, id)?.setup_status).toBe("ready");
  const cwd = String(latest(home, id)?.cwd);
  expect(existsSync(join(cwd, "web", ".git"))).toBe(true);
  expect(existsSync(join(cwd, "api", ".git"))).toBe(true);
  expect(existsSync(join(cwd, "other"))).toBe(false);
  await app.quit();
});

test("project commands require a current approval and run in the correct checkout", async ({ launch }) => {
  const home = newHome(),
    dir = join(home, "scripts");
  repository(dir);
  const marker = join(dir, "selected.txt");
  const config = (text: string) =>
    writeFileSync(
      join(dir, "t3.json"),
      JSON.stringify({ scripts: [{ name: "Build widget", command: "echo " + text + " > selected.txt" }] }),
    );
  config("first");
  source(home, dir);
  const app = await launch(home);
  const { page } = app;
  const action = page.getByRole("button", { name: "Build widget", exact: true });
  await action.click();
  const confirm = page.getByRole("dialog", { name: "Run Build widget?" });
  await expect(confirm).toContainText("echo first > selected.txt");
  await confirm.getByRole("button", { name: "Cancel" }).click();
  expect(existsSync(marker)).toBe(false);
  await page.keyboard.press("ControlOrMeta+k");
  await page.getByText("Run Build widget", { exact: true }).click();
  await expect(confirm).toBeVisible();
  config("changed");
  await confirm.getByRole("button", { name: "Run in terminal" }).click();
  await expect(confirm.getByRole("alert")).toContainText("changed");
  expect(existsSync(marker)).toBe(false);
  await confirm.getByRole("button", { name: "Cancel" }).click();
  await action.click();
  await expect(confirm).toContainText("echo changed > selected.txt");
  await confirm.getByRole("button", { name: "Run in terminal" }).click();
  await expect.poll(() => existsSync(marker)).toBe(true);
  expect(readFileSync(marker, "utf8").trim()).toBe("changed");
  await app.quit();
});
