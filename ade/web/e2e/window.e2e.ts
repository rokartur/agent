import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, rmSync, unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { closeTarget, expect, invoke, newHome, pageTargets, readIndex, readSession, seedIndex, test } from "./app";
import type { Page } from "@playwright/test";

const session = (id: string, title: string, updated: number) => ({
  id,
  title,
  cwd: process.cwd(),
  updated,
  command: [],
});
const tabs = (active: number, children: unknown[]) => ({
  panel_name: "TabPanel",
  info: { tabs: { active_index: active } },
  children,
});
const panel = (name: string, state: unknown = null) => ({ panel_name: name, info: { panel: state }, children: [] });

/** A layout as the gpui ADE writes it: the chat and a lane side by side, the diff, files and overview on the right. */
const gpuiLayout = {
  kind: "layout",
  id: null,
  dock: {
    version: 1,
    center: {
      panel_name: "StackPanel",
      info: { stack: { sizes: [600, 600], axis: 0 } },
      children: [tabs(0, [panel("Chat")]), tabs(0, [panel("Lane", { session: "second" })])],
    },
    right_dock: {
      panel: tabs(0, [panel("Diff"), panel("Files"), panel("Overview")]),
      placement: "Right",
      size: 360,
      open: true,
    },
    bottom_dock: { panel: tabs(0, []), placement: "Bottom", size: 240, open: false },
  },
};

const lastLayout = (home: string) =>
  readIndex(home).findLast((record) => record.kind === "layout")?.dock as
    | { version: number; layout?: unknown }
    | undefined;
const savedWithout = (home: string, kind: string) => {
  const saved = lastLayout(home);
  return saved?.version === 2 && !JSON.stringify(saved.layout).includes(`"kind":"${kind}"`);
};
const box = async (page: Page, selector: string) => (await page.locator(selector).boundingBox())!;
const inDock = (page: Page, key: string) =>
  page.evaluate(
    (key) => document.querySelector(`[data-tab="${key}"]`)?.closest("[data-dock]")?.getAttribute("data-dock") ?? null,
    key,
  );

test("a layout the gpui ADE wrote opens, and a lane comes back after a restart with its session", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [session("first", "First", 2), session("second", "Second", 1), gpuiLayout]);
  let app = await launch(home);
  const lane = app.page.locator('[data-tab="lane:second"]');
  await expect(lane).toHaveText("Second");
  expect((await box(app.page, '[data-tab="lane:second"]')).x).toBeGreaterThan(
    (await box(app.page, '[data-tab="chat"]')).x,
  );
  expect(await inDock(app.page, "overview")).toBe("right");
  // Beside the sidebar the panes still fit the window: CI's macOS runner opens it 1024 px wide.
  const overflow = await app.page.evaluate(() =>
    Math.max(
      ...[...document.querySelectorAll("section[data-group]")].map((group) => group.getBoundingClientRect().right),
    ),
  );
  expect(overflow).toBeLessThanOrEqual(await app.page.evaluate(() => innerWidth));

  // Under the chat now, by dragging its tab to the bottom edge of the chat's group.
  const chatGroup = await box(app.page, 'section[data-group]:has([data-tab="chat"])');
  const from = await box(app.page, '[data-tab="lane:second"]');
  await app.page.mouse.move(from.x + from.width / 2, from.y + from.height / 2);
  await app.page.mouse.down();
  await app.page.mouse.move(chatGroup.x + chatGroup.width / 2, chatGroup.y + chatGroup.height - 12, { steps: 8 });
  await app.page.mouse.up();
  const below = async (page: Page) => {
    const [chat, moved] = [await box(page, '[data-tab="chat"]'), await box(page, '[data-tab="lane:second"]')];
    return moved.y > chat.y + chat.height && Math.abs(moved.x - chat.x) < 4;
  };
  await expect.poll(() => below(app.page)).toBe(true);
  // A press on the tab saved its activation before the drop; the quit below must come after the drop's save.
  await expect.poll(() => JSON.stringify(lastLayout(home))).toContain('"axis":"column"');

  expect(await app.quit()).toBe(0);
  app = await launch(home);
  await expect(app.page.locator('[data-tab="lane:second"]')).toHaveText("Second");
  await expect.poll(() => below(app.page)).toBe(true);
  await app.quit();
});

