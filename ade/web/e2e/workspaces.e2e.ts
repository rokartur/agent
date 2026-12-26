import { seedSettings } from "./sidebar-helpers";
import { memoryClipboard } from "./desktop-fixtures";
import { execFileSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import {
  backToThread,
  expect,
  invoke,
  newHome,
  readIndex,
  readSession,
  seedIndex,
  seedSession,
  test,
  workspaceViewport,
} from "./app";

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
    const observeProgress = width === 1100 && process.platform !== "win32";
    const setup = observeProgress ? "sleep 3; echo done > note.txt" : "echo done > note.txt";
    writeFileSync(join(dir, "agent.json"), JSON.stringify({ scripts: { setup } }));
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
    const attachment = chat.locator('[data-slot="attachment"][data-state="done"]');
    await chat
      .locator('input[type="file"]')
      .setInputFiles({ name: "notes.md", mimeType: "text/markdown", buffer: Buffer.from("original note") });
    await expect(attachment).toHaveCount(1);
    await page.getByRole("button", { name: /^Choose workspace, / }).click();
    const dialog = page.getByRole("dialog", { name: "New session workspace" });
    await dialog.getByRole("radio", { name: "New worktree", exact: true }).click();
    await dialog.getByRole("button", { name: /Base branch|Start from/ }).click();
    await page.getByRole("option", { name: /stable/ }).click();
    await expect(dialog).toContainText("stable");
    const create = dialog.getByRole("button", { name: "Create session", exact: true });
    await expect(create).toBeEnabled();
    const details = dialog.getByLabel("What will be created");
    await expect(details).toContainText(git("rev-parse", "stable").slice(0, 8));
    const [branch, path] = await details.locator("dd").allTextContents();
    expect(existsSync(path!)).toBe(false);
    await create.click();
    const approval = page.getByRole("dialog", { name: "Run the setup script?" });
    await expect(approval).toContainText("echo done > note.txt");
    await approval.getByRole("button", { name: "Cancel" }).click();
    await expect(dialog).toBeVisible();
    expect(git("worktree", "list", "--porcelain").match(/^worktree /gm)).toHaveLength(1);
    expect(latest(home, "from")?.draft).toBe("unfinished task");
    const files = latest(home, "from")?.draft_attachments as string[];
    expect(files).toHaveLength(1);
    expect(readFileSync(files[0]!, "utf8")).toBe("original note");
    await create.click();
    await approval.getByRole("button", { name: "Approve and run" }).click();
    await expect(chat).not.toHaveAttribute("data-thread", "from");
    const id = (await chat.getAttribute("data-thread"))!;
    if (observeProgress) {
      await expect(page.getByRole("region", { name: "Worktree creation" })).toHaveAttribute("aria-busy", "true");
    }
    await expect.poll(() => latest(home, id)?.setup_status, { timeout: 10000 }).toBe("ready");
    const cwd = String(latest(home, id)?.cwd);
    expect(cwd).toBe(path);
    expect(git("-C", cwd, "branch", "--show-current")).toBe(branch);
    const log = join(home, ".agents", "app", "sessions", id + ".log");
    const records = existsSync(log) ? readSession(home, id) : [];
    expect(records.some((record) => ["user", "turn_start"].includes((record.event as { type: string })?.type))).toBe(
      false,
    );
    expect(readFileSync(join(cwd, "tracked.txt"), "utf8")).toBe("base");
    expect(readFileSync(join(cwd, "note.txt"), "utf8").trim()).toBe("done");
    await expect(draft).toHaveValue("unfinished task");
    await expect(attachment).toHaveCount(1);
    expect(latest(home, id)?.draft_attachments).toEqual(files);
    await backToThread(page);
    await expect(chat).toHaveAttribute("data-thread", "from");
    await expect(attachment).toHaveCount(1);
    expect(latest(home, "from")?.draft_attachments).toEqual(files);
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
  const extend = (repository: string | null) =>
    invoke(page, "worktree_add_repository", { id, project: dir, repository });
  await expect(extend("../outside")).rejects.toThrow();
  await expect(extend("api")).rejects.toThrow();
  expect(await extend(null)).toEqual(["other"]);
  writeFileSync(join(dir, "other", "agent.json"), JSON.stringify({ scripts: { setup: "echo unexpected > marker" } }));
  const others = page.getByRole("button", { name: "Other repositories…" });
  if (!(await others.isVisible()))
    await page.getByRole("button", { name: "Toggle thread details panel" }).click({ timeout: 3000 });
  await others.click({ timeout: 4000 });
  const extra = page.getByRole("dialog", { name: "Other repositories" });
  await extra.getByRole("button", { name: "Add other" }).click();
  await expect(extra.getByRole("status")).toContainText("Added other.");
  expect(existsSync(join(cwd, "other", ".git"))).toBe(true);
  expect(existsSync(join(cwd, "other", "marker"))).toBe(false);
  expect(readFileSync(join(cwd, "other", "tracked.txt"), "utf8")).toBe("main");
  await extra.getByRole("button", { name: "Done" }).click();
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", id);
  expect(await extend(null)).toEqual([]);
  await expect(extend("other")).rejects.toThrow();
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
  await expect(confirm).toContainText(dir);
  await expect(confirm).toContainText("t3.json");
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

test("workspace shortcuts select the previous checkout and hide Git in scratch sessions", async ({ launch }) => {
  const home = newHome(),
    dir = join(home, "repo"),
    other = join(home, "prior");
  const git = repository(dir);
  git("worktree", "add", "-q", other, "stable");
  source(home, dir);
  const app = await launch(home);
  const { page } = app;
  const chat = page.getByTestId("chat");
  await expect(chat).toHaveAttribute("data-thread", "from");
  await page.keyboard.press("ControlOrMeta+Shift+l");
  const dialog = page.getByRole("dialog", { name: "New session workspace" });
  await expect(dialog.getByRole("radio", { name: "Existing worktree", exact: true })).toHaveAttribute(
    "aria-checked",
    "true",
  );
  await expect(dialog.getByRole("option", { name: /stable/ })).toHaveAttribute("aria-selected", "true");
  await dialog.getByRole("button", { name: "Create session", exact: true }).click();
  await expect(chat).not.toHaveAttribute("data-thread", "from");
  const id = (await chat.getAttribute("data-thread"))!;
  await expect.poll(() => String(latest(home, id)?.cwd)).toMatch(/[/\\]prior$/);
  expect(git("branch", "--show-current")).toBe("main");
  await app.quit();
  const scratchHome = newHome(),
    scratch = join(scratchHome, ".agents", "app", "scratch");
  mkdirSync(scratch, { recursive: true });
  source(scratchHome, scratch);
  const second = await launch(scratchHome);
  await expect(second.page.getByTestId("chat")).toHaveAttribute("data-thread", "from");
  await expect(second.page.getByRole("button", { name: /^Choose workspace,/ })).toHaveCount(0);
  await second.page.keyboard.press("ControlOrMeta+Shift+x");
  await expect(second.page.getByText("Open a local project first to choose a worktree.")).toBeVisible();
  await second.quit();
});

test("branch shortcut copies the selected base and refuses a change during a turn", async ({ launch }) => {
  const home = newHome(),
    dir = join(home, "repo");
  const git = repository(dir);
  source(home, dir);
  const app = await launch(home, { ADE_FAKE_CHUNKS: "100", ADE_FAKE_RATE: "5" });
  const { page } = app;
  const copied = await memoryClipboard(page);
  const chat = page.getByTestId("chat");
  await expect(chat).toHaveAttribute("data-thread", "from");
  await page.keyboard.press("ControlOrMeta+Shift+g");
  await page.getByRole("option", { name: /stable/ }).click();
  const dialog = page.getByRole("dialog", { name: "New session workspace" });
  await dialog.getByRole("button", { name: "Base branch: stable" }).click({ button: "right" });
  await page.getByRole("menuitem", { name: "Copy branch name" }).click();
  await expect.poll(copied).toEqual(["stable"]);
  await dialog.getByRole("button", { name: "Cancel", exact: true }).click();
  const field = chat.getByRole("textbox", { name: "Message", exact: true });
  await field.fill("running");
  // The shortcut in the step that first shows Stop, before the app reports the turn running: Stop is the turn.
  await field.evaluate(
    (input: HTMLTextAreaElement, mac) =>
      new Promise<void>((pressed) => {
        const shown = new MutationObserver(() => {
          if (!input.form!.querySelector('button[aria-label="Stop"]')) return;
          shown.disconnect();
          const key = { key: "G", code: "KeyG", shiftKey: true, metaKey: mac, ctrlKey: !mac };
          input.dispatchEvent(new KeyboardEvent("keydown", { ...key, bubbles: true, cancelable: true }));
          pressed();
        });
        shown.observe(input.form!, { subtree: true, childList: true, attributes: true });
        input.form!.requestSubmit();
      }),
    process.platform === "darwin",
  );
  const stop = chat.getByRole("button", { name: "Stop", exact: true });
  await expect(stop).toBeVisible();
  await expect(page.getByText("Wait for the current turn to finish before changing branches.")).toBeVisible();
  await expect(dialog).toHaveCount(0);
  expect(git("branch", "--show-current")).toBe("main");
  await stop.click();
  await app.quit();
});

test("GIT-03: a multi-repository plan is read-only and invalid selections cannot create partial layouts", async ({
  launch,
}) => {
  const home = newHome(),
    project = join(home, "suite"),
    web = join(project, "web"),
    api = join(project, "api"),
    outside = join(home, "outside");
  const repos = [web, api, outside].map(repository);
  writeFileSync(join(web, "agent.json"), JSON.stringify({ scripts: { setup: "echo ran > proof.txt" } }));
  source(home, project);
  const { page } = await launch(home);
  const id = "layoutcheck";
  const request = (repositories: string[], start_from = "main") => ({
    project,
    id,
    pick: { mode: "new", repositories, start_from, prefix: null },
  });
  const plan = async (repositories: string[], start?: string) =>
    (await invoke(page, "worktree_plan", request(repositories, start))) as {
      path: string;
      branch: string;
      problems: string[];
      warnings: string[];
    };
  const valid = await plan([web, api]);
  expect(valid.problems).toEqual([]);
  expect(valid.branch).toContain("api:");
  expect(valid.branch).toContain("web:");
  expect(valid.warnings.join(" ")).toContain("Unapproved setup");
  expect(await plan([web, api])).toEqual(valid);
  expect(existsSync(valid.path)).toBe(false);
  for (const [dirs, ref] of [
    [[], "main"],
    [[api, api], "main"],
    [[web, outside], "main"],
    [[web, api], "absent"],
  ] as [string[], string][]) {
    const blocked = await plan(dirs, ref);
    expect(blocked.problems.length).toBeGreaterThan(0);
    await expect(
      invoke(page, "workspace_session", { source: "from", id, pick: request(dirs, ref).pick, consent: null }),
    ).rejects.toThrow(blocked.problems[0]);
    expect(existsSync(valid.path)).toBe(false);
    expect(latest(home, id)).toBeUndefined();
    for (const git of repos) expect(git("worktree", "list", "--porcelain").match(/^worktree /gm)).toHaveLength(1);
  }
  expect(existsSync(join(web, "proof.txt"))).toBe(false);
});

test("PRJ-25: a missing, archived or remote source never creates a local checkout", async ({ launch }) => {
  const home = newHome(),
    dir = join(home, "repo");
  const git = repository(dir);
  const local = {
    id: "from",
    title: "Original",
    cwd: dir,
    command: [process.env.ADE_APP!, "--fake-agent"],
    updated: 3,
  };
  seedIndex(home, [
    local,
    { ...local, id: "other", updated: 2, archived: true },
    { ...local, id: "remote", updated: 1, command: [...local.command, "--on", "example.invalid"] },
  ]);
  const app = await launch(home);
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "from");
  for (const [source, error] of [
    ["missing", "The source conversation was closed"],
    ["remote", "Choose a local conversation to create a worktree on this computer."],
    ["other", "The source conversation changed"],
  ] as const) {
    const id = "refused" + source;
    await expect(
      invoke(app.page, "workspace_session", {
        source,
        id,
        pick: { mode: "new", start_from: "main", prefix: null, repositories: [] },
        consent: null,
      }),
    ).rejects.toThrow(error);
    expect(latest(home, id)).toBeUndefined();
    expect(git("worktree", "list", "--porcelain").match(/^worktree /gm)).toHaveLength(1);
  }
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

for (const action of ["Check again", "Change project folder", "Choose folder", "Continue without project"] as const)
  test(`BAR-54 PRJ-21: a missing folder recovers in the same session through ${action}`, async ({ launch }) => {
    const home = newHome(),
      missing = join(home, "missing"),
      target = join(home, "replacement");
    mkdirSync(target);
    const command = [process.env.ADE_APP!, "--fake-agent"];
    seedIndex(home, [
      {
        id: "from",
        title: "Original",
        cwd: missing,
        project: action === "Choose folder" ? home : "",
        command,
        updated: 3,
      },
      { id: "peer", title: "Peer", cwd: missing, command, updated: 2 },
      { id: "other", title: "Other checkout", cwd: home, project: missing, command, updated: 1 },
    ]);
    seedSession(home, "from", [
      { seq: 1, at: 1, event: { type: "user", text: "Keep my previous message", attachments: [] } },
    ]);
    const app = await launch(home, { ADE_FAKE_PICKED_FOLDER: target, ADE_FAKE_REPLY: "Recovered" });
    const { page } = app;
    const notice = page.getByRole("region", { name: "Missing folder" });
    await expect(notice).toContainText(missing);
    const draft = page.getByTestId("chat").getByRole("textbox", { name: "Message", exact: true });
    await draft.fill("Keep me");
    const check = notice.getByRole("button", { name: "Check again" });
    await check.click();
    await expect(notice).toContainText("still missing");
    if (action !== "Check again") await notice.getByRole("button", { name: action }).click();
    else {
      mkdirSync(missing);
      await check.click();
    }
    await expect(notice).toHaveCount(0);
    await expect(page.getByTestId("chat").getByText("Keep my previous message", { exact: true })).toBeVisible();
    await expect(draft).toHaveValue("Keep me");
    await draft.press("Enter");
    await expect(page.getByTestId("chat").locator('[data-row="text"]')).toHaveText([/Recovered/]);
    if (action === "Continue without project") {
      const session = latest(home, "from")!;
      expect(session.project).toBe(join(home, ".agents", "app", "scratch"));
      expect(String(session.cwd)).toMatch(/[/\\]scratch[/\\][a-f0-9]+$/);
      expect(existsSync(String(session.cwd))).toBe(true);
    } else await expect.poll(() => latest(home, "from")?.cwd).toBe(action === "Check again" ? missing : target);
    expect(latest(home, "peer")?.cwd).toBe(action === "Change project folder" ? target : missing);
    expect(latest(home, "other")?.cwd).toBe(home);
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

test("PRJ-18: failed setup can warm a verified agent but a pending prompt needs explicit confirmation", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "Uses a POSIX process marker.");
  const home = newHome(),
    dir = join(home, "repo");
  repository(dir);
  const marker = join(home, "warm.log");
  const command = [
    "/bin/sh",
    "-c",
    'if test -f setup.done; then echo ready >> "$1"; else echo early >> "$1"; fi; exec "$2" --fake-agent',
    "agent",
    marker,
    process.env.ADE_APP!,
  ];
  seedIndex(home, [{ id: "from", title: "Original", cwd: dir, command, updated: 1 }]);
  const setup =
    "echo started > waiting; for i in $(seq 1 400); do if [ -f release ]; then echo done > setup.done; exit 17; fi; sleep 0.1; done; exit 1";
  writeFileSync(join(dir, "agent.json"), JSON.stringify({ scripts: { setup } }));
  const app = await launch(home, { ADE_FAKE_REPLY: "After consent" });
  const { page } = app;
  const chat = page.getByTestId("chat");
  const draft = chat.getByRole("textbox", { name: "Message", exact: true });
  await draft.fill("Keep pending");
  await expect.poll(() => existsSync(marker)).toBe(true);
  await page.getByRole("button", { name: /^Choose workspace, / }).click();
  const dialog = page.getByRole("dialog", { name: "New session workspace" });
  await dialog.getByRole("radio", { name: "New worktree", exact: true }).click();
  await dialog.getByRole("button", { name: "Create session", exact: true }).click();
  await page.getByRole("button", { name: "Approve and run" }).click();
  await expect(chat).not.toHaveAttribute("data-thread", "from");
  const id = (await chat.getAttribute("data-thread"))!;
  const path = String(latest(home, id)?.cwd);
  await expect.poll(() => existsSync(join(path, "waiting"))).toBe(true);
  expect(readFileSync(marker, "utf8")).toBe("early\n");
  writeFileSync(join(path, "release"), "ok");
  await expect(chat.getByRole("region", { name: "Worktree setup" })).toContainText(/exit.*17/i);
  await expect.poll(() => readFileSync(marker, "utf8")).toBe("early\nready\n");
  await expect(invoke(page, "send_prompt", { id, text: "Keep pending", attachments: [] })).rejects.toThrow(
    /Setup failed.*draft is unchanged/,
  );
  await expect(draft).toHaveValue("Keep pending");
  await expect(chat.locator('[data-row="user"]')).toHaveCount(0);
  await page.getByRole("button", { name: "Continue without setup" }).click();
  await expect.poll(() => latest(home, id)?.setup_status).toBe("continued");
  await draft.press("Enter");
  await expect(chat.locator('[data-row="text"]')).toHaveText([/After consent/]);
  expect(readFileSync(marker, "utf8")).toBe("early\nready\n");
  await app.quit();
});

test("PRJ-18: the first prompt waits for successful setup", async ({ launch }) => {
  test.skip(process.platform === "win32", "Uses a POSIX process marker.");
  const home = newHome(),
    dir = join(home, "repo");
  repository(dir);
  const command = [
    "/bin/sh",
    "-c",
    'if test -f setup.done; then echo ready >> "$1"; else echo early >> "$1"; fi; exec "$2" --fake-agent',
    "agent",
    join(home, "agent-starts"),
    process.env.ADE_APP!,
  ];
  seedIndex(home, [{ id: "from", title: "Original", cwd: dir, command, updated: 1 }]);
  const setup =
    "echo started > waiting; for i in $(seq 1 400); do if [ -f release ]; then echo done > setup.done; exit 0; fi; sleep 0.1; done; exit 1";
  writeFileSync(join(dir, "agent.json"), JSON.stringify({ scripts: { setup } }));
  const app = await launch(home, { ADE_FAKE_REPLY: "After setup" });
  const { page } = app;
  const chat = page.getByTestId("chat");
  const draft = chat.getByRole("textbox", { name: "Message", exact: true });
  await draft.fill("Wait until ready");
  await expect.poll(() => existsSync(join(home, "agent-starts"))).toBe(true);
  await page.getByRole("button", { name: /^Choose workspace, / }).click();
  const dialog = page.getByRole("dialog", { name: "New session workspace" });
  await dialog.getByRole("radio", { name: "New worktree", exact: true }).click();
  await dialog.getByRole("button", { name: "Create session", exact: true }).click();
  await page.getByRole("button", { name: "Approve and run" }).click();
  await expect(chat).not.toHaveAttribute("data-thread", "from");
  const id = (await chat.getAttribute("data-thread"))!;
  const path = String(latest(home, id)?.cwd);
  await expect.poll(() => existsSync(join(path, "waiting"))).toBe(true);
  await draft.press("Enter");
  await expect(chat.locator('[data-row="text"]')).toHaveCount(0);
  expect(readFileSync(join(home, "agent-starts"), "utf8")).toBe("early\n");
  writeFileSync(join(path, "release"), "ok");
  await expect.poll(() => latest(home, id)?.setup_status).toBe("ready");
  await expect(chat.locator('[data-row="text"]')).toHaveText([/After setup/]);
  expect(readFileSync(join(home, "agent-starts"), "utf8")).toBe("early\nready\n");
  await app.quit();
});

test("PRJ-09: a typed commit leads the list, a missing configured ref stays visible and Local keeps a subfolder", async ({
  launch,
}) => {
  const home = newHome(),
    dir = join(home, "repo"),
    sub = join(dir, "sub");
  const git = repository(dir);
  mkdirSync(sub);
  writeFileSync(join(dir, "agent.json"), JSON.stringify({ worktree: { startFrom: "origin/unfetched" } }));
  source(home, sub);
  const sha = git("rev-parse", "stable").slice(0, 9);
  git("branch", "topic/" + sha);
  const app = await launch(home);
  const { page } = app;
  const chat = page.getByTestId("chat");
  await expect(chat).toHaveAttribute("data-thread", "from");
  await page.keyboard.press("ControlOrMeta+Shift+g");
  const refs = page.getByRole("listbox", { name: "Base ref" });
  await expect(refs.getByRole("option").first()).toContainText("origin/unfetched");
  const field = page.getByPlaceholder("Filter branches and tags");
  await field.fill(sha);
  await expect(refs.getByRole("option").first()).toContainText(sha + "commit");
  await field.press("Enter");
  const dialog = page.getByRole("dialog", { name: "New session workspace" });
  await expect(dialog.getByRole("button", { name: "Base branch: " + sha })).toBeVisible();
  await expect(dialog.getByLabel("What will be created")).toContainText(sha.slice(0, 8));
  await dialog.getByRole("radio", { name: "Local", exact: true }).click();
  await dialog.getByRole("button", { name: "Create session", exact: true }).click();
  await expect(chat).not.toHaveAttribute("data-thread", "from");
  const id = (await chat.getAttribute("data-thread"))!;
  expect(latest(home, id)?.cwd).toBe(sub);
  await app.quit();
});

for (const mode of ["manual", "static", "semantic", "custom"] as const) {
  test(`PRJ-08: opt-in branch naming after one turn uses a free name in ${mode} mode`, async ({ launch }) => {
    const home = newHome(),
      dir = join(home, "repo");
    const git = repository(dir);
    git("branch", "t3/add-project-search");
    writeFileSync(join(dir, "agent.json"), JSON.stringify({ worktree: { branchNamingMode: "semantic" } }));
    if (mode !== "manual")
      seedSettings(home, { worktree: { branchNamingMode: mode, branchNameInstructions: "Choose a team name" } });
    const model = mode === "semantic" || mode === "custom";
    test.skip(model && process.platform === "win32", "Uses a POSIX stub for the model side turn.");
    const bin = join(home, "bin");
    const generated = mode === "semantic" ? "feat/find-projects" : "team/custom-name";
    if (model) {
      mkdirSync(bin);
      const stub = join(bin, "agent");
      writeFileSync(
        stub,
        `#!/bin/sh
case "$PWD" in
  */ade-branch-name-*) echo generated >> "$HOME/generated"; export ADE_FAKE_REPLY="${generated}";;
esac
exec "$ADE_FIXTURE" --fake-agent
`,
      );
      chmodSync(stub, 0o700);
      seedIndex(home, [{ id: "from", title: "Original", cwd: dir, command: ["agent", "acp"], updated: 1 }]);
    } else source(home, dir);
    const app = await launch(
      home,
      model
        ? { PATH: bin + ":/usr/bin:/bin", ADE_FIXTURE: process.env.ADE_APP!, ADE_FAKE_REPLY: "Done." }
        : { ADE_FAKE_REPLY: "Done." },
      { inheritEnv: !model },
    );
    const { page } = app;
    const chat = page.getByTestId("chat");
    await expect(chat).toHaveAttribute("data-thread", "from");
    const preview = await invoke(page, "worktree_branch_preview", {
      project: dir,
      prefix: "t3/",
      name: "add-project-search",
    });
    expect(preview).toMatchObject({
      name: "t3/add-project-search",
      taken: true,
      suggestion: "t3/add-project-search-2",
    });
    await page.keyboard.press("ControlOrMeta+Shift+x");
    const dialog = page.getByRole("dialog", { name: "New session workspace" });
    await dialog.getByRole("radio", { name: "New worktree", exact: true }).click();
    await dialog.getByRole("button", { name: "Create session", exact: true }).click();
    await expect(chat).not.toHaveAttribute("data-thread", "from");
    const id = (await chat.getAttribute("data-thread"))!;
    await expect.poll(() => latest(home, id)?.setup_status).toBe("ready");
    const path = String(latest(home, id)?.cwd);
    const current = () => git("-C", path, "branch", "--show-current");
    expect(current()).toBe("ade/" + id);
    const draft = chat.getByRole("textbox", { name: "Message", exact: true });
    await draft.fill("Add project search");
    await draft.press("Enter");
    await expect(chat.locator('[data-row="text"]')).toHaveText([/Done/]);
    const expected = mode === "manual" ? "ade/" + id : model ? generated : "t3/add-project-search-2";
    await expect.poll(current, { timeout: 10000 }).toBe(expected);
    const shown = page.getByRole("button", { name: "Choose workspace, " + expected, exact: true });
    await expect(shown).toBeVisible();
    git("-C", path, "checkout", "-q", "--detach");
    await page.getByRole("button", { name: "Refresh diff", exact: true }).click();
    await expect(shown).toBeHidden();
    git("-C", path, "checkout", "-q", expected);
    await draft.fill("Keep branch unchanged");
    await draft.press("Enter");
    await expect(chat.locator('[data-row="text"]')).toHaveCount(2);
    expect(current()).toBe(expected);
    if (model) expect(readFileSync(join(home, "generated"), "utf8")).toBe("generated\n");
    expect(git("branch", "--show-current")).toBe("main");
    await app.quit();
  });
}

test("PRJ-09: workspace picker and attachment control align on a wide card", async ({ launch }) => {
  const home = newHome(),
    dir = join(home, "repo");
  repository(dir);
  source(home, dir);
  const app = await launch(home);
  const page = app.page;
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Emulation.setDeviceMetricsOverride", {
    width: 1920,
    height: 1080,
    deviceScaleFactor: 1,
    mobile: false,
  });
  const chat = page.getByTestId("chat");
  await expect(chat).toHaveAttribute("data-thread", "from");
  const picker = chat.getByRole("button", { name: /^Choose workspace,/ });
  const attach = chat.getByRole("button", { name: "Add files and more" });
  await expect(attach).toBeVisible();
  await expect(picker).toBeVisible();
  await expect
    .poll(async () => Math.abs((await picker.boundingBox())!.x - (await attach.boundingBox())!.x))
    .toBeLessThan(40);
  await app.quit();
});

