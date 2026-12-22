import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, invoke, newHome, readIndex, seedIndex, test } from "./app";

const session = (cwd: string, id: string, updated: number, more: Record<string, unknown> = {}) => ({
  id,
  title: id.toUpperCase(),
  cwd,
  updated,
  command: [],
  ...more,
});

/** One of ADE's own list switches. They take no room in T3 Code's sidebar: pointing at its footer shows them. */
async function sidebarSwitch(page: Page, name: string) {
  await page.locator(".sidebar-tools").hover();
  await page.getByRole("button", { name }).click();
}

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
    session(home, "a", 4, { section: "pinned" }),
    session(home, "b", 3, { section: "settled" }),
    session(home, "c", 2),
    session(home, "d", 1),
  ]);
  const app = await launch(home);
  const before = filed(home);
  await expect(app.page.locator('[data-session="a"]')).toBeVisible();
  await sidebarSwitch(app.page, "Group by project");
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
  const project = join(home, "other-project");
  mkdirSync(project);
  seedIndex(home, [
    session(project, "a", 1, { command: codex }),
    session(home, "b", 2),
    session(home, "c", 3, { command: codex }),
    session(home, "d", 0, { command: codex, unread: true }),
  ]);
  const app = await launch(home);
  const row = (id: string) => app.page.locator(`[data-session="${id}"]`);
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "c");
  await row("a").click();
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  await expect(row("a")).toHaveAttribute("aria-current", "true");
  // A row opens the conversation. The inline chat title has its own actions menu.
  await expect(app.page.getByRole("menu")).toHaveCount(0);
  await app.page.getByRole("button", { name: "Thread actions for A", exact: true }).click();
  await expect(app.page.getByRole("menu")).toBeVisible();
  await app.page.keyboard.press("Escape");
  await expect(app.page.getByRole("menu")).toHaveCount(0);

  await sidebarSwitch(app.page, "Filters");
  await app.page.getByRole("combobox", { name: "Project", exact: true }).selectOption(project);
  await expect(app.page.locator("[data-session]")).toHaveCount(1);
  await expect(row("a")).toBeVisible();
  await app.page.getByRole("button", { name: "Clear filters", exact: true }).click();
  await expect(app.page.locator("[data-session]")).toHaveCount(4);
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
  seedIndex(home, [session(home, "a", 1)]);
  const app = await launch(home);
  await sidebarSwitch(app.page, "Group by project");
  await app.page.getByRole("button", { name: `${basename(home)} project` }).click({ button: "right" });
  await app.page.getByRole("menuitem", { name: "New session", exact: true }).click();
  const chat = app.page.getByTestId("chat");
  await expect(chat).not.toHaveAttribute("data-thread", "a");
  await expect.poll(() => readIndex(home).length).toBeGreaterThan(1);
  const made = readIndex(home).find((record) => record.kind === undefined && record.id !== "a");
  expect(made).toMatchObject({ cwd: home, command: ["agent", "serve"] });
  await expect(chat).toHaveAttribute("data-thread", made!.id as string);
  await expect(chat.getByRole("textbox", { name: "Message" })).toHaveValue("");
  await app.quit();
});

test("BAR-67 missing folders use the row title even for unopened untitled sessions", async ({ launch }) => {
  const home = newHome();
  const gone = join(home, "gone");
  seedIndex(home, [
    session(gone, "missing", 1, { title: "" }),
    session(gone, "named", 2, { title: "Earlier work" }),
    session(gone, "archived", 3, { archived: true }),
    session(home, "current", 4),
  ]);
  const app = await launch(home);
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "current");
  const notices = app.page.locator(".sb-notice");
  await expect(notices).toHaveCount(2);
  for (const id of ["missing", "named"]) {
    const title = app.page.locator(`[data-session="${id}"] .sb-title`);
    await expect(title).toHaveText(id === "missing" ? "New session" : "Earlier work");
    await expect(
      notices.filter({ hasText: (await title.innerText()) + ": Folder " + gone + " is missing" }),
    ).toBeVisible();
  }
  await app.quit();
});

