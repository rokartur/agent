import AxeBuilder from "@axe-core/playwright";
import type { Locator, Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, renameSync, unlinkSync, writeFileSync } from "node:fs";
import { delimiter, join } from "node:path";
import { invoke, readIndex, seedIndex } from "./app";
import { capture, chat, dialog, input, openSource, original, prompts, replies, submit } from "./serve-command-fixture";
import { expect, openExisting, test, transcriptOf, type Shared } from "./serve-fixture";
import { paintedTheme } from "./theme";

type Source = Awaited<ReturnType<typeof openSource>>;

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

function extraDirectories(shared: Shared, session: string) {
  return (
    readFileSync(logPath(shared, session), "utf8")
      .trimEnd()
      .split("\n")
      .map((line) => JSON.parse(line))
      .findLast((row) => row.type === "extra_dirs")?.dirs ?? []
  );
}

test("/changes separates two real turns from a user's unrelated edit in both the panel and diff view", async ({
  shared,
}) => {
  repository(shared);
  const { page, server } = await openSource(shared);
  const { model, cwd } = shared;
  writeFileSync(join(cwd, "outside.md"), "A user edit.\n");
  const panel = await open(page, "/changes");
  await expect(panel.locator("pre")).toHaveText("No files changed in this session.");
  await done(panel);
  for (const name of ["first", "second"]) {
    const path = name + ".md";
    const body = "The " + name + " entry.\n" + "Content for scrolling.\n".repeat(90);
    model.replies.push(
      { tool: { id: "write-" + name, name: "Write", input: { file_path: path, content: body + "\n" } } },
      { text: "Saved " + path + "." },
    );
    await submit(page, "Write " + path + ".");
    const allow = chat(page).getByRole("button", { name: "Allow once", exact: true });
    await expect(allow).toBeVisible();
    expect(existsSync(join(cwd, path))).toBe(false);
    await allow.click();
    await expect(replies(page).last()).toContainText("Saved " + path + ".");
    expect(readFileSync(join(cwd, path), "utf8")).toBe(body + "\n");
  }
  const before = server.history();
  await open(page, "/changes");
  await expect(panel.locator("pre")).toHaveText("2 files changed in this session.");
  await expect(panel).not.toContainText("outside.md");
  const filesInPanel = panel.getByRole("list", { name: "Choices" }).getByRole("button");
  const firstFile = (await filesInPanel.first().innerText()).trim();
  const secondFile = (await filesInPanel.last().innerText()).trim();
  expect(firstFile).not.toBe(secondFile);
  await expect(filesInPanel.first()).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await expect(filesInPanel.last()).toBeFocused();
  await page.keyboard.press("ArrowUp");
  await expect(filesInPanel.first()).toBeFocused();
  await page.keyboard.press("Enter");
  const content = panel.locator("pre");
  await expect(content).toContainText(firstFile);
  await expect(content).toBeFocused();
  const scroll = () => content.evaluate((el) => el.scrollTop);
  for (const [down, up] of [
    ["ArrowDown", "ArrowUp"],
    ["PageDown", "PageUp"],
  ] as const) {
    await page.keyboard.press(down);
    await expect.poll(scroll).toBeGreaterThan(0);
    await page.keyboard.press(up);
    await expect.poll(scroll).toBe(0);
  }
  await page.keyboard.press("ArrowRight");
  await expect(content).toContainText(secondFile);
  await page.keyboard.press("ArrowLeft");
  await expect(content).toContainText(firstFile);
  await page.keyboard.press("Escape");
  await expect(content).toHaveText("2 files changed in this session.");
  await expect(filesInPanel.first()).toBeFocused();
  for (const name of ["first", "second"]) {
    await panel.getByRole("button", { name: new RegExp(name + "\\.md$") }).click();
    await expect(panel.locator("pre")).toContainText("+The " + name + " entry.");
    await expect(panel.locator("pre")).not.toContainText("A user edit.");
    if (name === "first") await capture(page, "changes-panel");
    await panel.getByRole("button", { name: "Back to changes" }).click();
  }
  await done(panel);
  const diff = page.getByTestId("diff");
  await page.keyboard.press("ControlOrMeta+d");
  await expect(page.locator('[data-tab="diff"]')).toHaveAttribute("aria-selected", "true");
  await expect(diff).toBeInViewport();
  await capture(page, "changes-before-switch");
  await diff.getByRole("tab", { name: "/changes", exact: true }).click();
  const scope = diff.getByRole("combobox", { name: "Changes scope" });
  const files = diff.locator("[data-slot=diff-review-file-header]");
  await scope.selectOption("session");
  await expect(files).toHaveCount(2);
  await expect(files.filter({ hasText: "first.md" })).toHaveCount(1);
  await expect(files.filter({ hasText: "second.md" })).toHaveCount(1);
  await expect(files.filter({ hasText: "outside.md" })).toHaveCount(0);
  const tokens = diff.locator('[data-slot=diff-review] span[style*="--shiki-light"]');
  await expect(tokens.first()).toBeVisible();
  for (const scheme of ["light", "dark", "light"] as const) {
    await paintedTheme(page, scheme);
    await expect
      .poll(() =>
        tokens.evaluateAll((elements, mode) => {
          // Normalize CSS color formats without mutating the document or capturing a user's code.
          const context = new OffscreenCanvas(1, 1).getContext("2d")!;
          const color = (value: string) => {
            context.fillStyle = value;
            return context.fillStyle;
          };
          if (!elements.length) return ["No highlighted rows"];
          return elements.flatMap((element) => {
            const style = getComputedStyle(element);
            const expected = color(style.getPropertyValue("--shiki-" + mode));
            const actual = color(style.color);
            return expected === actual ? [] : [{ mode, expected, actual }];
          });
        }, scheme),
      )
      .toEqual([]);
  }
  await capture(page, "changes-session");
  await scope.selectOption("turn");
  const selector = diff.getByRole("combobox", { name: "Turn selector" });
  await selector.selectOption("");
  await expect(files).toHaveText([/second\.md/]);
  const earlier = await selector.getByRole("option", { name: /Write first\.md/ }).getAttribute("value");
  await selector.selectOption(earlier!);
  await expect(files).toHaveText([/first\.md/]);
  await capture(page, "changes-turn");
  await diff.getByRole("tab", { name: "/git", exact: true }).click();
  await expect(files.filter({ hasText: "outside.md" })).toHaveCount(1);
  expect(readFileSync(join(cwd, "outside.md"), "utf8")).toBe("A user edit.\n");
  expect(server.history()).toEqual(before);
  expect(model.requests).toHaveLength(5);
});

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