test("PRJ-09: explicit picker bindings of 0.1.138 take priority over conflicting T3 defaults", async ({ launch }) => {
  const home = newHome(),
    dir = join(home, "repo");
  repository(dir);
  source(home, dir);
  writeFileSync(
    join(home, ".agents", "app", "keybindings.json"),
    JSON.stringify([
      { key: "mod+shift+g", command: "ade::PickWorkspace" },
      { key: "mod+shift+b", command: "ade::PickBranch" },
    ]),
  );
  const app = await launch(home);
  const page = app.page;
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "from");
  await page.keyboard.press("ControlOrMeta+Shift+g");
  const dialog = page.getByRole("dialog", { name: "New session workspace" });
  await expect(dialog).toBeVisible();
  await expect(page.getByRole("listbox", { name: "Base ref" })).toHaveCount(0);
  await dialog.getByRole("button", { name: "Cancel", exact: true }).click();
  await page.keyboard.press("ControlOrMeta+Shift+b");
  await expect(page.getByPlaceholder("Filter branches and tags")).toBeFocused();
  await expect(page.getByRole("listbox", { name: "Base ref" })).toBeVisible();
  await app.quit();
});

for (const state of ["cold", "warm", "starting", "switched"] as const) {
  test(`PRJ-13: the first prompt waits for checkout and setup in the original thread (${state})`, async ({
    launch,
  }) => {
    test.skip(process.platform === "win32", "Uses a POSIX process marker and setup gate.");
    const home = newHome(),
      dir = join(home, "repo");
    const git = repository(dir);
    source(home, dir);
    const marker = join(home, "launch.log");
    const consent =
      "echo waiting > pending; for i in $(seq 1 400); do [ -f release ] && exit 0; sleep 0.1; done; exit 1";
    writeFileSync(join(dir, "t3.json"), JSON.stringify({ defaultThreadEnvMode: "worktree" }));
    writeFileSync(join(dir, "agent.json"), JSON.stringify({ scripts: { setup: consent } }));
    const command = [
      "/bin/sh",
      "-c",
      'printf "%s|%s\\n" "$0" "$(pwd -P)" >> "$1"; if [ "$3" = starting ] && [ -f t3.json ]; then for i in $(seq 1 400); do [ -f unlock ] && break; sleep 0.1; done; fi; exec "$2" --fake-agent',
      "original",
      marker,
      process.env.ADE_APP!,
      state,
    ];
    const app = await launch(home);
    const { page } = app;
    await invoke(page, "worktree_approve", { project: dir, script: consent });
    const id = String(await invoke(page, "start_session", { command, cwd: dir }));
    expect(latest(home, id)?.cwd).toBe(dir);
    const starts = () => (existsSync(marker) ? readFileSync(marker, "utf8").trim().split("\n") : []);
    let pending: Promise<string> | undefined;
    if (state !== "cold") {
      pending = invoke(page, "warm_session", { id }).then(() => "ok", String);
      await expect.poll(starts).toHaveLength(1);
      if (state !== "starting") expect(await pending).toBe("ok");
      if (state === "switched")
        await invoke(page, "switch_agent", {
          id,
          command: command.map((item) => (item === "original" ? "other" : item)),
        });
    }
    expect(git("worktree", "list", "--porcelain").match(/^worktree /gm)).toHaveLength(1);
    const send = (text: string) => invoke(page, "send_prompt", { id, text, attachments: [] });
    const first = send("first in worktree").then(() => "sent", String);
    const path = () => String(latest(home, id)?.cwd);
    try {
      await expect.poll(() => existsSync(join(path(), "pending"))).toBe(true);
      expect(path()).not.toBe(dir);
      expect(latest(home, id)?.project).toBe(dir);
      expect(starts()).toHaveLength(state === "cold" ? 0 : 1);
      writeFileSync(join(dir, "unlock"), "ok");
      if (state === "starting") expect(await pending).toContain("closed");
    } finally {
      writeFileSync(join(dir, "unlock"), "ok");
      if (path() !== dir && existsSync(path())) writeFileSync(join(path(), "release"), "ok");
    }
    expect(await first).toBe("sent");
    const moved = path();
    expect(starts().at(-1)).toBe((state === "switched" ? "other" : "original") + "|" + realpathSync(moved));
    await send("second in worktree");
    expect(path()).toBe(moved);
    expect(git("worktree", "list", "--porcelain").match(/^worktree /gm)).toHaveLength(2);
    expect(starts()).toHaveLength(state === "cold" ? 1 : 2);
    const transcript = (await invoke(page, "session_records", { id })) as {
      records: Array<{ event: { type: string; text?: string } }>;
    };
    expect(transcript.records.filter((row) => row.event.type === "user").map((row) => row.event.text)).toEqual([
      "first in worktree",
      "second in worktree",
    ]);
    await app.quit();
  });
}

