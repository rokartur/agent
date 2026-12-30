import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex } from "./app";
import { serve } from "./browser-helpers";
import { attentionTest as test } from "./sidebar-helpers";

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
test("project actions inherit by layer and invalid changes leave the last valid list", async ({ launch }) => {
  const home = newHome(),
    dir = join(home, "scripts");
  repository(dir);
  source(home, dir);
  const action = { name: "Build widget", id: "stable-id", command: "echo ran > proof.txt", icon: "test" };
  writeFileSync(join(dir, "t3.json"), JSON.stringify({ scripts: [action] }));
  const app = await launch(home),
    { page } = app;
  const set = (project: string | null, entries?: unknown[]) =>
    invoke(page, "set_setting_text", {
      project,
      path: ["defaultProjectScripts"],
      typed: entries ? JSON.stringify(entries) : "",
    });
  const list = async () =>
    ((await invoke(page, "worktree_actions", { project: dir })) as { actions: { source: string }[] }).actions.map(
      (a) => a.source,
    );
  expect(await list()).toEqual(["t3.json"]);
  await set(null, [action]);
  expect(await list()).toEqual(["Environment"]);
  await set(dir, [action]);
  expect(await list()).toEqual(["Project override"]);
  await expect(set(dir, [action, action])).rejects.toThrow(/unique/);
  await expect(set(dir, Array(51).fill(action))).rejects.toThrow(/50/);
  expect(await list()).toEqual(["Project override"]);
  await set(dir, []);
  expect(await list()).toEqual([]);
  await set(dir);
  expect(await list()).toEqual(["Environment"]);
  await set(null);
  expect(await list()).toEqual(["t3.json"]);
  await app.quit();
});
test("details, palette and a script key share approval and open the local preview only on run", async ({ launch }) => {
  const home = newHome(),
    dir = join(home, "actions");
  repository(dir);
  source(home, dir);
  mkdirSync(join(home, ".agents", "app"), { recursive: true });
  writeFileSync(
    join(home, ".agents", "app", "keybindings.json"),
    JSON.stringify([{ key: "mod+shift+9", command: "script.stable-id.run" }]),
  );
  const { child, port } = await serve(dir, { "/widget": "<title>Widget preview</title>" });
  try {
    const previewUrl = "http://127.0.0.1:" + port + "/widget";
    const action = {
      name: "Build widget",
      id: "stable-id",
      command: "echo ran > proof.txt",
      icon: "test",
      previewUrl,
      autoOpenPreview: true,
      stopOnSettle: true,
    };
    writeFileSync(join(dir, "t3.json"), JSON.stringify({ scripts: [action] }));
    const app = await launch(home),
      { page } = app;
    await expect(page.getByRole("button", { name: "Build widget", exact: true })).toBeVisible();
    const dialog = page.getByRole("dialog", { name: "Run Build widget?" });
    await page.keyboard.press("ControlOrMeta+Shift+9");
    await expect(dialog).toContainText(action.command);
    await dialog.getByRole("button", { name: "Cancel" }).click();
    await page.keyboard.press("ControlOrMeta+k");
    await page.getByRole("combobox", { name: "Command palette" }).fill("Run Build");
    await page.getByText("Run Build widget", { exact: true }).click();
    await dialog.getByRole("button", { name: "Cancel" }).click();
    await page.keyboard.press("ControlOrMeta+Shift+b");
    await page.getByRole("button", { name: "Run project action Build widget" }).click();
    await expect(dialog).toContainText(previewUrl);
    expect(existsSync(join(dir, "proof.txt"))).toBe(false);
    const address = page.getByRole("textbox", { name: "Address" });
    await expect(address).toHaveCount(0);
    await dialog.getByRole("button", { name: "Run in terminal" }).click();
    await expect.poll(() => existsSync(join(dir, "proof.txt"))).toBe(true);
    expect(readFileSync(join(dir, "proof.txt"), "utf8").trim()).toBe("ran");
    await expect(address).toHaveValue(previewUrl);
    await app.quit();
  } finally {
    child.kill();
  }
});

