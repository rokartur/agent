import { execFileSync } from "node:child_process";
import { once } from "node:events";
import { existsSync, mkdirSync, readFileSync, unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import {
  closeTarget,
  expect,
  invoke,
  newHome,
  pageTargets,
  poppedTab,
  readIndex,
  seedDocked as seedIndex,
  test,
  withPopup,
  type Launch,
} from "./app";
import type { Page } from "@playwright/test";
import type { App as NativeApp } from "./gpui/app";
import { entities, entityTypes, idle, running, tree } from "./stability-metrics";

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

async function filePopup(app: App, cwd: string, target: string) {
  let timing = { addedMs: 0, removedMs: 0 };
  const look = async (popup: Page) => {
    const listed = (name: string) => popup.getByTestId("files").getByRole("treeitem", { name }).count();
    await expect.poll(() => listed("notes.txt")).toBe(1);
    const file = join(cwd, "added.txt");
    const change = async (present: boolean) => {
      const start = performance.now();
      if (present) writeFileSync(file, "watch notification\n");
      else unlinkSync(file);
      const attempts: number[] = [];
      try {
        await expect
          .poll(async () => {
            const matches = (await listed("added.txt")) === Number(present);
            attempts.push(Math.round(performance.now() - start));
            return matches;
          })
          .toBe(true);
      } catch (error) {
        const fresh = await invoke(app.page, "session_listing", { id: "cycles" }).catch(() => null);
        const listing = (fresh as { paths: string[] } | null)?.paths.includes("added.txt");
        console.log("File notification failed", JSON.stringify({ present, disk: existsSync(file), listing, attempts }));
        throw error;
      }
      return attempts.at(-1)!;
    };
    timing = { addedMs: await change(true), removedMs: await change(false) };
  };
  await withPopup(app.port, target, look, false);
  // Close while there are still watch notifications in flight. A late
  // notification must neither retain this target nor suppress the next refresh.
  const final = join(cwd, "closing.txt");
  writeFileSync(final, "closing\n");
  try {
    await closeTarget(app.port, target);
  } finally {
    unlinkSync(final);
  }
  return timing;
}

async function terminalPopup(app: App, target: string) {
  await withPopup(app.port, target, (popup) => expect(popup.locator("[data-terminal]")).toBeVisible(), false);
}

async function filesAndPreview(app: App, cwd: string) {
  const tab = app.page.locator('[data-tab="files"]');
  await tab.click();
  const files = app.page.getByTestId("files");
  const back = files.getByRole("button", { name: "Back to the files" });
  await files.getByRole("treeitem", { name: /notes\.txt/ }).click();
  await expect(files.locator(".cm-content")).toHaveText("A line of text");
  await back.click();
  await files.getByRole("treeitem", { name: /example\.svg/ }).click();
  const image = files.getByRole("img", { name: "example.svg" });
  await expect.poll(() => image.evaluate((img) => (img as HTMLImageElement).naturalWidth)).toBe(17);
  await back.click();
  const target = await pop(app, "files");
  const timing = await filePopup(app, cwd, target);
  await expect(tab).toHaveCount(1);
  await app.page.locator('[data-tab="diff"]').click();
  return timing;
}

async function terminal(app: App, home: string, id: number) {
  const { page } = app;
  const tab = page.locator('[data-tab^="terminal:"]');
  await page.getByRole("button", { name: "New terminal" }).click();
  await page.locator("[data-terminal]").click();
  await page.keyboard.type("echo $$ > ../runs/start-" + id + "\n");
  const pid = await pidFrom(home, "start-" + id);
  await invoke(page, "term_write", { id, data: "" });
  if (id > 1) await stalePty(app, id - 1);
  const target = await pop(app, "terminal");
  await terminalPopup(app, target);
  await closeTarget(app.port, target);
  await expect(tab).toHaveCount(1);
  await page.locator("[data-terminal]").click();
  await page.keyboard.type("echo $$ > ../runs/return-" + id + "\n");
  expect(await pidFrom(home, "return-" + id)).toBe(pid);
  await tab.click({ button: "right" });
  await page.getByRole("menuitem", { name: "Close", exact: true }).click();
  await page
    .getByRole("dialog", { name: "Close this terminal?" })
    .getByRole("button", { name: "Close terminal" })
    .click();
  await expect(tab).toHaveCount(0);
  await expect(page.locator(".xterm")).toHaveCount(0);
  await expect.poll(() => running(pid)).toBe(false);
  await stalePty(app, id);
}

// Opt in on macOS with ADE_TEST_CYCLES=N. No inspection or commands outside the process tree of this worker's app.
if (process.env.ADE_TEST_CYCLES !== undefined) {
  const count = Number(process.env.ADE_TEST_CYCLES);
  if (!Number.isSafeInteger(count) || count < 1) throw new Error("ADE_TEST_CYCLES must be a positive integer.");
  test("repeated files, previews, terminal windows and returns release PTYs and subscriptions", async ({
    launch,
  }, info) => {
    test.skip(process.platform !== "darwin", "This sampler uses macOS ps, pgrep and lsof.");
    test.setTimeout(60_000 + 30_000 * count);
    const { app, cwd, home } = await start(launch);
    const samples: Awaited<ReturnType<typeof idle>>[] = [];
    const notifications: Awaited<ReturnType<typeof filesAndPreview>>[] = [];
    let first: Record<string, number> | undefined;
    const warmup = 2;
    const interval = Math.ceil(count / 5);
    try {
      for (let id = 1; id <= warmup + count; id++) {
        notifications.push(await filesAndPreview(app, cwd));
        await terminal(app, home, id);
        await expect.poll(() => pageTargets(app.port)).toHaveLength(1);
        const cycles = id - warmup;
        if (cycles < 0 || (cycles % interval !== 0 && cycles !== count)) continue;
        const sample = await idle(native(app), app.process.pid!, cycles);
        samples.push(sample);
        console.log("App stability", JSON.stringify(sample));
        const types = await entityTypes(native(app));
        first ??= types;
        const more = Object.entries(types).filter(([name, alive]) => alive > (first![name] ?? 0));
        if (more.length) console.log("More than at first", JSON.stringify(Object.fromEntries(more)));
        await expect.poll(() => entities(native(app))).toBeLessThanOrEqual(samples[0]!.entities);
        expect(sample.children).toBeLessThanOrEqual(samples[0]!.children);
        expect(sample.mainFds).toBeLessThanOrEqual(samples[0]!.mainFds + 4);
      }
    } finally {
      await info.attach("stability", {
        body: JSON.stringify({ warmup, samples, notifications }),
        contentType: "application/json",
      });
    }
    expect(await app.quit()).toBe(0);
  });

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