test("NAV-18 PRJ-09: ADE navigation defaults work without editing the shortcuts file", async ({ launch }) => {
  const home = newHome(),
    dir = join(home, "repo");
  repository(dir);
  source(home, dir);
  const app = await launch(home);
  const { page } = app;
  const file = join(home, ".agents", "app", "keybindings.json");
  const original = existsSync(file) ? readFileSync(file, "utf8") : null;
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "from");
  const toggle = async (enable: boolean) => {
    await page.keyboard.press("ControlOrMeta+Comma");
    const settings = page.getByRole("region", { name: "Settings" });
    await settings
      .getByRole("navigation", { name: "Settings pages" })
      .getByRole("button", { name: "Keybindings", exact: true })
      .click();
    const control = settings.getByRole("switch", { name: "Use ADE navigation shortcuts" });
    await expect(control).toHaveAttribute("aria-checked", String(!enable));
    await control.click();
    await expect(control).toHaveAttribute("aria-checked", String(enable));
    await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
    await page.keyboard.press("Escape");
    await expect(settings).toHaveCount(0);
  };
  await toggle(true);
  await page.keyboard.press("ControlOrMeta+Shift+j");
  const search = page.getByPlaceholder("Search the sessions...");
  await expect(search).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(search).toHaveCount(0);
  await page.keyboard.press("ControlOrMeta+Shift+g");
  const dialog = page.getByRole("dialog", { name: "New session workspace" });
  await expect(dialog).toBeVisible();
  await dialog.getByRole("button", { name: "Cancel", exact: true }).click();
  await page.keyboard.press("ControlOrMeta+Shift+b");
  const branches = page.getByRole("listbox", { name: "Base ref" });
  await expect(branches).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(branches).toHaveCount(0);
  await dialog.getByRole("button", { name: "Cancel", exact: true }).click();
  await expect(dialog).toHaveCount(0);
  await toggle(false);
  await page.keyboard.press("ControlOrMeta+Shift+g");
  await expect(branches).toBeVisible();
  expect(existsSync(file) ? readFileSync(file, "utf8") : null).toBe(original);
  await app.quit();
});