test("a layout saved while the chat is popped out has the chat in the center after a restart", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session("first", "First", 1)]);
  let app = await launch(home);
  await app.page.locator('[data-tab="chat"]').click({ button: "right" });
  await app.page.getByRole("menuitem", { name: "Pop out" }).click();
  await expect.poll(async () => (await pageTargets(app.port)).length).toBe(2);
  await expect(app.page.locator('[data-tab="chat"]')).toHaveCount(0);
  await expect.poll(() => savedWithout(home, "chat")).toBe(true);

  expect(await app.quit()).toBe(0);
  app = await launch(home);
  await expect(app.page.locator('[data-tab="chat"]')).toHaveCount(1);
  expect(await inDock(app.page, "chat")).toBeNull();

  // Closing a popped-out window gives its tab back, and a later pop-out still gets a window beside the open one.
  const popOut = async (key: string) => {
    await app.page.locator(`[data-tab="${key}"]`).click({ button: "right" });
    await app.page.getByRole("menuitem", { name: "Pop out" }).click();
    await expect(app.page.locator(`[data-tab="${key}"]`)).toHaveCount(0);
  };
  await popOut("diff");
  await popOut("files");
  await expect.poll(async () => (await pageTargets(app.port)).length).toBe(3);
  const diff = (await pageTargets(app.port)).find((target) => target.url.includes("diff"))!;
  await closeTarget(app.port, diff.id);
  await expect(app.page.locator('[data-tab="diff"]')).toHaveCount(1);
  expect(await inDock(app.page, "diff")).toBe("right");
  await popOut("overview");
  await expect.poll(async () => (await pageTargets(app.port)).length).toBe(3);
  await app.quit();
});

test("New terminal runs the user's shell in the session's folder and types into it", async ({ launch }) => {
  const home = newHome();
  const folder = join(home, "work");
  mkdirSync(folder);
  seedIndex(home, [{ id: "t", title: "T", cwd: folder, updated: 1, command: [] }]);
  const app = await launch(home, { SHELL: "/bin/sh" });
  // Before the session list loads, a new terminal has no session and opens in HOME.
  await expect(app.page.getByTitle("Rename")).toHaveText("T");
  await app.page.getByRole("button", { name: "New terminal" }).click();
  const terminal = app.page.locator("[data-terminal]");
  await expect(terminal.locator(".xterm")).toBeVisible();
  await terminal.click();
  // sh on macOS and Linux, cmd.exe on Windows: both read this line alike.
  await app.page.keyboard.type("echo hi> out.txt\n");
  await expect
    .poll(() => (existsSync(join(folder, "out.txt")) ? readFileSync(join(folder, "out.txt"), "utf8").trim() : ""))
    .toBe("hi");
  await app.quit();
});

