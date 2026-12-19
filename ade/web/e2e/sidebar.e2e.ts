import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";
import { expect, newHome, readIndex, seedIndex, test } from "./app";

const session = (id: string, updated: number, more: Record<string, unknown> = {}) => ({
  id,
  title: id.toUpperCase(),
  cwd: process.cwd(),
  updated,
  command: [],
  ...more,
});

/** Each session's last record in the index: its section and whether it is archived. */
const filed = (home: string) => {
  const last = new Map<string, [string, boolean]>();
  for (const record of readIndex(home)) {
    if (record.kind === undefined)
      last.set(record.id as string, [String(record.section ?? "active"), !!record.archived]);
  }
  return Object.fromEntries(last);
};

test("three picked sessions archive with one action and one undo restores all three", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [
    session("a", 4, { section: "pinned" }),
    session("b", 3, { section: "settled" }),
    session("c", 2),
    session("d", 1),
  ]);
  const app = await launch(home);
  const before = filed(home);
  await app.page.getByRole("button", { name: "Group by project" }).click();
  const row = (id: string) => app.page.locator(`[data-session="${id}"]`);
  await expect(row("b")).toBeVisible();
  await row("a").click({ modifiers: ["ControlOrMeta"] });
  await row("c").click({ modifiers: ["Shift"] });
  await expect(app.page.getByRole("toolbar", { name: "Selected sessions" })).toContainText("3 selected");
  await app.page.getByTestId("archive-selected").click();
  await expect
    .poll(() => filed(home))
    .toEqual({
      a: ["pinned", true],
      b: ["settled", true],
      c: ["active", true],
      d: ["active", false],
    });
  await expect(row("a")).toHaveCount(0);
  await app.page.getByRole("status").getByRole("button", { name: "Undo" }).click();
  await expect.poll(() => filed(home)).toEqual(before);
  await expect(row("a")).toBeVisible();
  await app.quit();
});

test("a click on a row shows its session in the chat, and the chips filter the list", async ({ launch }) => {
  const home = newHome();
  const codex = ["/opt/bin/codex", "app-server"];
  seedIndex(home, [
    session("a", 1, { command: codex }),
    session("b", 2),
    session("c", 3, { command: codex }),
    session("d", 0, { command: codex, unread: true }),
  ]);
  const app = await launch(home);
  const row = (id: string) => app.page.locator(`[data-session="${id}"]`);
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "c");
  await row("a").click();
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  await expect(row("a")).toHaveAttribute("aria-current", "true");
  // A plain click on a row or a tab opens no context menu.
  await app.page.locator('[data-tab="chat"]').click();
  await expect(app.page.getByRole("menu")).toHaveCount(0);

  await app.page.getByRole("button", { name: "Filters" }).click();
  await app.page.getByRole("combobox", { name: "Agent" }).selectOption("codex");
  await expect(app.page.locator("[data-session]")).toHaveCount(3);
  await app.page.getByRole("combobox", { name: "Status" }).selectOption("Done");
  await expect(app.page.locator("[data-session]")).toHaveCount(1);
  await expect(row("d")).toBeVisible();
  await app.quit();
});

test("New session in a project's menu makes a session in its folder and shows it with an empty composer", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [session("a", 1)]);
  const app = await launch(home);
  await app.page.getByRole("button", { name: "Group by project" }).click();
  await app.page.getByLabel(`${basename(process.cwd())} project`).click({ button: "right" });
  await app.page.getByRole("menuitem", { name: "New session", exact: true }).click();
  const chat = app.page.getByTestId("chat");
  await expect(chat).not.toHaveAttribute("data-thread", "a");
  await expect.poll(() => readIndex(home).length).toBeGreaterThan(1);
  const made = readIndex(home).find((record) => record.kind === undefined && record.id !== "a");
  expect(made).toMatchObject({ cwd: process.cwd(), command: [] });
  await expect(chat).toHaveAttribute("data-thread", made!.id as string);
  await expect(chat.getByRole("textbox", { name: "Message" })).toHaveValue("");
  await app.quit();
});

test("New session in a worktree runs the approved setup script in a worktree of its own", async ({ launch }) => {
  const home = newHome();
  const repo = join(home, "repo");
  mkdirSync(repo);
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@t", ...args], { cwd: repo });
  git("init", "-q", "-b", "main");
  writeFileSync(join(repo, "agent.json"), JSON.stringify({ scripts: { setup: "echo made > made.txt" } }));
  git("add", ".");
  git("commit", "-q", "-m", "init");
  seedIndex(home, [session("a", 1, { cwd: repo })]);
  const app = await launch(home);
  await app.page.getByRole("button", { name: "Group by project" }).click();
  const chat = app.page.getByTestId("chat");
  const setup = app.page.getByRole("dialog", { name: "Run the worktree setup script?" });
  const ask = async () => {
    await app.page.getByLabel("repo project", { exact: true }).click({ button: "right" });
    await app.page.getByRole("menuitem", { name: "New session in a worktree" }).click();
    await expect(setup).toContainText("echo made > made.txt");
  };
  await ask();
  await setup.getByRole("button", { name: "Cancel" }).click();
  await expect(setup).toBeHidden();
  await expect(chat).toHaveAttribute("data-thread", "a");
  expect(readIndex(home).filter((record) => record.kind === undefined)).toHaveLength(1);

  await ask();
  await setup.getByRole("button", { name: "Skip setup" }).click();
  await expect(chat.getByText(/Worktree ready on /)).toBeVisible({ timeout: 30_000 });
  const skipped = await chat.getAttribute("data-thread");
  const skippedRecord = readIndex(home).find((record) => record.id === skipped)!;
  expect(existsSync(join(skippedRecord.cwd as string, "made.txt"))).toBe(false);

  await ask();
  await setup.getByRole("button", { name: "Run setup" }).click();
  await expect(chat).not.toHaveAttribute("data-thread", skipped!);
  await expect(chat.getByText(/Worktree ready on /)).toBeVisible({ timeout: 30_000 });
  const made = readIndex(home).find(
    (record) => record.kind === undefined && record.id !== "a" && record.id !== skipped,
  )!;
  expect(made.project).toBe(repo);
  expect(existsSync(join(made.cwd as string, "made.txt"))).toBe(true);
  await app.quit();
});