for (const ending of ["success", "failure", "main"] as const)
  test("settling a thread runs only approved actions in order and handles " + ending, async ({ launch }) => {
    const home = newHome(),
      dir = join(home, "repo"),
      cwd = ending === "main" ? dir : join(home, "topic");
    const git = repository(dir);
    if (cwd !== dir) git("worktree", "add", "-q", "-b", "topic", cwd);
    const commands = [
      "echo first > order.txt; sleep 1",
      ending === "failure" ? "echo failed >> order.txt; exit 4" : "echo second >> order.txt",
      "echo last >> order.txt",
    ];
    const scripts = [
      { id: "stable-id", name: "Build widget", command: "echo ran > proof.txt; sleep 20", stopOnSettle: true },
      ...commands.map((command, i) => ({ name: "Finalize " + i, command, runOnSettle: true })),
    ];
    writeFileSync(join(dir, "t3.json"), JSON.stringify({ scripts }));
    seedIndex(home, [
      { id: "from", title: "Original", cwd, project: dir, command: [process.env.ADE_APP!, "--fake-agent"], updated: 1 },
    ]);
    const app = await launch(home),
      { page } = app;
    for (const script of commands) await invoke(page, "worktree_approve", { project: dir, script });
    await expect(invoke(page, "worktree_settle", { project: dir, cwd })).rejects.toThrow();
    await page.getByRole("button", { name: "Build widget", exact: true }).click();
    await page.getByRole("button", { name: "Run in terminal" }).click();
    await expect.poll(() => existsSync(join(cwd, "proof.txt"))).toBe(true);
    const terminal = page.locator("[data-terminal]:visible");
    const original = await terminal.getAttribute("data-terminal");
    const row = page.locator('[data-session="from"]');
    await row.hover();
    await row.getByRole("button", { name: "Settle thread" }).click();
    await expect(page.getByTestId("sidebar-settled-shelf-toggle")).toContainText("1");
    await expect(page.locator('[data-terminal="' + original + '"]')).toHaveCount(0);
    if (ending === "main") {
      const result = (await invoke(page, "worktree_settle", { project: dir, cwd })) as { results: { kind: string }[] };
      expect(result.results.map((r) => r.kind)).toEqual(commands.map(() => "skipped_main_checkout"));
    } else {
      await expect(terminal).toHaveAttribute("data-terminal", /^from-settle/);
      await expect
        .poll(() => (existsSync(join(cwd, "order.txt")) ? readFileSync(join(cwd, "order.txt"), "utf8").trim() : ""))
        .toBe("first\n" + (ending === "success" ? "second" : "failed") + "\nlast");
    }
    expect(existsSync(join(dir, "order.txt"))).toBe(false);
    if (ending === "failure") {
      await expect(page.getByText("Project action failed", { exact: true })).toBeVisible();
      await expect(terminal).toHaveAttribute("data-terminal", /^from-settle/);
    } else await expect(page.locator('[data-terminal^="from-settle"]')).toHaveCount(0);
    await app.quit();
  });

for (const state of ["idle", "running", "background", "draft"] as const) {
  test("BAR-31: settling a thread with a " + state + " shell", async ({ launch }) => {
    test.skip(process.platform === "win32", "Unix PTY foreground process group");
    const home = newHome(),
      dir = join(home, "test-repo");
    repository(dir);
    source(home, dir);
    const { page, quit } = await launch(home, { SHELL: "/bin/sh", T3CODE_TERMINAL_SHELL: "/bin/sh" });
    try {
      await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "from");
      await page.getByRole("button", { name: "New terminal", exact: true }).click();
      const terminal = page.locator('[data-terminal^="from-"]:visible');
      await terminal.locator(".xterm-screen").click();
      await page.keyboard.type("echo ready > ready\n");
      await expect.poll(() => existsSync(join(dir, "ready"))).toBe(true);
      if (state === "draft") await page.keyboard.type("echo draft");
      if (state === "running" || state === "background") {
        await page.keyboard.type(
          "(echo started > running; sleep 15; echo done > done)" + (state === "background" ? " &" : "") + "\n",
        );
        await expect.poll(() => existsSync(join(dir, "running"))).toBe(true);
      }
      const row = page.locator('[data-session="from"]');
      await row.hover();
      await row.getByRole("button", { name: "Settle thread" }).click();
      await expect(page.getByTestId("sidebar-settled-shelf-toggle")).toContainText("1");
      if (state === "idle") await expect(terminal).toHaveCount(0);
      else {
        await expect(terminal).toBeVisible();
        if (state === "running" || state === "background") {
          await expect.poll(() => existsSync(join(dir, "done")), { timeout: 21000 }).toBe(true);
        } else {
          // The row's card opens over the terminal on a slow runner, and would take the click.
          await page.mouse.move(1, 1);
          await expect(page.getByRole("tooltip")).toHaveCount(0);
          await terminal.locator(".xterm-screen").click();
          await page.keyboard.type(" > draft\n");
          await expect
            .poll(() => existsSync(join(dir, "draft")) && readFileSync(join(dir, "draft"), "utf8").trim())
            .toBe("draft");
        }
      }
    } finally {
      await quit();
    }
  });
}