test("An ended shell says how and restarts; closing a running terminal's tab asks first", async ({ launch }) => {
  const home = newHome();
  const folder = join(home, "work");
  mkdirSync(folder);
  seedIndex(home, [{ id: "t", title: "T", cwd: folder, updated: 1, command: [] }]);
  const app = await launch(home, { SHELL: "/bin/sh" });
  await expect(app.page.getByTitle("Rename")).toHaveText("T");
  await app.page.getByRole("button", { name: "New terminal" }).click();
  const terminal = app.page.locator("[data-terminal]");
  const ended = app.page.locator('[data-testid^="terminal-"]').getByRole("status");
  await terminal.click();
  await app.page.keyboard.type("exit 3\n");
  await expect(ended).toHaveText(/Exited with code 3\./);

  await app.page.getByRole("button", { name: "Restart" }).click();
  await expect(ended).toHaveCount(0);
  await terminal.click();
  await app.page.keyboard.type("echo again > again.txt\n");
  await expect.poll(() => existsSync(join(folder, "again.txt"))).toBe(true);

  const tab = app.page.locator('[data-tab^="terminal:"]');
  const close = async (answer: boolean) => {
    const asked = new Promise<string>((resolve) =>
      app.page.once("dialog", (dialog) => {
        resolve(dialog.message());
        void (answer ? dialog.accept() : dialog.dismiss());
      }),
    );
    await tab.click({ button: "right" });
    await app.page.getByRole("menuitem", { name: "Close" }).click();
    await expect(app.page.getByRole("menuitem")).toHaveCount(0);
    return asked;
  };
  expect(await close(false)).toContain("Close this terminal?");
  await expect(tab).toHaveCount(1);
  await close(true);
  await expect(tab).toHaveCount(0);
  await app.quit();
});

test("mod+f in a terminal finds in its output and Escape gives the keys back", async ({ launch }) => {
  test.skip(process.platform === "win32", "cmd.exe has no printf");
  const home = newHome();
  seedIndex(home, [{ id: "t", title: "T", cwd: home, updated: 1, command: [] }]);
  const app = await launch(home, { SHELL: "/bin/sh" });
  await expect(app.page.getByTitle("Rename")).toHaveText("T");
  await app.page.getByRole("button", { name: "New terminal" }).click();
  await app.page.locator("[data-terminal]").click();
  // The typed command holds no "needle", so only the output matches.
  await app.page.keyboard.type("printf 'n%sle\\nn%sle\\n' eed eed\n");
  await app.page.keyboard.press("ControlOrMeta+f");
  const field = app.page.getByRole("textbox", { name: "Find in terminal" });
  await field.fill("needle");
  await expect(app.page.getByRole("search")).toContainText(/\d of 2/);
  await field.press("Escape");
  await expect(field).toHaveCount(0);
  await app.page.keyboard.type("echo back > back.txt\n");
  await expect.poll(() => existsSync(join(home, "back.txt"))).toBe(true);
  await app.quit();
});

test("A terminal program names its tab and copies with OSC 52, and a paste reaches it", async ({ launch }) => {
  test.skip(process.platform === "win32", "cmd.exe has no printf and sets its own title");
  const home = newHome();
  seedIndex(home, [{ id: "t", title: "T", cwd: home, updated: 1, command: [] }]);
  const app = await launch(home, { SHELL: "/bin/sh" });
  await expect(app.page.getByTitle("Rename")).toHaveText("T");
  await app.page.getByRole("button", { name: "New terminal" }).click();
  await app.page.locator("[data-terminal]").click();
  await app.page.keyboard.type("printf '\\033]2;build log\\a\\033]52;c;%s\\a' $(printf 'copied ż' | base64)\n");
  await expect(app.page.locator('[data-tab^="terminal:"]')).toHaveText("build log");
  // shortcut: under Xvfb in CI the clipboard read back missed the copy (run 49520644942); macOS checks it.
  if (process.platform === "linux") {
    await app.quit();
    return;
  }
  await expect.poll(() => app.page.evaluate(() => navigator.clipboard.readText())).toBe("copied ż");

  await app.page.evaluate(() => navigator.clipboard.writeText("echo pasted > pasted.txt"));
  await app.page.keyboard.press("ControlOrMeta+v");
  await app.page.keyboard.press("Enter");
  await expect.poll(() => existsSync(join(home, "pasted.txt"))).toBe(true);
  await app.quit();
});