test("BAR-67 New session in a worktree runs the approved setup script in a worktree of its own", async ({ launch }) => {
  const home = newHome();
  const repo = join(home, "repo");
  mkdirSync(repo);
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@t", ...args], { cwd: repo });
  git("init", "-q", "-b", "main");
  const script =
    'for i in 1 2 3 4 5 6 7 8 9 10 11 12; do test -f "$HOME/release-setup" && break; sleep 1; done; echo made > made.txt';
  writeFileSync(join(repo, "agent.json"), JSON.stringify({ scripts: { setup: script } }));
  git("add", ".");
  git("commit", "-q", "-m", "init");
  seedIndex(home, [session(home, "a", 1, { cwd: repo })]);
  const app = await launch(home);
  await sidebarSwitch(app.page, "Group by project");
  const chat = app.page.getByTestId("chat");
  const setup = app.page.getByRole("dialog", { name: "Run the worktree setup script?" });
  const ask = async () => {
    await app.page.getByRole("button", { name: "repo project" }).click({ button: "right" });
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
  const notices = app.page.locator(".sb-notice");
  const row = app.page.locator(`[data-session="${await chat.getAttribute("data-thread")}"]`);
  try {
    await expect(notices).toContainText(["Running the setup script"]);
    // Compact project rows omit the metadata line. Check the step on the full card too.
    await sidebarSwitch(app.page, "Sort by attention");
    await expect(row.locator(".sb-state")).toHaveText("Running the setup script");
    await expect(notices.first()).toHaveText(
      (await row.locator(".sb-title").innerText()) + ": Running the setup script",
    );
  } finally {
    writeFileSync(join(home, "release-setup"), "");
  }
  await expect(notices).toHaveCount(0);
  await expect(chat.getByText(/Worktree ready on /)).toBeVisible({ timeout: 30_000 });
  const made = readIndex(home).find(
    (record) => record.kind === undefined && record.id !== "a" && record.id !== skipped,
  )!;
  expect(made.project).toBe(repo);
  expect(existsSync(join(made.cwd as string, "made.txt"))).toBe(true);
  await app.quit();
});

test("starting without a project gives each new chat its own folder", async ({ launch }) => {
  const home = newHome();
  const app = await launch(home);
  await app.page.getByRole("button", { name: "Start without a project" }).click();
  const chat = app.page.getByTestId("chat");
  await expect(chat.getByRole("textbox", { name: "Message" })).toBeVisible();
  const first = await chat.getAttribute("data-thread");
  await app.page.getByTitle("New session", { exact: true }).click();
  await expect(chat).not.toHaveAttribute("data-thread", first!);
  const second = await chat.getAttribute("data-thread");
  for (const id of [first, second]) {
    const folder = join(home, ".agents", "app", "scratch", id!);
    expect(existsSync(folder)).toBe(true);
    expect(readIndex(home)).toContainEqual(expect.objectContaining({ id, cwd: folder }));
  }
  await app.quit();
});

test("failed setup keeps stdout, stderr, exit code and the unsent draft after restart", async ({ launch }) => {
  const home = newHome();
  const repo = join(home, "work");
  mkdirSync(repo);
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@t", ...args], {
      cwd: repo,
      env: { ...process.env, HOME: home, GIT_CONFIG_NOSYSTEM: "1" },
    });
  git("init", "-q", "-b", "main");
  writeFileSync(
    join(repo, "agent.json"),
    JSON.stringify({
      scripts: { setup: "printf '%09000d\\n' 0; echo before-output; echo details-on-stderr >&2; exit 17" },
    }),
  );
  git("add", ".");
  git("commit", "-q", "-m", "init");
  seedIndex(home, [session(repo, "original", 1)]);
  const first = await launch(home);
  await sidebarSwitch(first.page, "Group by project");
  await first.page.getByRole("button", { name: "work project" }).click({ button: "right" });
  await first.page.getByRole("menuitem", { name: "New session in a worktree" }).click();
  await first.page.getByRole("button", { name: "Run setup" }).click();
  const thread = first.page.getByTestId("chat");
  await expect(thread).not.toHaveAttribute("data-thread", "original");
  const id = await thread.getAttribute("data-thread");
  const message = thread.getByRole("textbox", { name: "Message", exact: true });
  await message.fill("Keep the pending task");
  const log = thread.getByRole("region", { name: "Worktree setup" });
  await expect(log).toContainText("Earlier setup output omitted.");
  await expect(log).toContainText("before-output");
  await expect(log).toContainText("details-on-stderr");
  await expect(log).toContainText(/exit.*17/i);
  await expect.poll(() => readIndex(home).findLast((record) => record.id === id)?.draft).toBe("Keep the pending task");
  await first.quit();
  const next = await launch(home);
  const resumed = next.page.getByTestId("chat");
  await expect(resumed).toHaveAttribute("data-thread", id!);
  const restoredLog = resumed.getByRole("region", { name: "Worktree setup" });
  await expect(restoredLog).toContainText("Earlier setup output omitted.");
  await expect(restoredLog).toContainText("before-output");
  await expect(restoredLog).toContainText("details-on-stderr");
  await expect(restoredLog).toContainText(/exit.*17/i);
  await expect(restoredLog.getByRole("button", { name: "Continue without setup" })).toBeVisible();
  await expect(
    invoke(next.page, "send_prompt", { id, text: "Keep the pending task", attachments: [] }),
  ).rejects.toThrow(/Setup failed.*draft is unchanged/);
  await expect(resumed.getByRole("textbox", { name: "Message", exact: true })).toHaveValue("Keep the pending task");
  await next.quit();
});
