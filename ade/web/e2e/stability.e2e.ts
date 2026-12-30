import { execFileSync } from "node:child_process";
import { once } from "node:events";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import {
  expect,
  invoke,
  newHome,
  poppedTab,
  readIndex,
  seedDocked as seedIndex,
  test,
  withPopup,
  type Launch,
} from "./app";
import type { App as NativeApp } from "./gpui/app";
import { running, tree } from "./stability-metrics";

type App = Awaited<ReturnType<Launch>>;

async function start(launch: Launch) {
  const home = newHome();
  const cwd = join(home, "repo");
  mkdirSync(cwd);
  mkdirSync(join(home, "runs"));
  execFileSync("git", ["init", "-q", "-b", "main"], {
    cwd,
    env: { ...process.env, HOME: home, GIT_CONFIG_NOSYSTEM: "1" },
  });
  writeFileSync(join(cwd, "notes.txt"), "A line of text\n");
  writeFileSync(
    join(cwd, "example.svg"),
    '<svg xmlns="http://www.w3.org/2000/svg" width="17" height="9"><rect width="17" height="9"/></svg>',
  );
  seedIndex(home, [{ id: "cycles", title: "Cycles", cwd, updated: 1, command: [] }]);
  const open = async () => {
    const app = await launch(home, { SHELL: "/bin/sh" }, { inheritEnv: false });
    await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "cycles");
    return app;
  };
  return { home, cwd, open, app: await open() };
}

async function pop(app: App, kind: "files" | "terminal") {
  await app.page.locator('[data-tab^="' + kind + '"]').click({ button: "right" });
  await app.page.getByRole("menuitem", { name: "Pop out" }).click();
  return poppedTab(app.port, 2);
}

async function pidFrom(home: string, file: string) {
  const path = join(home, "runs", file);
  const read = () => (existsSync(path) ? Number(readFileSync(path, "utf8")) : 0);
  await expect.poll(read).toBeGreaterThan(1);
  return read();
}

async function stalePty(app: App, id: number) {
  await expect(invoke(app.page, "term_write", { id, data: "" })).rejects.toThrow("No terminal " + id + ".");
  await expect(invoke(app.page, "term_resize", { id, cols: 81, rows: 25 })).rejects.toThrow("No terminal " + id + ".");
}

const native = (app: App) => (app.browser as unknown as { native: NativeApp }).native;

async function terminalPopup(app: App, target: string) {
  await withPopup(app.port, target, (popup) => expect(popup.locator("[data-terminal]")).toBeVisible(), false);
}

// Opt in on macOS with ADE_TEST_CYCLES=N. No inspection or commands outside the process tree of this worker's app.
if (process.env.ADE_TEST_CYCLES !== undefined) {
  const count = Number(process.env.ADE_TEST_CYCLES);
  if (!Number.isSafeInteger(count) || count < 1) throw new Error("ADE_TEST_CYCLES must be a positive integer.");
  test("forced exit with a detached terminal leaves no shell, job or window and reopens the last draft", async ({
    launch,
  }) => {
    test.skip(process.platform !== "darwin", "The process probe uses macOS pgrep.");
    const { app, home, open } = await start(launch);
    const { page } = app;
    const draft = "Confirmed draft before forced exit";
    await page.getByTestId("chat").getByRole("textbox", { name: "Message", exact: true }).fill(draft);
    await expect.poll(() => readIndex(home).findLast((row) => row.id === "cycles")?.draft).toBe(draft);
    await page.getByRole("button", { name: "New terminal" }).click();
    await page.locator("[data-terminal]").click();
    await page.keyboard.type("echo $$ > ../runs/shell; sh -c 'echo $$ > ../runs/job; exec sleep 20'\n");
    const shell = await pidFrom(home, "shell");
    const job = await pidFrom(home, "job");
    await terminalPopup(app, await pop(app, "terminal"));
    const children = tree(app.process.pid!).slice(1);
    expect(children).toContain(shell);
    expect(children).toContain(job);
    const killed = once(app.process, "exit");
    app.process.kill("SIGKILL");
    expect(await killed).toEqual([null, "SIGKILL"]);
    await expect.poll(() => children.filter(running), { timeout: 10_000 }).toEqual([]);
    await expect.poll(() => native(app).ended).toBe(true);
    const reopened = await open();
    await expect(reopened.page.locator('[data-tab^="terminal:"]')).toHaveCount(0);
    await stalePty(reopened, 1);
    await expect(reopened.page.getByTestId("chat").getByRole("textbox", { name: "Message", exact: true })).toHaveValue(
      draft,
    );
    expect(await reopened.quit()).toBe(0);
  });
}