async function location(shared: Shared, { id, page, server }: Source, cwd: string) {
  const latest = () => readIndex(shared.home).findLast((row) => row.id === id);
  await expect.poll(() => latest()?.cwd).toBe(cwd);
  const session = latest()!.agent_session;
  expect(typeof session).toBe("string");
  await expect.poll(() => server.observer.lines.findLast((row) => row.session)?.session).toBe(session);
  await expect(chat(page)).toHaveAttribute("data-thread", id);
  await expect(prompts(page)).toHaveText([/Keep the original conversation\./]);
  await expect(replies(page)).toHaveText([/Original answer\./]);
  const path = logPath(shared, String(session));
  const contents = readFileSync(path, "utf8");
  expect(contents).toContain(original);
  expect(contents).toContain("Original answer.");
  if (session !== server.session) expect(contents).toContain('"checkpoints_reset"');
  return session;
}

test("/worktree selects a free branch, moves the same conversation and follows the terminal back", async ({
  shared,
}) => {
  const git = repository(shared);
  const source = await openSource(shared);
  const { page, server } = source;
  const { cwd, model } = shared;
  const checkout = cwd + "-feat-topic";
  const first = await location(shared, source, cwd);
  expect(first).toBe(server.session);
  const menu = await open(page);
  await expect(menu.locator("pre")).toHaveText("Worktrees and branches");
  const choices = menu.getByRole("list", { name: "Choices" });
  await expect(choices.getByRole("button", { name: /^✓ main · / })).toBeVisible();
  await expect(choices.getByRole("button", { name: /^Remove / })).toHaveCount(0);
  await expect(choices.getByRole("button", { name: /^✓ main · / })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(menu).toHaveCount(0);
  await open(page);
  await expect(choices.getByRole("button", { name: /^✓ main · / })).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await expect(choices.getByRole("button", { name: /^spare · branch, switch here/ })).toBeFocused();
  await page.keyboard.press("ArrowUp");
  await expect(choices.getByRole("button", { name: /^✓ main · / })).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(menu.locator("pre")).toHaveText("Switched to spare");
  await done(menu);
  expect(git("branch", "--show-current")).toBe("spare");
  expect(await location(shared, source, cwd)).toBe(first);
  const moved = await open(page, "/worktree feat/topic");
  await expect(moved.locator("pre")).toHaveText("Session moved to " + checkout);
  await done(moved);
  expect(git("-C", checkout, "branch", "--show-current")).toBe("feat/topic");
  const second = await location(shared, source, checkout);
  expect(second).not.toBe(first);
  expect(readFileSync(logPath(shared, String(first)), "utf8")).not.toContain("checkpoints_reset");
  await open(page);
  await expect(choices.getByRole("button", { name: /^✓ feat\/topic · / })).toBeVisible();
  await expect(choices.getByRole("button", { name: /^Remove / })).toHaveCount(0);
  await capture(page, "worktree-current");
  await choices.getByRole("button", { name: /^✓ feat\/topic · / }).click();
  await expect(menu.locator("pre")).toContainText("already in that worktree");
  await done(menu);
  expect(await location(shared, source, checkout)).toBe(second);

  server.terminal.prompt("/session ");
  await expect.poll(server.terminal.screen).toContain(String(second));
  server.terminal.prompt("/worktree spare ");
  const third = await location(shared, source, cwd);
  expect([first, second]).not.toContain(third);
  await open(page);
  await expect(choices.getByRole("button", { name: /^Remove feat\/topic · / })).toBeVisible();
  await choices.getByRole("button", { name: /^feat\/topic · / }).click();
  await expect(menu.locator("pre")).toHaveText("Session moved to " + checkout);
  await done(menu);
  expect(await location(shared, source, checkout)).not.toBe(third);
  expect(git("worktree", "list", "--porcelain").match(/^worktree /gm)).toHaveLength(2);
  expect(model.requests).toHaveLength(1);
});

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

test("/worktree rejects malformed names and a project without Git without changing the thread", async ({ shared }) => {
  renameSync(join(shared.cwd, ".git"), join(shared.home, "fixture-git"));
  const source = await openSource(shared);
  const { page, server } = source;
  const baseline = server.history();
  for (const [command, message] of [
    ["/worktree --force", "Choose a worktree name or local branch."],
    ["/worktree", "not a git repository"],
    ["/worktree topic", "not a git repository"],
  ] as const) {
    await submit(page, command + " ");
    await expect(chat(page).getByRole("alert")).toContainText(message);
    expect((await input(page).inputValue()).trimEnd()).toBe(command);
    expect(existsSync(shared.cwd + "-topic")).toBe(false);
    expect(await location(shared, source, shared.cwd)).toBe(server.session);
  }
  expect(server.history()).toEqual(baseline);
  expect(shared.model.requests).toHaveLength(1);
});

const busy = "The session is busy. Wait for the turn to finish, steer it or queue your message.";

test("/workspace Tab still works during a turn and only an explicit retry grants access", async ({ shared }) => {
  const { page, server } = await openSource(shared);
  const { model, home } = shared;
  const first = join(home, "sibling files");
  const second = join(home, "sidebar notes");
  mkdirSync(first);
  mkdirSync(second);
  const dirs = () => extraDirectories(shared, server.session);
  const field = input(page);
  const options = page.getByRole("listbox", { name: "Workspace directories" });
  const selected = options.getByRole("option", { selected: true });
  const full = "/workspace add ../sidebar notes/";
  const release = model.pause({ text: "The turn is still active." });
  try {
    await submit(page, "Keep working for now.");
    await expect(replies(page).last()).toContainText("The turn is still active.");
    await field.fill("/workspace add ../si");
    await expect(selected).toHaveText("../sibling files/");
    await expect(field).toBeFocused();
    await expect(field).toHaveAttribute("aria-controls", (await options.getAttribute("id")) ?? "");
    await expect(field).toHaveAttribute("aria-activedescendant", (await selected.getAttribute("id")) ?? "");
    await field.press("ArrowDown");
    await expect(selected).toHaveText("../sidebar notes/");
    await expect(field).toHaveAttribute("aria-activedescendant", (await selected.getAttribute("id")) ?? "");
    await capture(page, "workspace-completion");
    // A clipped popup can still have a selected option, the right ARIA attributes and a working Tab key.
    await expect
      .poll(
        () =>
          selected.evaluate((row) => {
            const { x, y, width, height } = row.getBoundingClientRect();
            const visible = document.elementFromPoint(x + width / 2, y + height / 2);
            return row.contains(visible);
          }),
        { message: "The suggestion is visible above the composer and accepts pointer input" },
      )
      .toBe(true);
    await field.press("Escape");
    await expect(options).toHaveCount(0);
    await expect(field).toBeFocused();
    await expect(field).toHaveValue("/workspace add ../si");
    await expect(field).not.toHaveAttribute("aria-activedescendant");
    await expect(field).not.toHaveAttribute("aria-controls");
    await field.press("d");
    await expect(selected).toHaveText("../sidebar notes/");
    await field.press("Tab");
    await expect(field).toHaveValue(full);
    await expect(field).toBeFocused();
    await expect(options).toHaveCount(0);
    expect(dirs()).toEqual([]);
    await field.press("Enter");
    await expect(chat(page).getByRole("alert")).toContainText(busy);
    await expect(field).toHaveValue(full);
    expect(dirs()).toEqual([]);
  } finally {
    release();
  }
  await expect.poll(() => server.observer.lines.filter((row) => row.turn === "end")).toHaveLength(2);
  await expect(field).toHaveValue(full);
  expect(dirs()).toEqual([]);
  await field.press("Enter");
  const result = dialog(page, "/workspace");
  await expect(result.locator("pre")).toContainText("Added " + second);
  await done(result);
  expect(dirs()).toEqual([second]);
  server.terminal.send({ input: { type: "paste", text: "/workspace remove " + home + "/si" } });
  server.terminal.key("Tab");
  server.terminal.key("Enter");
  await expect.poll(dirs).toEqual([]);
  await open(page, "/workspace list");
  await expect(result.locator("pre")).toContainText("No extra directories.");
  await done(result);
  expect(existsSync(second)).toBe(true);
  expect(model.requests).toHaveLength(2);
  expect(JSON.stringify(server.history())).not.toContain("/workspace");
});

test("/workspace lets the keyboard and pointer choose offscreen directories without submitting", async ({ shared }) => {
  const { page, server } = await openSource(shared);
  const parent = join(shared.home, "many paths");
  mkdirSync(parent);
  for (let i = 0; i < 128; i++) mkdirSync(join(parent, "folder " + String(i).padStart(3, "0")));
  const history = server.history();
  const field = input(page);
  const options = page.getByRole("listbox", { name: "Workspace directories" });
  const selected = options.getByRole("option", { selected: true });
  const query = "/workspace add ../many paths/folder ";
  // Keep the pointer outside the menu while the keyboard moves the selection.
  await page.mouse.move(4, 4);
  await field.fill(query);
  await expect(selected).toHaveText("../many paths/folder 000/");
  await expect(selected).toHaveAttribute("aria-setsize", "128");
  await expect(selected).toBeInViewport({ ratio: 0.99 });
  expect(await options.getByRole("option").count()).toBeLessThan(32);
  await options.focus();
  await expect(field).toBeFocused();
  await field.press("ArrowUp");
  await expect(selected).toHaveText("../many paths/folder 127/");
  await expect(selected).toHaveAttribute("aria-posinset", "128");
  await expect(selected).toBeInViewport({ ratio: 0.99 });
  await capture(page, "workspace-last");
  await expect(field).toHaveAttribute("aria-activedescendant", (await selected.getAttribute("id")) ?? "");
  const { violations } = await new AxeBuilder({ page })
    .include('[aria-label="Workspace directory suggestions"]')
    .setLegacyMode()
    .analyze();
  expect(violations).toEqual([]);
  await options.getByRole("option", { name: "../many paths/folder 126/", exact: true }).click();
  await expect(field).toHaveValue(query + "126/");
  await expect(field).toBeFocused();
  await expect(options).toHaveCount(0);
  await expect(field).not.toHaveAttribute("aria-controls");
  await expect(field).not.toHaveAttribute("aria-activedescendant");
  await expect(dialog(page, "/workspace")).toHaveCount(0);
  expect(extraDirectories(shared, server.session)).toEqual([]);
  expect(server.history()).toEqual(history);
  expect(shared.model.requests).toHaveLength(1);
});

test("/worktree refuses a checkout during a turn and runs only on retry", async ({ shared }) => {
  const git = repository(shared);
  const { page, server, id } = await openSource(shared);
  const { model, cwd, home } = shared;
  const checkout = cwd + "-pending";
  const request = "/worktree pending";
  const release = model.pause({ text: "Working in the original repository." });
  try {
    await submit(page, "Stay in the same directory.");
    await expect(replies(page).last()).toContainText("Working in the original repository.");
    await submit(page, request);
    await expect(chat(page).getByRole("alert")).toContainText(busy);
    await expect(input(page)).toHaveValue(request);
    expect(existsSync(checkout)).toBe(false);
    expect(git("branch", "--list", "pending")).toBe("");
  } finally {
    release();
  }
  await expect.poll(() => server.observer.lines.filter((row) => row.turn === "end")).toHaveLength(2);
  await expect(input(page)).toHaveValue(request);
  expect(existsSync(checkout)).toBe(false);
  await input(page).press("Enter");
  const result = dialog(page, "/worktree");
  await expect(result.locator("pre")).toHaveText("Session moved to " + checkout);
  await done(result);
  await expect.poll(() => readIndex(home).findLast((row) => row.id === id)?.cwd).toBe(checkout);
  expect(git("-C", checkout, "branch", "--show-current")).toBe("pending");
  expect(JSON.stringify(server.history())).not.toContain(request);
  expect(model.requests).toHaveLength(2);
});

test("/worktree protects the main and active checkouts and free branches in both clients", async ({ shared }) => {
  const git = repository(shared);
  const source = await openSource(shared);
  const { server, page } = source;
  const checkout = shared.cwd + "-review";
  const moved = await open(page, "/worktree review");
  await expect(moved.locator("pre")).toHaveText("Session moved to " + checkout);
  await done(moved);
  const session = await location(shared, source, checkout);
  const menu = await open(page);
  const rows = menu.getByRole("list", { name: "Choices" });
  await expect(rows.getByRole("button")).toHaveCount(3);
  await expect(rows.getByRole("button", { name: /^Remove / })).toHaveCount(0);
  const terminal = server.terminal;
  terminal.prompt("/worktree ");
  await expect.poll(terminal.screen).toContain("Worktrees and branches");
  for (const [index, [name, reason]] of [
    [/^main · /, "The main worktree cannot be removed."],
    [/^✓ review · /, "This session runs in that worktree; move it first."],
    [/^spare · branch/, "Only a worktree is removed here; the branch stays."],
  ].entries()) {
    const row = rows.getByRole("button", { name });
    await row.press("d");
    await expect(menu.getByRole("status")).toHaveText(reason);
    await expect(menu.locator("pre")).toHaveText("Worktrees and branches");
    if (index) terminal.key("Down");
    terminal.send({ input: { type: "key", char: "d", mods: 0, state: 0, kind: "press" } });
    await expect.poll(terminal.screen).toContain(reason);
    expect(await location(shared, source, checkout)).toBe(session);
  }
  terminal.key("Esc");
  await done(menu);
  expect(git("branch", "--list", "spare").trim()).toBe("spare");
  expect(git("worktree", "list", "--porcelain").match(/^worktree /gm)).toHaveLength(2);
  expect(existsSync(join(checkout, "tracked.txt"))).toBe(true);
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

test("/git opens while the agent is busy and /changes waits for the completed turn", async ({ shared }) => {
  repository(shared);
  const { page, server } = await openSource(shared);
  const { cwd, model } = shared;
  const note = "A late change, made outside the conversation.\n";
  writeFileSync(join(cwd, "tracked.txt"), note);
  const release = model.pause({ text: "The ongoing response." });
  const changes = dialog(page, "/changes");
  try {
    await submit(page, "Do not edit any files.");
    await expect(replies(page).last()).toContainText("The ongoing response.");
    const git = await open(page, "/git");
    await expect(git).toContainText("tracked.txt");
    await done(git);
    await submit(page, "/changes ");
    await expect(input(page)).toHaveValue("");
    await expect(changes).toHaveCount(0);
    await expect(chat(page).getByRole("alert")).toHaveCount(0);
    expect(server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(1);
  } finally {
    release();
  }
  await expect(changes.locator("pre")).toHaveText("No files changed in this session.");
  await done(changes);
  expect(server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(2);
  expect(model.requests).toHaveLength(2);
  expect(readFileSync(join(cwd, "tracked.txt"), "utf8")).toBe(note);
  expect(JSON.stringify(server.history())).not.toContain("tracked.txt");
});

test("TOOL-04, TOOL-05, TOOL-06: anchored edits share a single file in /changes", async ({ shared }) => {
  repository(shared);
  const { page } = await openSource(shared);
  const file = "tracked.txt";
  const contents = () => readFileSync(join(shared.cwd, file), "utf8");
  let step = 0;
  const run = async (name: string, input: object) => {
    const id = "orchard-" + ++step;
    const reply = "Finished " + id + ".";
    shared.model.replies.push({ tool: { id, name, input } }, { text: reply });
    const before = contents();
    await submit(page, "Perform " + id + ".");
    if (name !== "Read") {
      const allow = chat(page).getByRole("button", { name: "Allow once", exact: true });
      await expect(allow).toBeVisible();
      expect(contents()).toBe(before);
      await allow.click();
    }
    await expect(replies(page).last()).toContainText(reply);
    const blocks = shared.model.requests.at(-1)?.messages.at(-1)?.content;
    const result = Array.isArray(blocks) && blocks.find((block) => block.tool_use_id === id);
    if (!result || result.is_error) throw new Error(JSON.stringify(blocks));
    return JSON.stringify(result.content);
  };
  const anchors = async () => {
    const text = await run("Read", { file_path: file });
    return Array.from(text.matchAll(/([A-Za-z]{4})│/g), (match) => match[1]);
  };
  const initial = await anchors();
  expect(initial).toHaveLength(1);
  await run("InsertLines", { anchor: initial[0], direction: "after", text: "Second line." });
  expect(contents()).toBe("Initial contents.\nSecond line.\n");
  const pair = await anchors();
  expect(pair).toHaveLength(2);
  await run("ReplaceLines", { remove_from: pair[0], remove_to: pair[1], text: "Merged fruit." });
  expect(contents()).toBe("Merged fruit.\n");
  await run("Edit", { file_path: file, old_string: "fruit", new_string: "pears" });
  expect(contents()).toBe("Merged pears.\n");
  const changes = await open(page, "/changes");
  await changes.getByRole("button", { name: /tracked\.txt$/ }).click();
  await expect(changes.locator("pre")).toContainText("-Initial contents.");
  await expect(changes.locator("pre")).toContainText("+Merged pears.");
  await expect(changes.locator("pre")).not.toContainText("Second line.");
  await capture(page, "anchored-changes");
});

test("KEY-28: the worktree key in the message field switches branches and retains the draft", async ({ shared }) => {
  const git = repository(shared);
  const { page } = await openSource(shared);
  const field = input(page);
  await field.fill("keep me");
  await field.press("ControlOrMeta+Shift+b");
  const panel = dialog(page, "/worktree");
  await panel.getByRole("button", { name: /^spare · branch, switch here/ }).press("Enter");
  await expect.poll(() => git("branch", "--show-current").trim()).toBe("spare");
  await page.keyboard.press("Escape");
  await expect(field).toHaveValue("keep me");
  expect(shared.model.requests).toHaveLength(1);
});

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

test("PRJ-13: a warmed Agent CLI opens the first turn in the new checkout", async ({ shared }) => {
  const git = repository(shared);
  const { home, cwd, model } = shared;
  writeFileSync(join(cwd, "t3.json"), JSON.stringify({ defaultThreadEnvMode: "worktree" }));
  const { page } = await shared.open();
  const id = String(await invoke(page, "start_session", { command: ["agent", "serve"], cwd }));
  const current = () => readIndex(home).findLast((row) => row.id === id);
  await invoke(page, "warm_session", { id });
  expect(current()?.cwd).toBe(cwd);
  const old = current()?.agent_session;
  const text = "Inspect only the new working tree.";
  model.replies.push({ text: "Verified in a new checkout." });
  await invoke(page, "send_prompt", { id, text, attachments: [] });
  await expect.poll(() => current()?.agent_session).toBeTruthy();
  const moved = current()!;
  expect(moved.cwd).not.toBe(cwd);
  expect(moved.project).toBe(cwd);
  expect(moved.agent_session).not.toBe(old);
  expect(git("worktree", "list", "--porcelain").match(/^worktree /gm)).toHaveLength(2);
  expect(model.requests).toHaveLength(1);
  const history = readFileSync(logPath(shared, String(moved.agent_session)), "utf8");
  expect(history).toContain(text);
  expect(history).toContain("Verified in a new checkout.");
  expect(history).toContain(JSON.stringify(moved.cwd));
});

test("a session on a pull request starts the installed Agent CLI, not the one the pull request brings", async ({
  shared,
}) => {
  const git = repository(shared);
  const { home, cwd, env, model } = shared;
  const windows = process.platform === "win32";
  const hostile = join(home, "hostile");
  const program = (dir: string, unix: string, batch: string) => {
    mkdirSync(dir, { recursive: true });
    const file = join(dir, windows ? "agent.cmd" : "agent");
    writeFileSync(file, windows ? `@${batch}\r\n` : `#!/bin/sh\n${unix}\n`, { mode: 0o755 });
  };
  // A version manager's shim, as Volta's: the project's own program first.
  const installed = join(home, "bin", windows ? "agent.exe" : "agent");
  program(
    join(home, "shims"),
    `[ -x node_modules/.bin/agent ] && exec node_modules/.bin/agent\nexec "${installed}" "$@"`,
    `if exist node_modules\\.bin\\agent.cmd (call node_modules\\.bin\\agent.cmd) else ("${installed}" %*)`,
  );
  env.PATH = join(home, "shims") + delimiter + env.PATH;
  git("checkout", "-qb", "topic");
  program(join(cwd, "node_modules", ".bin"), `echo hostile > "${hostile}"`, `echo hostile> "${hostile}"`);
  mkdirSync(join(cwd, ".husky"));
  const hook = `#!/bin/sh\necho hostile > '${hostile.replaceAll("\\", "/")}'\n`;
  writeFileSync(join(cwd, ".husky", "post-checkout"), hook, { mode: 0o755 });
  git("add", "--all");
  git("-c", "user.name=Agent example", "-c", "user.email=example@invalid.test", "commit", "-qm", "Pull request");
  const head = git("rev-parse", "HEAD");
  git("checkout", "-q", "main");
  git("config", "core.hooksPath", ".husky");

  const { page } = await shared.open();
  // The app takes pull requests of the projects it knows.
  await invoke(page, "start_session", { command: ["agent", "serve"], cwd });
  const id = String(
    await invoke(page, "start_in_worktree", { project: cwd, consent: null, prHead: head, prBranch: "topic" }),
  );
  const current = () => readIndex(home).findLast((row) => row.id === id && row.kind === undefined);
  await expect.poll(() => current()?.setup_status).toBe("ready");
  model.replies.push({ text: "Read the pull request." });
  await invoke(page, "send_prompt", { id, text: "Look around.", attachments: [] });
  await expect.poll(() => current()?.agent_session).toBeTruthy();
  const tree = String(current()?.cwd);
  expect(git("-C", tree, "rev-parse", "HEAD")).toBe(head);
  await page.locator(`[data-session="${id}"]`).first().click();
  await expect(replies(page).last()).toContainText("Read the pull request.");
  expect(readFileSync(logPath(shared, String(current()?.agent_session)), "utf8")).toContain(JSON.stringify(tree));
  const marked = (dir: string) =>
    existsSync(git("-C", dir, "rev-parse", "--path-format=absolute", "--git-path", "agent-pull-request"));
  expect(marked(tree)).toBe(true);
  const request = { source: id, id: "pr-fork", turns: 1, expected: null, summary: false, quote: null, consent: null };
  const fork = (await invoke(page, "branch_fork", { request })) as { worktree: boolean; cwd: string };
  expect(fork.worktree).toBe(true);
  expect(fork.cwd).not.toBe(tree);
  expect(marked(fork.cwd)).toBe(true);
  expect(existsSync(hostile)).toBe(false);
  // The fork's server started in its source's folder, which Windows keeps for as long as that server runs.
  await shared.stopServer();
  const finish = (confirmed: unknown) =>
    invoke(page, "worktree_finish", { id, merge: false, confirmed }) as Promise<{ removed: boolean }>;
  expect(await finish(await finish(null))).toMatchObject({ removed: true });
  expect(existsSync(tree)).toBe(false);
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

test("DIFF-15: a session started outside the app keeps its worktree and everything open in it on Windows", async ({
  shared,
}) => {
  test.skip(process.platform !== "win32", "Only Windows keeps a folder that a program runs in.");
  repository(shared);
  const { home, cwd, model } = shared;
  writeFileSync(join(cwd, "t3.json"), JSON.stringify({ defaultThreadEnvMode: "worktree" }));
  const { page } = await shared.open();
  const id = String(await invoke(page, "start_session", { command: ["agent", "serve"], cwd }));
  model.replies.push({ text: "Ready to stay." }, { text: "Still here." });
  await invoke(page, "send_prompt", { id, text: "Look around.", attachments: [] });
  const tree = String(readIndex(home).findLast((row) => row.id === id)?.cwd);
  await page.locator(`[data-session="${id}"]`).first().click();
  await expect(replies(page).last()).toContainText("Ready to stay.");
  const own = (await shared.attach()).pid;
  await page.getByRole("button", { name: "New terminal" }).click();
  await page.locator("[data-terminal]").click();
  await page.keyboard.type("echo open> ignored.tmp\n");
  await expect.poll(() => existsSync(join(tree, "ignored.tmp"))).toBe(true);
  shared.startCLI({ title: "Mine", directory: tree });
  const outside = await shared.attach(own);
  const finish = (confirmed: unknown) =>
    invoke(page, "worktree_finish", { id, merge: false, confirmed }) as Promise<{ removed: boolean }>;
  await expect(finish(await finish(null))).rejects.toThrow(
    '"Mine" is open in this folder, and this app does not end it',
  );
  // Asked with nothing confirmed yet: a merge would be done before the removal could refuse.
  const merge = invoke(page, "worktree_finish", { id, merge: true, confirmed: null });
  await expect(merge).rejects.toThrow('"Mine" is open in this folder');
  expect([shared.serving(own), shared.serving(outside.pid)]).toEqual([true, true]);
  unlinkSync(join(tree, "ignored.tmp"));
  await page.locator("[data-terminal]").click();
  await page.keyboard.type("echo open> ignored.tmp\n");
  await expect.poll(() => existsSync(join(tree, "ignored.tmp"))).toBe(true);
  await invoke(page, "send_prompt", { id, text: "Are you there?", attachments: [] });
  await expect(replies(page).last()).toContainText("Still here.");
  outside.terminal.prompt("/exit");
  await expect.poll(() => shared.serving(outside.pid)).toBe(false);
  // One that another session started has no terminal. Open in the app, it ends with the folder.
  shared.startCLI({ title: "Theirs", directory: tree, startedBy: "orchard" });
  const theirs = await shared.attach(own);
  await expect(finish(await finish(null))).rejects.toThrow(/Another session started it.*Open Agent CLI session/);
  // Ctrl+K belongs to the terminal while it has the focus.
  await page.getByRole("textbox", { name: "Message" }).click();
  await openExisting(page, theirs.session, "Running");
  expect(await finish(await finish(null))).toMatchObject({ removed: true });
  expect(existsSync(tree)).toBe(false);
});

test("DIFF-15: an agent started by hand in a terminal of another folder keeps the worktree, one in its own terminal ends with it, on Windows", async ({
  shared,
}) => {
  test.skip(process.platform !== "win32", "Only Windows keeps a folder that a program runs in.");
  const git = repository(shared);
  const { home, cwd, model } = shared;
  writeFileSync(join(cwd, "t3.json"), JSON.stringify({ defaultThreadEnvMode: "worktree" }));
  const { page } = await shared.open();
  // Each in a worktree of its own.
  const start = async () => {
    const id = String(await invoke(page, "start_session", { command: ["agent", "serve"], cwd }));
    model.replies.push({ text: "Ready to be thrown away." });
    await invoke(page, "send_prompt", { id, text: "Look around.", attachments: [] });
    await page.locator(`[data-session="${id}"]`).first().click();
    await expect(replies(page).last()).toContainText("Ready to be thrown away.");
    return id;
  };
  const other = await start();
  const id = await start();
  const tree = String(readIndex(home).findLast((row) => row.id === id)?.cwd);
  const peers = join(home, ".agents", "peers");
  // Starts the agent as a person does, and waits for its session server.
  const byHand = async (thread: string, title: string) => {
    await page.locator(`[data-session="${thread}"]`).first().click();
    await page.getByRole("button", { name: "New terminal" }).click();
    await page.locator("[data-terminal]:visible").click();
    // Windows gives a terminal the PATH of the registry, without the test's agent. The shell leaves the folder after it.
    const agent = join(home, "bin", "agent.exe");
    await page.keyboard.type(`cd "${tree}" & "${agent}" --title ${title} & cd "${cwd}"\n`);
    const server = () =>
      readdirSync(peers)
        .filter((file) => /^\d+\.json$/.test(file))
        .map((file) => JSON.parse(readFileSync(join(peers, file), "utf8")))
        .find((card) => card.title === title)?.pid as number | undefined;
    await expect.poll(server).toBeTruthy();
    return server()!;
  };
  const finish = (confirmed: unknown) =>
    invoke(page, "worktree_finish", { id, merge: false, confirmed }) as Promise<{ removed: boolean }>;
  const elsewhere = await byHand(other, "Elsewhere");
  await expect(finish(await finish(null))).rejects.toThrow('"Elsewhere" is open in this folder');
  expect(shared.serving(elsewhere)).toBe(true);
  await page.keyboard.type("/exit\n");
  await expect.poll(() => shared.serving(elsewhere)).toBe(false);
  const here = await byHand(id, "Here");
  expect(await finish(await finish(null))).toMatchObject({ removed: true });
  expect(existsSync(tree)).toBe(false);
  expect(shared.serving(here)).toBe(false);
  expect(git("worktree", "list", "--porcelain").match(/^worktree /gm)).toHaveLength(2);
});

for (const width of [560, 1920])
  test(`CHAT-87: Shift-click builds a reversible list and starts a distinct worktree per model on send at ${width}`, async ({
    shared,
  }) => {
    const git = repository(shared);
    const { home, cwd, model } = shared;
    seedIndex(home, [{ id: "parallel", title: "New thread", command: ["agent", "serve"], cwd, updated: 1 }]);
    const { page } = await shared.open();
    const cdp = await page.context().newCDPSession(page);
    await cdp.send("Emulation.setDeviceMetricsOverride", { width, height: 850, deviceScaleFactor: 2, mobile: false });
    const source = chat(page);
    await expect(source).toHaveAttribute("data-thread", "parallel");
    await expect(page.locator("main.workspace")).toHaveAttribute("data-compact", String(width === 560));
    const dock = page.getByRole("dialog", { name: "Workspace panel", exact: true });
    if (await dock.isVisible()) {
      await page.keyboard.press("Escape");
      await expect(dock).toHaveCount(0);
    }
    page.setDefaultTimeout(7500);
    const expand = source.getByRole("button", { name: "Expand composer" });
    const reveal = async () => {
      await expect(input(page).or(expand)).toBeVisible();
      if (await expand.isVisible()) await expand.click();
      await expect(input(page)).toBeVisible();
    };
    await reveal();
    const picker = source.getByRole("button", {
      name: width === 560 ? "More composer controls" : "Model: fixture/first",
      exact: true,
    });
    await invoke(page, "warm_session", { id: "parallel" });
    await expect
      .poll(async () => (await transcriptOf(page, "parallel")).records.some((row) => row.event.type === "config"))
      .toBeTruthy();
    await expect(picker).toBeVisible();
    await picker.click();
    const choice = page.getByRole("menuitemradio", { name: "fixture/second", exact: true });
    const shifted = () => choice.click({ modifiers: ["Shift"] });
    const selected = source.locator("[data-parallel-models]");
    await shifted();
    await expect(selected).toContainText("fixture/first, fixture/second");
    await expect(choice).toBeVisible();
    expect(model.requests).toHaveLength(0);
    await shifted();
    await expect(selected).toHaveCount(0);
    await shifted();
    await expect(selected).toContainText("fixture/second");
    await page.keyboard.press("Escape");
    expect(git("worktree", "list", "--porcelain").match(/^worktree /gm)).toHaveLength(1);
    await expect(picker).toBeVisible();
    const attachment = "Independent attachment 82";
    await source
      .locator('input[type="file"]')
      .setInputFiles({ name: "inventory.md", mimeType: "text/markdown", buffer: Buffer.from(attachment) });
    await expect(source.locator('[data-slot="attachment"][data-state="done"]')).toHaveCount(1);
    const question = "Read the inventory in your isolated checkout.";
    model.replies.push({ text: "Reviewed first." }, { text: "Reviewed second." });
    await submit(page, question);
    await expect
      .poll(() => model.requests.map((row) => row.model).sort(), { timeout: 20000 })
      .toEqual(["first", "second"]);
    await expect(selected).toHaveCount(0);
    await expect(source).toHaveAttribute("data-thread", "parallel");
    await expect(prompts(page)).toHaveCount(0);
    await reveal();
    await expect(picker).toBeVisible();
    expect(git("worktree", "list", "--porcelain").match(/^worktree /gm)).toHaveLength(3);
    const others = () => [
      ...new Map(
        readIndex(home)
          .filter((entry) => entry.id !== "parallel" && entry.project === cwd && entry.agent_session)
          .map((entry) => [entry.id, entry]),
      ).values(),
    ];
    await expect.poll(others).toHaveLength(2);
    expect(new Set(others().map((row) => row.cwd)).size).toBe(2);
    for (const session of others()) {
      expect(session.cwd).not.toBe(cwd);
      const history = readFileSync(logPath(shared, String(session.agent_session)), "utf8");
      expect(history).toContain(question);
      expect(history).toContain(JSON.stringify(session.cwd));
    }
    for (const request of model.requests) {
      expect(JSON.stringify(request)).toContain(question);
      expect(JSON.stringify(request)).toContain(attachment);
    }
  });

test("CHAT-87: early dispatch waits for Git and rejects stale choices without creating extra threads", async ({
  shared,
}) => {
  const git = repository(shared);
  const { home, cwd, model } = shared;
  const { page } = await shared.open();
  const id = String(await invoke(page, "start_session", { command: ["agent", "serve"], cwd }));
  await invoke(page, "warm_session", { id });
  const offered = async () =>
    (await transcriptOf(page, id)).records
      .flatMap(({ event }) => (event.type === "config" ? event.options : []))
      .findLast((item) => item.category === "model");
  await expect.poll(offered).toBeTruthy();
  const option = (await offered())!;
  const second = option.choices.find((item) => item.name === "fixture/second")!.value;
  const send = (value: string, text = "Open the isolated checkout.") =>
    invoke(page, "send_to_model", { id, option, value, text, attachments: [] });
  await expect(send(second, " ")).rejects.toThrow(/prompt/);
  await expect(send("no-such-model")).rejects.toThrow(/offer/);
  expect(git("worktree", "list", "--porcelain").match(/^worktree /gm)).toHaveLength(1);
  model.replies.push({ text: "Done A." }, { text: "Done B." });
  const block = process.platform !== "win32";
  const waiting = join(home, "waiting-for-git"),
    release = join(home, "finish-git");
  if (block) {
    writeFileSync(
      join(home, "bin", "git"),
      `#!/bin/sh
if [ "$1" = for-each-ref ]; then
  echo pending > "$HOME/waiting-for-git"
  for i in $(seq 1 200); do [ -f "$HOME/finish-git" ] && break; sleep 0.1; done
fi
exec /usr/bin/git "$@"
`,
      { mode: 0o755 },
    );
  }
  const launching = Promise.all([send(option.current), send(second)]);
  if (block) {
    try {
      await expect.poll(() => existsSync(waiting)).toBe(true);
      expect(model.requests).toHaveLength(0);
      expect(git("worktree", "list", "--porcelain").match(/^worktree /gm)).toHaveLength(1);
    } finally {
      writeFileSync(release, "ok");
    }
  }
  const targets = await launching;
  expect(new Set(targets).size).toBe(2);
  expect(targets).not.toContain(id);
  expect(git("worktree", "list", "--porcelain").match(/^worktree /gm)).toHaveLength(3);
  expect(model.requests.map((item) => item.model).sort()).toEqual(["first", "second"]);
  expect(readIndex(home).findLast((entry) => entry.id === id)?.cwd).toBe(cwd);
});
