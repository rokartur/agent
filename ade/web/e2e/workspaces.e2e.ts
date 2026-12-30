import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, readIndex, seedIndex, test } from "./app";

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
  await expect(confirm).toContainText(dir);
  await expect(confirm).toContainText("t3.json");
  await confirm.getByRole("button", { name: "Cancel" }).click();
  expect(existsSync(marker)).toBe(false);
  await page.keyboard.press("ControlOrMeta+k");
  await page.getByRole("combobox", { name: "Command palette" }).fill("Run Build");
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

test("PRJ-26: a changed checkout and automatic scripts cannot run through a manual project action", async ({
  launch,
}) => {
  const home = newHome(),
    dir = join(home, "repo");
  repository(dir);
  source(home, dir);
  const script = { name: "Test", command: "echo ran > written" };
  const config = (extra: object) =>
    writeFileSync(join(dir, "t3.json"), JSON.stringify({ scripts: [{ ...script, ...extra }] }));
  config({});
  const app = await launch(home);
  const current = async () =>
    ((await invoke(app.page, "worktree_actions", { project: dir })) as { actions: object[] }).actions[0]!;
  const command = (action: object, id = "from", cwd = dir) =>
    invoke(app.page, "worktree_action_command", { id, cwd, action });
  const first = await current();
  for (const [id, cwd] of [
    ["missing", dir],
    ["from", home],
  ] as const)
    await expect(command(first, id, cwd)).rejects.toThrow(
      "The session or working folder changed. Nothing ran. Reopen the session.",
    );
  config({ command: "echo changed > written" });
  await expect(command(first)).rejects.toThrow("The project script changed. Nothing ran.");
  for (const key of ["runOnWorktreeCreate", "runOnSettle"]) {
    config({ [key]: true });
    await expect(command(await current())).rejects.toThrow("The project script changed. Nothing ran.");
  }
  expect(existsSync(join(dir, "written"))).toBe(false);
  await app.quit();
});

test("PRJ-10: a duplicate session cannot take a checkout and closing during setup prevents delayed startup", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "Uses a POSIX shell marker for independent process observation.");
  const home = newHome(),
    dir = join(home, "repo");
  const git = repository(dir);
  const marker = join(home, "launch.log");
  const command = [
    "/bin/sh",
    "-c",
    'printf "%s\\n" "$PWD" >> "$1"; exec "$2" --fake-agent',
    "agent",
    marker,
    process.env.ADE_APP!,
  ];
  seedIndex(home, [{ id: "from", title: "Original", cwd: dir, command, updated: 1 }]);
  const consent = "echo started > waiting; for i in $(seq 1 400); do [ -f release ] && exit 0; sleep 0.1; done; exit 1";
  writeFileSync(join(dir, "agent.json"), JSON.stringify({ scripts: { setup: consent } }));
  const app = await launch(home);
  const { page } = app;
  const id = "gateproof";
  const request = {
    source: "from",
    id,
    pick: { mode: "new", start_from: "main", prefix: null, repositories: [] },
    consent,
  };
  await expect.poll(() => existsSync(marker)).toBe(true);
  await invoke(page, "workspace_session", request);
  const path = String(latest(home, id)?.cwd);
  await expect.poll(() => existsSync(join(path, "waiting"))).toBe(true);
  await expect(invoke(page, "workspace_session", request)).rejects.toThrow();
  expect(latest(home, id)?.cwd).toBe(path);
  expect(git("worktree", "list", "--porcelain").match(/^worktree /gm)).toHaveLength(2);
  const waiting = invoke(page, "warm_session", { id }).then(
    () => "unexpected launch",
    (error) => String(error),
  );
  await invoke(page, "close_session", { id });
  writeFileSync(join(path, "release"), "ok");
  await expect.poll(() => latest(home, id)?.setup_status).toBe("ready");
  const message = await waiting;
  expect(readFileSync(marker, "utf8").trim().split("\n")).toHaveLength(1);
  expect(message).toContain("closed");
  await app.quit();
});