test("The diff tab shows every changed and untracked file of the session's repository, read only", async ({
  launch,
}) => {
  const home = newHome();
  const repo = join(home, "repo");
  mkdirSync(repo);
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@t", ...args], { cwd: repo });
  git("init", "-q", "-b", "main");
  writeFileSync(join(repo, "a.txt"), "one\ntwo\n");
  git("add", ".");
  git("commit", "-q", "-m", "init");
  git("tag", "initial");
  writeFileSync(join(repo, "committed.txt"), "a committed change\n");
  git("add", "committed.txt");
  git("commit", "-q", "-m", "second");
  writeFileSync(join(repo, "a.txt"), "one\nTWO\n");
  writeFileSync(join(repo, "new.txt"), "fresh\n");
  seedIndex(home, [{ id: "t", title: "T", cwd: repo, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] }]);
  const app = await launch(home);
  const diff = app.page.getByTestId("diff");
  await expect(
    diff
      .locator("span")
      .filter({ hasText: /^main$/ })
      .first(),
  ).toBeVisible();
  // The right dock is narrower than the file tree's 768px, so the files show as their headers.
  await expect(diff.locator("[data-slot=diff-review-file]")).toHaveText([/a\.txt/, /new\.txt/]);
  await diff.getByRole("combobox", { name: "Diff base" }).selectOption("initial");
  await expect(diff.locator("[data-slot=diff-review-file]")).toHaveText([/a\.txt/, /committed\.txt/, /new\.txt/]);
  await diff.getByRole("combobox", { name: "Diff base" }).selectOption("");
  const changed = diff.getByText("TWO", { exact: true });
  await expect(changed).toBeVisible();
  await expect(diff.getByRole("button", { name: /^(Accept|Reject)/ })).toHaveCount(0);

  // A comment on the changed line goes to the agent as one anchored prompt.
  await changed.click();
  await app.page.keyboard.press("c");
  await app.page.keyboard.type("say why");
  await diff.getByRole("button", { name: "Send comment" }).click();
  await diff.getByRole("combobox", { name: "Diff base" }).selectOption("initial");
  await expect(diff.locator("[data-slot=diff-review-file-header]")).toHaveCount(3);
  await expect(diff.getByRole("button", { name: "Send 1 comment" })).toHaveCount(0);
  await diff.getByRole("combobox", { name: "Diff base" }).selectOption("");
  await diff.getByRole("button", { name: "Send 1 comment" }).click();
  await expect(diff.getByRole("button", { name: "Send 1 comment" })).toHaveCount(0);
  const prompt = readSession(home, "t")
    .map((record) => record.event as { type: string; text?: string })
    .find((event) => event.type === "user");
  expect(prompt?.text).toContain("- a.txt:2: say why");
  await app.quit();
});

test("The files tab opens a file in the editor, saves an edit, and takes an outside write unless it holds unsaved text", async ({
  launch,
}) => {
  const home = newHome();
  const folder = join(home, "work");
  mkdirSync(join(folder, "src"), { recursive: true });
  writeFileSync(join(folder, "src", "a.txt"), "first\n");
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=Ann", "-c", "user.email=ann@example.com", ...args], { cwd: folder });
  git("init", "-q");
  git("add", "src/a.txt");
  git("commit", "-qm", "Initial text");
  seedIndex(home, [{ id: "t", title: "T", cwd: folder, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] }]);
  const app = await launch(home);
  await app.page.locator('[data-tab="files"]').click();
  const files = app.page.getByTestId("files");
  await files.getByRole("treeitem", { name: /src/ }).click();
  await files.getByRole("treeitem", { name: /a\.txt/ }).click();
  const editor = files.locator(".cm-content");
  await expect(editor).toHaveText("first");
  await expect(files.getByText("Line 1: Ann · Initial text")).toBeVisible();

  await editor.click();
  await app.page.keyboard.press("ControlOrMeta+End");
  await app.page.keyboard.type("mine");
  await expect.poll(() => readFileSync(join(folder, "src", "a.txt"), "utf8")).toBe("first\nmine");
  await expect(files.getByText("Saved", { exact: true })).toBeVisible();

  // An outside write shows while the window stays focused.
  writeFileSync(join(folder, "src", "a.txt"), "agent\n");
  await expect(editor).toHaveText("agent");

  // Unsaved text stays, and the conflict asks which one wins.
  await app.page.keyboard.press("ControlOrMeta+End");
  await app.page.keyboard.type("draft");
  writeFileSync(join(folder, "src", "a.txt"), "agent again\n");
  await expect(files.getByRole("alert")).toBeVisible();
  await expect(editor).toHaveText("agentdraft");
  await files.getByRole("button", { name: "Keep mine" }).click();
  await expect.poll(() => readFileSync(join(folder, "src", "a.txt"), "utf8")).toBe("agent\ndraft");

  const path = join(folder, "src", "a.txt");
  await editor.click();
  await app.page.keyboard.press("ControlOrMeta+End");
  await app.page.keyboard.type(" kept");
  unlinkSync(path);
  const conflict = files.getByRole("alert");
  await expect(conflict).toContainText("deleted on disk");
  // Exercise an autosave/blur while the conflict is open.
  await conflict.getByRole("button", { name: "Restore my version" }).focus();
  await expect(editor).toContainText("draft kept");
  expect(existsSync(path)).toBe(false);
  await conflict.getByRole("button", { name: "Restore my version" }).click();
  await expect.poll(() => (existsSync(path) ? readFileSync(path, "utf8") : null)).toBe("agent\ndraft kept");
  unlinkSync(path);
  await conflict.getByRole("button", { name: "Discard and close" }).click();
  await expect(files.locator(".cm-content")).toHaveCount(0);
  expect(existsSync(path)).toBe(false);
  writeFileSync(join(folder, "new.txt"), "added by the agent");
  await expect(files.getByRole("treeitem", { name: /new\.txt/ })).toHaveText(/new\.txt\s*U/);
  writeFileSync(
    join(folder, "diagram.svg"),
    '<svg xmlns="http://www.w3.org/2000/svg" width="13" height="9"><rect width="13" height="9"/></svg>',
  );
  await files.getByRole("treeitem", { name: /diagram\.svg/ }).click();
  const image = files.getByRole("img", { name: "diagram.svg" });
  await expect.poll(() => image.evaluate((img) => (img as HTMLImageElement).naturalWidth)).toBe(13);
  await files.getByRole("button", { name: "Back to the files" }).click();
  if (process.platform === "win32") {
    // Windows ReadDirectoryChangesW holds an open handle on the watched folder; switch away to release it before deleting.
    await app.page.locator('[data-tab="diff"]').click();
    rmSync(folder, { recursive: true, maxRetries: 20, retryDelay: 100 });
    await app.page.locator('[data-tab="files"]').click();
  } else {
    rmSync(folder, { recursive: true });
  }
  await expect(files).toContainText("Cannot read");
  await expect(files.getByRole("treeitem")).toHaveCount(0);
  await app.quit();
});

test("cmd-q while an agent works holds under an overlay, and a release keeps the app", async ({ launch }) => {
  const home = newHome();
  const app = await launch(home);
  const info = (await invoke(app.page, "launch")) as { fake_agent: string[] };
  const id = await invoke(app.page, "start_session", { command: info.fake_agent, cwd: process.cwd() });
  // The fake agent holds a prompt of "hold" until it is cancelled.
  const turn = invoke(app.page, "send_prompt", { id, text: "hold", attachments: [] }).catch(
    (error: Error) => error.message,
  );
  await expect.poll(() => invoke(app.page, "working")).toBe(true);

  const mod = process.platform === "darwin" ? "Meta" : "Control";
  await app.page.keyboard.down(mod);
  await app.page.keyboard.down("q");
  await expect(app.page.getByRole("alertdialog", { name: "Quitting" })).toBeVisible();
  await app.page.keyboard.up("q");
  await app.page.keyboard.up(mod);
  await expect(app.page.getByRole("alertdialog", { name: "Quitting" })).toHaveCount(0);
  expect(await invoke(app.page, "working"), `the turn ended: ${await Promise.race([turn, "still running"])}`).toBe(
    true,
  );
  expect(await app.quit()).toBe(0);
});
