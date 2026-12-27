import type { Locator, Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  realpathSync,
  rmSync,
  statSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { join } from "node:path";
import { invoke, readIndex } from "./app";
import { expect, findExisting, openExisting, test } from "./serve-fixture";
import { capture, chat, dialog, input, openSource, original, prompts, replies, submit } from "./serve-command-fixture";

async function command(page: Page, text: string) {
  await submit(page, text + " ");
  const panel = dialog(page, text.split(" ")[0]!);
  await expect(panel).toBeVisible();
  return panel;
}

async function done(panel: Locator) {
  await panel.getByRole("button", { name: "Done" }).click();
  await expect(panel).toHaveCount(0);
}

async function rejected(page: Page, text: string, reason: string) {
  await submit(page, text + " ");
  await expect(chat(page).getByRole("alert")).toContainText(reason);
  // While the window still shows a turn, a refused command comes back as it was typed, with its last space.
  await expect.poll(async () => (await input(page).inputValue()).trimEnd()).toBe(text);
}

function sessions(home: string) {
  const dir = join(home, ".agents", "sessions");
  return existsSync(dir)
    ? readdirSync(dir)
        .filter((file) => file.endsWith(".jsonl"))
        .sort()
    : [];
}

function exported(path: string) {
  const text = readFileSync(path, "utf8");
  if (process.platform !== "win32") expect(statSync(path).mode & 0o777).toBe(0o600);
  expect(text).toContain(original);
  expect(text).toContain("Original answer.");
  return text;
}

test("/export saves a private snapshot and Markdown, refuses an existing file and accepts a new destination", async ({
  shared,
}) => {
  const { page, server } = await openSource(shared);
  const { home, cwd, model } = shared;
  const source = join(home, ".agents", "sessions", server.session + ".jsonl");
  const target = join(cwd, "session-" + server.session + ".jsonl");
  const before = server.history();
  const copy = await command(page, "/export");
  await expect(copy.locator("pre")).toContainText("Exported to " + target);
  await capture(page, "export");
  await done(copy);
  const snapshot = exported(target);
  // The automatic title can finish after the export. It may append a record to the source file.
  expect(readFileSync(source, "utf8").startsWith(snapshot)).toBe(true);
  const existing = join(cwd, "README.md");
  writeFileSync(existing, "Do not replace.\n");
  await rejected(page, "/export README.md", "exists. The file was left unchanged. Choose a new export path.");
  expect(readFileSync(existing, "utf8")).toBe("Do not replace.\n");
  const markdown = join(cwd, "conversation notes.md");
  const retry = await command(page, "/export conversation notes.md");
  await expect(retry.locator("pre")).toContainText("Exported to " + markdown);
  await done(retry);
  expect(exported(markdown)).not.toContain('"type":"session"');
  expect(server.history()).toEqual(before);
  expect(model.requests).toHaveLength(1);
});

test("/export from an unsaved session requires an explicit Markdown path and creates no session file", async ({
  shared,
}) => {
  const { page, server } = await openSource(shared, { noSession: true });
  const { cwd, home, model } = shared;
  const status = await command(page, "/session");
  await expect(status.locator("pre")).toContainText("File: not saved");
  await done(status);
  await rejected(page, "/export", "export to a .md path");
  expect(existsSync(join(cwd, "session-" + server.session + ".jsonl"))).toBe(false);
  await rejected(page, "/copy-session-path", "This session is not saved");
  await rejected(page, "/import missing.jsonl", "This session is not saved");
  const path = join(cwd, "explicit.md");
  const panel = await command(page, "/export explicit.md");
  await expect(panel.locator("pre")).toContainText("Exported to " + path);
  await done(panel);
  exported(path);
  expect(sessions(home)).toEqual([]);
  expect(existsSync(join(home, ".agents", "history.jsonl"))).toBe(false);
  expect(model.requests).toHaveLength(1);
});

test("/import cancels or rejects a missing, damaged or duplicate file, then opens a separate conversation", async ({
  shared,
}) => {
  const { page, server, id } = await openSource(shared);
  const { home, cwd, model } = shared;
  const before = server.history();
  const source = readFileSync(join(home, ".agents", "sessions", server.session + ".jsonl"), "utf8");
  const [first, ...tail] = source.split("\n");
  const header = (name: string) => JSON.stringify({ ...JSON.parse(first!), id: name }) + "\n";
  const imported = "transferred02";
  const sample = header(imported) + tail.join("\n");
  writeFileSync(join(cwd, "import me.jsonl"), sample);
  writeFileSync(join(cwd, "existing.jsonl"), source);
  writeFileSync(join(cwd, "damaged.jsonl"), header("broken01") + "{\n");
  const unchanged = async () => {
    expect(sessions(home)).toEqual([server.session + ".jsonl"]);
    await expect(chat(page)).toHaveAttribute("data-thread", id);
    expect(server.history()).toEqual(before);
    expect(model.requests).toHaveLength(1);
  };
  await rejected(page, "/import", "Usage: /import <file.jsonl>");
  await rejected(page, "/import unavailable.jsonl", "Choose an existing session .jsonl file");
  await unchanged();
  const request = "/import import me.jsonl";
  const choose = async (text: string) => {
    const panel = await command(page, text);
    await panel.getByRole("button", { name: "Import conversation" }).click();
    return panel;
  };
  const cancel = await command(page, request);
  await expect(cancel.locator("pre")).toContainText("import me.jsonl as a separate conversation?");
  await capture(page, "import");
  await done(cancel);
  await unchanged();
  for (const [file, reason] of [
    ["damaged.jsonl", "broken01.jsonl:2:"],
    ["existing.jsonl", "is already here"],
  ] as const) {
    const panel = await choose("/import " + file);
    await expect(panel.getByRole("alert")).toContainText(reason);
    await done(panel);
    await unchanged();
  }
  await expect(await choose(request)).toHaveCount(0);
  await expect(chat(page)).not.toHaveAttribute("data-thread", id);
  await expect(prompts(page)).toHaveText([/Keep the original conversation\./]);
  await expect(replies(page)).toHaveText([/Original answer\./]);
  const copy = await shared.attach(server.pid);
  expect(copy.session).toBe(imported);
  expect(sessions(home)).toEqual([server.session + ".jsonl", imported + ".jsonl"].sort());
  expect(model.requests).toHaveLength(1);
  model.replies.push({ text: "Import continued." });
  await submit(page, "Only in the imported copy.");
  await expect(replies(page).last()).toContainText("Import continued.");
  expect(JSON.stringify(model.requests[1]!.messages)).toContain(original);
  expect(JSON.stringify(copy.history())).toContain("Only in the imported copy.");
  expect(readFileSync(join(cwd, "import me.jsonl"), "utf8")).toBe(sample);
  expect(server.history()).toEqual(before);
  await page.getByRole("button", { name: "Go back", exact: true }).click();
  await expect(chat(page)).toHaveAttribute("data-thread", id);
  await expect(prompts(page)).toHaveText([/Keep the original conversation\./]);
});

test("/workspace validates folders, persists an extra directory, and removes access without deleting its contents", async ({
  shared,
}) => {
  const { app, page, id, server } = await openSource(shared);
  const { home, cwd, model } = shared;
  const folder = join(home, "shared notes");
  const retained = join(folder, "keep.txt");
  mkdirSync(folder);
  writeFileSync(retained, "Still here.\n");
  writeFileSync(join(cwd, "not-a-directory"), "File.\n");
  const path = join(home, ".agents", "sessions", server.session + ".jsonl");
  const dirs = () =>
    readFileSync(path, "utf8")
      .trimEnd()
      .split("\n")
      .map((line) => JSON.parse(line))
      .findLast((row) => row.type === "extra_dirs")?.dirs ?? [];
  const before = server.history();
  await rejected(page, "/workspace add", "Usage: /workspace");
  await rejected(page, "/workspace add missing", "Cannot open missing");
  await rejected(page, "/workspace add not-a-directory", "is not a directory");
  expect(dirs()).toEqual([]);
  const empty = await command(page, "/workspace");
  await expect(empty.locator("pre")).toContainText("No extra directories.");
  await done(empty);
  for (const reason of ["Added ", "is already added as"]) {
    const add = await command(page, "/workspace add ../shared notes");
    await expect(add.locator("pre")).toContainText(reason);
    await expect(add.locator("pre")).toContainText("Extra directories:");
    await expect(add.getByRole("button", { name: "Remove " + folder, exact: true })).toHaveCount(1);
    await done(add);
    expect(dirs()).toEqual([folder]);
  }
  await app.quit();
  await shared.stopServer();
  const next = await shared.open();
  await expect(chat(next.page)).toHaveAttribute("data-thread", id);
  await expect(replies(next.page)).toHaveText([/Original answer\./]);
  const panel = await command(next.page, "/workspace list");
  await expect(panel.locator("pre")).toContainText(folder);
  await panel.getByRole("button", { name: "Remove " + folder, exact: true }).click();
  await expect(panel.locator("pre")).toContainText("Removed " + folder);
  await expect(panel.locator("pre")).toContainText("No extra directories.");
  await done(panel);
  expect(dirs()).toEqual([]);
  expect(readFileSync(retained, "utf8")).toBe("Still here.\n");
  await rejected(next.page, "/workspace remove ../shared notes", "is not an extra directory.");
  expect(server.history()).toEqual(before);
  expect(model.requests).toHaveLength(1);
});

test("/rename-title updates the saved name, terminal, session picker and sidebar without a turn", async ({
  shared,
}) => {
  const { page, server, id } = await openSource(shared);
  const { home, model } = shared;
  const path = join(home, ".agents", "sessions", server.session + ".jsonl");
  const before = server.history();
  const name = "Review the July ledger";
  await rejected(page, "/rename-title", "Usage: /rename-title <name>");
  const panel = await command(page, "/rename-title " + name);
  await expect(panel.locator("pre")).toHaveText("Renamed to " + name);
  await done(panel);
  expect(readFileSync(path, "utf8")).toContain(name);
  await expect.poll(server.terminal.title).toBe(name);
  await expect(page.locator(`[data-session="${id}"]`)).toContainText(name);
  const session = await findExisting(page, server.session, "Running");
  await expect(session.row).toContainText(name);
  await capture(page, "renamed");
  await page.keyboard.press("Escape");
  await expect(session.dialog).toHaveCount(0);
  expect(server.history()).toEqual(before);
  expect(model.requests).toHaveLength(1);
});

test("BAR-47: title and sidebar regenerate through the CLI without sending a prompt or losing a good name", async ({
  shared,
}) => {
  const config = join(shared.home, ".agents", "app");
  mkdirSync(config, { recursive: true });
  writeFileSync(
    join(config, "keybindings.json"),
    JSON.stringify([{ key: "mod+shift+u", command: "thread.regenerateTitle" }]),
  );
  const { page, server, id } = await openSource(shared);
  const title = page.getByRole("button", { name: /^Thread actions for / });
  const row = page.locator('[data-session="' + id + '"]');
  const regenerate = page.getByRole("menuitem", { name: "Regenerate title" });
  const { model } = shared;
  await expect(title).toHaveAccessibleName(/Shared window/);
  const history = server.history();
  const requests = model.titleRequests.length;
  const gate = Promise.withResolvers<void>();
  model.titleReplies.push({ text: "A new label", wait: gate.promise }, { error: "Title unavailable." });
  try {
    await title.click();
    await regenerate.click();
    await expect.poll(() => model.titleRequests.length).toBe(requests + 1);
    await row.click({ button: "right" });
    await expect(page.getByRole("menuitem", { name: "Regenerating…" })).toBeDisabled();
    await expect(page.getByRole("menuitem", { name: "Rename…" })).toBeDisabled();
    await page.keyboard.press("Escape");
  } finally {
    gate.resolve();
  }
  const name = "project｜A new label";
  await expect(row).toContainText(name);
  await expect(title).toHaveAccessibleName("Thread actions for " + name);
  await expect.poll(server.terminal.title).toBe(name);
  const path = join(shared.home, ".agents", "sessions", server.session + ".jsonl");
  const saved = readFileSync(path, "utf8");
  expect(saved).toContain(name);
  await row.click({ button: "right" });
  await regenerate.click();
  await expect(page.getByText("Failed to regenerate title", { exact: true })).toBeVisible();
  await expect(row).toContainText(name);
  await expect(title).toHaveAccessibleName("Thread actions for " + name);
  expect(readFileSync(path, "utf8")).toBe(saved);
  expect(server.history()).toEqual(history);
  expect(model.requests).toHaveLength(1);
  expect(model.titleRequests).toHaveLength(requests + 2);
  model.titleReplies.push({ text: "After recovery" });
  await page.keyboard.press("ControlOrMeta+Shift+KeyU");
  await expect(title).toHaveAccessibleName("Thread actions for project｜After recovery");
  await expect.poll(server.terminal.title).toBe("project｜After recovery");
  expect(model.titleRequests).toHaveLength(requests + 3);
  expect(server.history()).toEqual(history);
  expect(model.requests).toHaveLength(1);
});

test("/rename-title-ai uses the first prompt, and an empty model reply keeps the previous title", async ({
  shared,
}) => {
  const settings = join(shared.home, ".agents", "settings.json");
  writeFileSync(
    settings,
    JSON.stringify({ ...JSON.parse(readFileSync(settings, "utf8")), small_model: "fixture/second" }),
  );
  const { page, server, id } = await openSource(shared);
  const { home, model } = shared;
  const path = join(home, ".agents", "sessions", server.session + ".jsonl");
  const before = server.history();
  // USE-03: the local model returns usage even for generated titles. Only the conversation is billable here.
  const counted = async () => {
    const now = Date.now();
    const summary = (await invoke(page, "usage_summary", { input: { edges: [now - 3600000, now + 1000] } })) as {
      buckets: { records: number }[];
    };
    return summary.buckets.reduce((sum, bucket) => sum + bucket.records, 0);
  };
  expect(await counted()).toBe(1);
  model.titleReplies.push({ text: "Review a conversation" }, { text: "   " }, { error: "Title unavailable." });
  const panel = await command(page, "/rename-title-ai");
  const name = "project｜Review a conversation";
  await expect(panel.locator("pre")).toHaveText("Renamed to " + name);
  await done(panel);
  expect(model.requests[0]?.model).toBe("first");
  expect(model.titleRequests.at(-1)?.model).toBe("second");
  expect(JSON.stringify(model.titleRequests.at(-1)?.messages)).toContain(original);
  const saved = readFileSync(path, "utf8");
  expect(saved).toContain(name);
  await expect.poll(server.terminal.title).toBe(name);
  await rejected(page, "/rename-title-ai", "The model gave no title.");
  await rejected(page, "/rename-title-ai", "Title unavailable.");
  const session = await findExisting(page, server.session, "Running");
  await expect(session.row).toContainText(name);
  await page.keyboard.press("Escape");
  await expect(session.dialog).toHaveCount(0);
  expect(readFileSync(path, "utf8")).toBe(saved);
  await expect(page.locator(`[data-session="${id}"]`)).toContainText(name);
  expect(server.history()).toEqual(before);
  expect(model.requests).toHaveLength(1);
  expect(await counted()).toBe(1);
});

test("/workspace Tab completes local directories and offers only added entries for removal", async ({ shared }) => {
  const { page, server } = await openSource(shared);
  const { cwd, home, model } = shared;
  const directory = join(home, "shared notes");
  mkdirSync(directory);
  mkdirSync(join(cwd, "nested"));
  mkdirSync(join(home, "spare"));
  writeFileSync(join(home, "shared file"), "File.\n");
  writeFileSync(join(directory, "retained.md"), "Leave this file in place.\n");
  const before = server.history();
  const box = input(page);
  const complete = async (text: string, target: string) => {
    await box.fill(text);
    const option = page.getByRole("listbox").getByRole("option", { selected: true });
    await expect(option).toContainText(target);
    await expect(page.getByRole("listbox")).not.toContainText("shared file");
    if (text.startsWith("/workspace remove ")) {
      await expect(page.getByRole("listbox").getByRole("option")).toHaveCount(1);
      await expect(page.getByRole("listbox")).not.toContainText("spare");
    }
    await box.press("Tab");
    await expect(box).toBeFocused();
    return box.inputValue();
  };
  for (const prefix of ["~/", home + "/", "../"]) {
    const target = prefix + "shared notes/";
    const result = await complete("/workspace add " + prefix + "sha", target);
    expect(result).toBe("/workspace add " + target);
    await expect(dialog(page, "/workspace")).toHaveCount(0);
  }
  await box.press("Enter");
  const panel = dialog(page, "/workspace");
  await expect(panel.locator("pre")).toContainText("Added " + directory);
  await done(panel);
  const nested = await command(page, "/workspace add nested");
  await expect(nested.locator("pre")).toContainText("already in the workspace");
  await expect(nested.getByRole("button", { name: /^Remove / })).toHaveCount(1);
  await done(nested);
  const remove = await complete("/workspace remove " + home + "/s", directory);
  expect(remove.trimEnd()).toBe("/workspace remove " + directory);
  await box.press("Enter");
  await expect(panel.locator("pre")).toContainText("Removed " + directory);
  await expect(panel.locator("pre")).toContainText("No extra directories.");
  await done(panel);
  expect(readFileSync(join(directory, "retained.md"), "utf8")).toBe("Leave this file in place.\n");
  expect(server.history()).toEqual(before);
  expect(model.requests).toHaveLength(1);
});

test("/rename-title-ai waits for a running turn and never submits the command as a prompt", async ({ shared }) => {
  const { page, server, id } = await openSource(shared);
  const { model } = shared;
  const second = "Continue the original conversation.";
  const name = "project｜A title chosen after the turn";
  const hold = model.pause({ text: "Finishing the second reply." });
  try {
    await submit(page, second);
    await expect(replies(page).last()).toContainText("Finishing the second reply.");
    const previous = model.titleRequests.length;
    model.titleReplies.push({ text: "A title chosen after the turn" });
    await submit(page, "/rename-title-ai ");
    await expect(input(page)).toHaveValue("");
    await expect(chat(page).getByRole("alert")).toHaveCount(0);
    await expect(page.locator(`[data-session="${id}"]`)).not.toContainText(name);
    expect(model.titleRequests).toHaveLength(previous);
  } finally {
    hold();
  }
  const panel = dialog(page, "/rename-title-ai");
  await expect(panel.locator("pre")).toHaveText("Renamed to " + name);
  await done(panel);
  await expect.poll(server.terminal.title).toBe(name);
  await expect(page.locator(`[data-session="${id}"]`)).toContainText(name);
  const title = JSON.stringify(model.titleRequests.at(-1)?.messages);
  expect(title).toContain(original);
  expect(title).not.toContain(second);
  expect(JSON.stringify(server.history())).not.toContain("/rename-title-ai");
  expect(model.requests).toHaveLength(2);
});

function settings(home: string) {
  return JSON.parse(readFileSync(join(home, ".agents", "settings.json"), "utf8"));
}

test("/session reports the actual session id, file and token usage including its percentage", async ({ shared }) => {
  const { page, server } = await openSource(shared);
  const { home, model } = shared;
  model.replies.push({ text: "Counted tokens.", inputTokens: 11000 });
  await submit(page, "Measure context usage.");
  await expect(replies(page).last()).toContainText("Counted tokens.");
  await expect.poll(() => server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(2);
  const file = join(home, ".agents", "sessions", server.session + ".jsonl");
  const before = readFileSync(file, "utf8");
  const status = await command(page, "/session");
  const summary = status.locator("pre");
  await expect(summary).toContainText("Session ID: " + server.session);
  await expect(summary).toContainText("File: " + file);
  await expect(summary).toContainText("Context: 11k of 200k (5%)");
  await capture(page, "session");
  await done(status);
  expect(readFileSync(file, "utf8")).toBe(before);
  expect(model.requests).toHaveLength(2);
});

test("/context-window accepts both boundaries, scopes the override per model and removes it on auto", async ({
  shared,
}) => {
  const { page, server } = await openSource(shared);
  const { home, model } = shared;
  const baseline = server.history();
  const windows = () => settings(home).context_windows ?? {};
  // The CLI stores provider/model keys. Custom model ids already include the provider prefix.
  const key = "fixture/fixture/first";
  const chooseModel = async (from: string, to: string) => {
    await chat(page)
      .getByRole("button", { name: "Model: fixture/" + from })
      .click();
    await page.getByRole("menuitemradio", { name: "fixture/" + to }).click();
    await expect(chat(page).getByRole("button", { name: "Model: fixture/" + to })).toBeVisible();
  };
  const current = await command(page, "/context-window");
  await expect(current.locator("pre")).toContainText("200k. Set 100k to 1M or auto");
  await done(current);
  for (const [value, count, printed] of [
    ["100k", 100000, "100k"],
    ["1M", 1000000, "1.0M"],
    ["200k", 200000, "200k"],
  ] as const) {
    const saved = await command(page, "/context-window " + value);
    await expect(saved.locator("pre")).toContainText("Set " + key + " to " + printed);
    await done(saved);
    await expect.poll(windows).toEqual({ [key]: count });
    if (value === "100k") {
      await chooseModel("first", "second");
      const second = await command(page, "/context-window");
      await expect(second.locator("pre")).toContainText("200k. Set 100k to 1M or auto");
      await done(second);
      await chooseModel("second", "first");
    }
    const updated = await command(page, "/context-window");
    await expect(updated.locator("pre")).toContainText(printed + ". Set 100k to 1M or auto");
    await done(updated);
  }
  for (const size of ["99k", "1001k"]) {
    await rejected(page, "/context-window " + size, "Context window must be 100k to 1M, got " + size);
    expect(windows()).toEqual({ [key]: 200000 });
  }
  const reset = await command(page, "/context-window auto");
  await expect(reset.locator("pre")).toHaveText("Back to 200k");
  await capture(page, "context-window");
  await done(reset);
  await expect.poll(windows).toEqual({});
  expect(server.history()).toEqual(baseline);
  expect(model.requests).toHaveLength(1);
});

for (const [style, levels] of [
  ["ponytail", ["off", "lite", "full", "ultra"]],
  ["caveman", ["off", "full", "ultra", "wenyan"]],
] as const) {
  test("/" + style + " shows every supported level, saves it and rejects an unknown value", async ({ shared }) => {
    const { page, server } = await openSource(shared);
    const { home, model } = shared;
    const baseline = server.history();
    const name = "/" + style;
    const available = "Levels: " + levels.join(", ");
    const current = async (value: string) => {
      const panel = await command(page, name);
      await expect(panel.locator("pre")).toHaveText(value + ". " + available);
      if (value === levels.at(-1)) await capture(page, style);
      await done(panel);
    };
    await current("off");
    for (const level of [...levels.slice(1), "off"]) {
      const save = await command(page, name + " " + level);
      await expect(save.locator("pre")).toHaveText("Level set to " + level);
      await done(save);
      await expect.poll(() => settings(home)[style]).toBe(level);
      await current(level);
      if (level === levels.at(-1)) {
        await rejected(page, name + " bogus", "Unknown " + style + " level bogus. " + available);
        expect(settings(home)[style]).toBe(level);
      }
    }
    expect(server.history()).toEqual(baseline);
    expect(model.requests).toHaveLength(1);
  });
}

test("/code-mode changes the Code tool available to the following model turn", async ({ shared }) => {
  const { page } = await openSource(shared);
  const { model, home } = shared;
  const tools = () => model.requests.at(-1)?.tools ?? [];
  const code = expect.objectContaining({ name: "Code" });
  expect(tools()).not.toContainEqual(code);
  for (const enabled of [true, false]) {
    const status = enabled ? "on" : "off";
    const panel = await command(page, "/code-mode");
    await expect(panel.locator("pre")).toHaveText("Code mode " + status);
    await capture(page, "code-" + status);
    await done(panel);
    await expect.poll(() => settings(home).code_mode).toBe(enabled);
    const reply = "Checked tools " + status + ".";
    model.replies.push({ text: reply });
    await submit(page, "Review the tools " + status + ".");
    await expect(replies(page).last()).toContainText(reply);
    if (enabled) expect(tools()).toContainEqual(code);
    else expect(tools()).not.toContainEqual(code);
  }
  expect(model.requests).toHaveLength(3);
  expect(JSON.stringify(model.requests.map((request) => request.messages))).not.toContain("/code-mode");
});

test("/permissions follows the composer shortcut and reports the available modes for an unknown choice", async ({
  shared,
}) => {
  const { page, server } = await openSource(shared);
  const before = server.history();
  await input(page).click();
  await page.keyboard.press("ControlOrMeta+Shift+A");
  const picker = chat(page).getByRole("button", { name: /^Mode:/ });
  await expect(picker).toHaveAccessibleName(/^Mode: accept edits$/i);
  const panel = await command(page, "/permissions");
  await expect(panel.locator("pre")).toHaveText("Mode: accept-edits");
  for (const label of ["ask", "accept edits", "auto", "full access"]) {
    await expect(panel.getByRole("button", { name: new RegExp(label + " · .+", "i") })).toBeVisible();
  }
  await capture(page, "modes");
  await done(panel);
  await rejected(page, "/permissions bogus", "Unknown mode bogus. Modes: ask, accept edits, auto, full access");
  await expect(picker).toHaveAccessibleName(/^Mode: accept edits$/i);
  const restore = await command(page, "/permissions ask");
  await expect(restore.locator("pre")).toHaveText("Mode set to ask.");
  await done(restore);
  await expect(picker).toHaveAccessibleName(/^Mode: ask$/i);
  expect(server.history()).toEqual(before);
  expect(shared.model.requests).toHaveLength(1);
});

test("/memory on and off persist and a bad argument returns usage without changing the saved setting", async ({
  shared,
}) => {
  const { page, server } = await openSource(shared, { trustProject: true });
  const { home, model } = shared;
  const before = server.history();
  for (const name of ["off", "on"]) {
    const changed = await command(page, "/memory " + name);
    await expect(changed.locator("pre")).toHaveText("Memory mode " + name);
    await done(changed);
    await expect.poll(() => settings(home).memory_mode).toBe(name === "on");
    const panel = await command(page, "/memory");
    await expect(panel.locator("pre")).toContainText("Memory " + name + " · instruction sources");
    await expect(panel.getByRole("button", { name: "Enable memory" })).toBeVisible();
    await expect(panel.getByRole("button", { name: "Disable memory" })).toBeVisible();
    await capture(page, "memory-" + name);
    await done(panel);
    await rejected(page, "/memory bogus", "Usage: /memory [on|off]");
    expect(settings(home).memory_mode).toBe(name === "on");
  }
  expect(server.history()).toEqual(before);
  expect(model.requests).toHaveLength(1);
});

test("/reload-skills refreshes the same running session and /skill-usage orders all counts including removed skills", async ({
  shared,
}) => {
  const { page, server } = await openSource(shared);
  const { home, model, cwd } = shared;
  const root = join(home, ".agents");
  const before = server.history();
  const peer = await server.managed();
  const additions = () =>
    peer.lines
      .findLast((row) => row.update?.sessionUpdate === "available_commands_update")
      ?.update?.availableCommands?.map((command) => command.name)
      .filter((name) => name.startsWith("skill:") || name.startsWith("prompt:"))
      .sort();
  await expect.poll(additions).toEqual([]);
  for (const name of ["organize", "write", "unused"]) {
    const dir = join(root, "skills", name);
    mkdirSync(dir, { recursive: true });
    writeFileSync(
      join(dir, "SKILL.md"),
      "---\nname: " + name + "\ndescription: Help with " + name + ".\n---\nReview the current work.\n",
    );
  }
  const prompt = join(root, "prompts", "notes.md");
  mkdirSync(join(root, "prompts"), { recursive: true });
  writeFileSync(prompt, "Review the project notes.\n");
  const reload = async (expected: string, names: string[]) => {
    const panel = await command(page, "/reload-skills");
    await expect(panel.locator("pre")).toHaveText("Reloaded: " + expected);
    await done(panel);
    await expect.poll(additions).toEqual(names);
    expect(peer.lines.filter((line) => line.reloading)).toHaveLength(0);
    expect(peer.lines.filter((line) => line.session).at(-1)?.session).toBe(server.session);
    expect(peer.lines[0]!.server).toBe(server.pid);
  };
  await reload("3 skills, 1 prompts", ["prompt:notes", "skill:organize", "skill:unused", "skill:write"]);
  const events = ["write", "retired", "organize", "write"].map((skill, index) =>
    JSON.stringify({ at: 100 + index, skill, by: index % 2 === 0 ? "agent" : "user", cwd }),
  );
  const log = join(root, "skill-usage.jsonl");
  writeFileSync(log, [...events, "partial"].join("\n"));
  const counts = async (unused: boolean) => {
    const panel = await command(page, "/skill-usage");
    const rows = (await panel.locator("pre").innerText()).split("\n").map((line) => line.trim().replace(/ +/g, " "));
    expect(rows).toEqual([
      "uses per skill, least used first",
      ...(unused ? ["0 unused"] : []),
      "1 organize",
      "1 retired",
      "2 write",
    ]);
    await capture(page, unused ? "skill-usage" : "skill-usage-updated");
    await done(panel);
  };
  await counts(true);
  for (const name of ["unused", "write"]) rmSync(join(root, "skills", name, "SKILL.md"));
  rmSync(prompt);
  await reload("1 skills, 0 prompts", ["skill:organize"]);
  await counts(false);
  expect(readFileSync(log, "utf8")).toBe([...events, "partial"].join("\n"));
  expect(server.history()).toEqual(before);
  expect(model.requests).toHaveLength(1);
});

test("/rtk distinguishes a missing executable, a failed gain and a successful report without exposing it in chat", async ({
  shared,
}) => {
  const { page, server } = await openSource(shared);
  const { home, cwd, model, env } = shared;
  const before = server.history();
  await rejected(page, "/rtk", "Cannot run rtk:");
  const tool = join(home, "bin", process.platform === "win32" ? "rtk.exe" : "rtk");
  // Node running the file named "gain" makes a deterministic nonzero exit portable.
  const gain = join(cwd, "gain");
  // Keep the installed Node next to its shared libraries on macOS and Linux.
  if (process.platform === "win32") copyFileSync(process.execPath, tool);
  else symlinkSync(process.execPath, tool);
  writeFileSync(gain, 'process.stderr.write("report unavailable"); process.exitCode = 2;\n');
  await rejected(page, "/rtk", "rtk gain failed: report unavailable");
  const installed = process.env.ADE_TEST_RTK;
  let expected: string;
  if (installed) {
    rmSync(tool);
    if (process.platform === "win32") copyFileSync(installed, tool);
    else symlinkSync(installed, tool);
    const files = join(cwd, "records");
    mkdirSync(files);
    for (let i = 0; i < 120; i++) writeFileSync(join(files, "file-" + i), "");
    execFileSync(tool, ["ls", "records"], { cwd, env, stdio: "ignore" });
    expected = execFileSync(tool, ["gain"], { cwd, env, encoding: "utf8" }).trimEnd();
    expect(expected).toMatch(/Total commands:\s+1\b/);
    expect(expected).toMatch(/Tokens saved:\s+[1-9]/);
  } else {
    // A CI image without rtk still exercises the stdout and stderr contracts.
    expected = "Tokens saved: 1.4K (92.2%)";
    writeFileSync(gain, "console.log(" + JSON.stringify(expected) + ");\n");
  }
  const panel = await command(page, "/rtk");
  await expect(panel.locator("pre")).toHaveText(expected);
  await capture(page, "rtk-gain");
  await done(panel);
  expect(server.history()).toEqual(before);
  expect(JSON.stringify(server.observer.lines)).not.toContain("Tokens saved:");
  expect(model.requests).toHaveLength(1);
});

test("/context counts an empty session, waits for tool results and matches the composer's context meter", async ({
  shared,
}) => {
  const { cwd, model } = shared;
  writeFileSync(join(cwd, "details.md"), "The monthly meeting takes place on Thursday.\n");
  shared.startCLI();
  const server = await shared.attach();
  const { page } = await shared.open();
  await openExisting(page, server.session, "Running");
  const panel = await command(page, "/context");
  const body = panel.locator("pre");
  const parts = async () => {
    const split = (await body.innerText()).split("\n").map((row) => row.trim().replace(/ +/g, " "));
    const values = Object.fromEntries(
      ["System prompt", "Tool schemas", "Messages", "Tool results", "Images"].map((key) => [
        key,
        split
          .find((row) => row.startsWith(key + " "))
          ?.slice(key.length + 1)
          .split(" ")[0],
      ]),
    );
    expect(values["System prompt"]).toMatch(/^[1-9]/);
    expect(values["Tool schemas"]).toMatch(/^[1-9]/);
    expect(values.Images).toBe("0");
    expect(split).toContain("Cache read write hit");
    return { split, values };
  };
  const empty = await parts();
  expect(empty.values.Messages).toBe("0");
  expect(empty.values["Tool results"]).toBe("0");
  expect(empty.split).toContain("Session 0 0 0%");
  expect(empty.split).toContain("Last request 0 0 0%");
  await capture(page, "context-empty");
  await done(panel);
  expect(model.requests).toHaveLength(0);

  model.replies.push({ tool: { id: "read", name: "Read", input: { file_path: "details.md" } } });
  const release = model.pause({
    text: "The meeting is on Thursday.",
    inputTokens: 5000,
    cacheRead: 10000,
    cacheWrite: 5000,
  });
  try {
    await submit(page, "Read the meeting details.");
    await expect(replies(page).last()).toContainText("The meeting is on Thursday.");
    expect(JSON.stringify(model.requests.at(-1)?.messages)).toContain("The monthly meeting takes place on Thursday.");
    await submit(page, "/context ");
    await expect(input(page)).toHaveValue("");
    await expect(panel).toHaveCount(0);
    await expect(chat(page).getByRole("alert")).toHaveCount(0);
  } finally {
    release();
  }
  await expect(panel).toBeVisible();
  const filled = await parts();
  expect(filled.values.Messages).toMatch(/^[1-9]/);
  expect(filled.values["Tool results"]).toMatch(/^[1-9]/);
  expect(filled.split[0]).toBe("Context 20k of 200k (10%)");
  expect(filled.split).toContain("Session 10k 5k 49%");
  expect(filled.split).toContain("Last request 10k 5k 50%");
  await capture(page, "context-usage");
  await done(panel);
  const latest = server.observer.lines.findLast((line) => line.update?.sessionUpdate === "usage_update")?.update;
  expect(latest?.size).toBe(200000);
  expect(Math.round((latest!.used! / latest!.size!) * 100)).toBe(10);
  const button = chat(page).getByRole("button", { name: "10% of context used", exact: true });
  await button.click();
  const meter = page.locator("[data-slot=prompt-input-context]");
  await expect(meter).toContainText("Context window");
  await expect(meter).toContainText("10% used");
  await expect(meter).toContainText("left");
  await capture(page, "context-meter");
  await page.keyboard.press("Escape");
  await expect(meter).toHaveCount(0);
  expect(model.requests).toHaveLength(2);
  expect(JSON.stringify(server.history())).not.toContain("/context");
  expect(model.received("Cache read write hit")).toBe(false);
});

test("CMD-63 CMD-66 CMD-69 CMD-81 CMD-84 CMD-85: an alias is offered and runs the command it stands for, in the window and the terminal", async ({
  shared,
}) => {
  const { home, cwd, model } = shared;
  const { page, server } = await openSource(shared);
  const before = server.history();
  const folder = join(home, "shared notes");
  mkdirSync(folder);
  writeFileSync(join(cwd, "untracked.txt"), "One new line.\n");
  for (const alias of [
    "new",
    "rename",
    "branch",
    "add-dir",
    "approvals",
    "cost",
    "diff",
    "ps",
    "rewind",
    "cd",
    "pwd",
  ]) {
    await input(page).fill("/" + alias);
    await expect(page.getByRole("option", { name: new RegExp("^/" + alias + "\\b") }).first()).toBeVisible();
  }
  const run = async (typed: string, stands: string, text: string | RegExp) => {
    await submit(page, typed + " ");
    const panel = dialog(page, stands);
    await expect(panel).toContainText(text);
    return panel;
  };
  await done(await run("/rename July ledger", "/rename-title", "Renamed to July ledger"));
  await expect.poll(server.terminal.title).toBe("July ledger");
  await rejected(page, "/rename", "Usage: /rename-title <name>");
  const added = await run("/add-dir ../shared notes", "/workspace", "Added ");
  await expect(added.getByRole("button", { name: "Remove " + folder, exact: true })).toHaveCount(1);
  await done(added);
  await done(await run("/approvals", "/permissions", "Mode: ask"));
  await done(await run("/approvals accept edits", "/permissions", "Mode set to accept edits."));
  await expect(chat(page).getByRole("button", { name: /^Mode:/ })).toHaveAccessibleName(/^Mode: accept edits$/i);
  await done(await run("/cost", "/usage", "Session · 110 tokens"));
  await done(await run("/ps", "/tasks", "No background tasks yet"));
  await submit(page, "/diff ");
  await expect(dialog(page, "/git")).toContainText("untracked.txt");
  await page.keyboard.press("Escape");
  await expect(dialog(page, "/git")).toHaveCount(0);

  const { terminal } = server;
  terminal.prompt("/rename August ledger");
  await expect.poll(terminal.title).toBe("August ledger");
  terminal.prompt("/add-dir ../shared notes");
  await expect.poll(terminal.screen).toContain("shared notes is already added");
  terminal.prompt("/ps");
  await expect.poll(terminal.screen).toContain("No background tasks yet");
  terminal.prompt("/approvals ask");
  await expect.poll(terminal.screen).toContain("mode set to ask");
  terminal.prompt("/cost");
  await expect.poll(terminal.screen).toContain("Skill Profiles");
  terminal.key("Esc");
  terminal.prompt("/diff");
  await expect.poll(terminal.screen).toContain("untracked.txt");
  expect(server.history()).toEqual(before);
  expect(model.requests).toHaveLength(1);
});

test("CMD-68 CMD-82 CMD-83: /pwd, /release-notes and /stats answer during a turn", async ({ shared }) => {
  const { cwd, model } = shared;
  const { page, server } = await openSource(shared);
  const version = execFileSync(join(shared.home, "bin", process.platform === "win32" ? "agent.exe" : "agent"), [
    "--version",
  ])
    .toString()
    .match(/\d+\.\d+\.\d+/)![0];
  const release = model.pause({ text: "Still counting." });
  try {
    await submit(page, "Count the trees.");
    await expect(replies(page).last()).toContainText("Still counting.");
    const place = await command(page, "/pwd");
    await expect(place.locator("pre")).toHaveText(cwd);
    await done(place);
    const notes = await command(page, "/release-notes");
    await expect(notes.locator("pre")).toContainText("agent " + version);
    await expect(notes.getByRole("link").first()).toHaveAttribute(
      "href",
      new RegExp("^https://github\\.com/.+/releases/tag/v" + version.replaceAll(".", "\\.") + "$"),
    );
    await capture(page, "release-notes");
    await done(notes);
    server.terminal.prompt("/release-notes");
    await expect.poll(server.terminal.screen).toContain("/releases/tag/v" + version);
    server.terminal.prompt("/stats");
    await expect.poll(server.terminal.screen).toContain("Skill Profiles");
    server.terminal.key("Esc");
  } finally {
    release();
  }
  await expect.poll(() => server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(2);
  await submit(page, "/stats ");
  const usage = page.getByRole("region", { name: "Usage", exact: true });
  // Other agents' histories stay closed. The page counts this CLI's own journal.
  await usage.getByRole("button", { name: "Don't allow", exact: true }).click();
  await usage.getByRole("group", { name: "Show" }).getByRole("button", { name: "Tokens", exact: true }).click();
  await expect(usage).toContainText(/1 session · \d+ requests/);
  await expect(usage.getByLabel(/^Tokens \d+$/)).toHaveText(/^[1-9]\d*$/);
  await expect(usage.getByRole("figure", { name: /^Tokens per (hour|day)$/ })).toBeVisible();
  await capture(page, "stats");
  await usage.getByRole("button", { name: "Back to the session" }).click();
  await expect(replies(page).last()).toContainText("Still counting.");
  expect(model.requests).toHaveLength(2);
});

test("CMD-67: /cd waits for the turn, moves the session outside its repository and keeps the conversation", async ({
  shared,
}) => {
  const { home, cwd, model } = shared;
  const { page, id, server } = await openSource(shared);
  const folder = join(home, "other place");
  mkdirSync(folder);
  writeFileSync(join(cwd, "a-file"), "");
  await rejected(page, "/cd", "Usage: /cd <path>");
  await rejected(page, "/cd missing", "Cannot open missing");
  await rejected(page, "/cd a-file", "is not a directory.");
  const place = () => readIndex(home).findLast((row) => row.id === id)?.cwd;
  const release = model.pause({ text: "Reading the old folder." });
  try {
    await submit(page, "Read this folder.");
    await expect(replies(page).last()).toContainText("Reading the old folder.");
    await submit(page, "/cd ../other place ");
    await expect(chat(page).getByRole("list", { name: "Queued messages" })).toContainText("/cd ../other place");
    expect(place()).toBe(cwd);
  } finally {
    release();
  }
  const moved = dialog(page, "/cd");
  await expect(moved).toContainText("Session moved to " + folder);
  await done(moved);
  await expect.poll(place).toBe(folder);
  await expect(chat(page)).toHaveAttribute("data-thread", id);
  await expect(prompts(page)).toHaveText([/Keep the original conversation\./, /Read this folder\./]);
  const here = await command(page, "/pwd");
  await expect(here.locator("pre")).toHaveText(folder);
  await done(here);
  const already = await command(page, "/cd .");
  await expect(already).toContainText("This session already works in that directory.");
  await done(already);
  model.replies.push({ text: "Moved with everything." });
  await submit(page, "Go on here.");
  await expect(replies(page).last()).toContainText("Moved with everything.");
  const sent = JSON.stringify(model.requests.at(-1)!.messages);
  expect(sent).toContain(original);
  expect(sent).toContain("Session moved from ");
  server.terminal.prompt("/cd " + cwd);
  await expect.poll(place).toBe(cwd);
  expect(model.requests).toHaveLength(3);
});

test("CMD-70 CMD-71: /auto-review allows a denied call once by number or for the session, and /permissions takes it back", async ({
  shared,
}) => {
  const { home, cwd, model } = shared;
  const settings = join(home, ".agents", "settings.json");
  writeFileSync(settings, JSON.stringify({ ...JSON.parse(readFileSync(settings, "utf8")), permission_mode: "auto" }));
  const { page, server } = await openSource(shared);
  const none = await command(page, "/auto-review");
  await expect(none).toContainText("The auto-mode reviewer has denied no calls in this session.");
  await done(none);
  const write = (file: string) => ({
    tool: { id: "write-" + file + model.requests.length, name: "Bash", input: { command: `echo line >> ${file}.txt` } },
  });
  const lines = (file: string) =>
    existsSync(join(cwd, file + ".txt"))
      ? readFileSync(join(cwd, file + ".txt"), "utf8")
          .trim()
          .split(/\r?\n/).length
      : 0;
  const turns = (count: number) =>
    expect.poll(() => server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(count);
  model.reviewReplies.push({ text: "DENY Not asked for" }, { text: "DENY Not asked for either" });
  model.replies.push(write("pears"), write("plums"), { text: "Both were denied." });
  await submit(page, "Look around.");
  await turns(2);
  expect([lines("pears"), lines("plums")]).toEqual([0, 0]);
  await rejected(page, "/auto-review 3", "Usage: /auto-review <1-2> [once|session]");

  // The newest denial is number 1. Allowed once, the same call is reviewed again after its use.
  model.replies.push(write("plums"), { text: "Plums written." });
  await submit(page, "/auto-review 1 ");
  await turns(3);
  expect([lines("pears"), lines("plums")]).toEqual([0, 1]);
  model.reviewReplies.push({ text: "DENY Only once" });
  model.replies.push(write("plums"), { text: "Denied again." });
  await submit(page, "Once more.");
  await turns(4);
  expect(lines("plums")).toBe(1);

  const list = await command(page, "/auto-review");
  await expect(list).toContainText("Denied by the auto-mode reviewer: 2");
  await capture(page, "auto-review");
  model.replies.push(write("pears"), write("pears"), { text: "Pears written twice." });
  await list.getByRole("button", { name: /^Allow for this session · Command: .*pears/ }).click();
  await expect(list).toHaveCount(0);
  await turns(5);
  expect(lines("pears")).toBe(2);
  // The request to retry never repeats the text the model wrote.
  await expect(prompts(page).last()).not.toContainText("pears.txt");

  const modes = await command(page, "/permissions");
  await modes.getByRole("button", { name: /^Remove session approval · .*pears/ }).click();
  await expect(modes).toContainText("Approval removed.");
  await done(modes);
  model.reviewReplies.push({ text: "DENY Taken back" });
  model.replies.push(write("pears"), { text: "Pears denied." });
  await submit(page, "And again.");
  await turns(6);
  expect(lines("pears")).toBe(2);

  const { terminal } = server;
  const key = (char: string, mods = 0) =>
    terminal.send({ input: { type: "key", mods, state: 0, kind: "press", char } });
  terminal.prompt("/auto-review");
  await expect.poll(terminal.screen).toContain("Allow one with /auto-review <n> (once)");
  // Ctrl+X Y: the newest denial, for the session.
  model.replies.push(write("pears"), { text: "Pears again." });
  key("x", 2);
  key("y");
  await turns(7);
  expect(lines("pears")).toBe(3);

  // The terminal's panel: Tab to Deny, add a rule, delete it, then remove the approval on the last card.
  const denied = () => JSON.parse(readFileSync(settings, "utf8")).permissions?.deny ?? [];
  terminal.prompt("/permissions");
  await expect.poll(terminal.screen).toContain("enter use this mode");
  for (let card = 0; card < 3; card++) terminal.key("Tab");
  key("a");
  terminal.prompt("Edit(secrets/**)");
  await expect.poll(denied).toEqual(["Edit(secrets/**)"]);
  key("d");
  await expect.poll(denied).toEqual([]);
  terminal.key("Right");
  await expect.poll(terminal.screen).toContain("d remove");
  key("d");
  await expect.poll(terminal.screen).toContain('No "don\'t ask again" grants in this session.');
  terminal.key("Esc");
});

test("CMD-64: /rewind waits for the turn, then restores only the files or replaces the tail with a summary", async ({
  shared,
}) => {
  const { home, cwd, model } = shared;
  const settings = join(home, ".agents", "settings.json");
  writeFileSync(
    settings,
    JSON.stringify({ ...JSON.parse(readFileSync(settings, "utf8")), permission_mode: "full access" }),
  );
  writeFileSync(join(cwd, "edited.txt"), "before\n");
  const { page, server } = await openSource(shared);
  const script = "echo made > made.txt && echo agent >> edited.txt";
  model.replies.push({ tool: { id: "files", name: "Bash", input: { command: script } } }, { text: "Files written." });
  await submit(page, "Write both files.");
  await expect(replies(page).last()).toContainText("Files written.");
  writeFileSync(join(cwd, "edited.txt"), "mine\n");

  const list = page.getByRole("listbox", { name: "Prompts" });
  const release = model.pause({ text: "A long answer." });
  try {
    await submit(page, "Explain the files.");
    await expect(replies(page).last()).toContainText("A long answer.");
    await submit(page, "/rewind ");
    await expect(chat(page).getByRole("list", { name: "Queued messages" })).toContainText("/rewind");
    await expect(list).toHaveCount(0);
  } finally {
    release();
  }
  await expect(list).toBeFocused();
  await expect(list.getByRole("option")).toHaveText([/Explain the files/, /Write both files/, /Keep the original/]);
  await list.getByRole("option", { name: "Write both files." }).click();
  const confirm = page.getByRole("dialog", { name: "Rewind session", exact: true });
  await capture(page, "rewind-scope");
  await confirm.getByRole("button", { name: "Revert only files" }).click();
  await expect(confirm).toHaveCount(0);
  await expect(chat(page)).toContainText("Kept the conversation and restored made.txt.");
  await expect(chat(page)).toContainText("Kept edited.txt: changed after the agent wrote them.");
  expect(existsSync(join(cwd, "made.txt"))).toBe(false);
  expect(readFileSync(join(cwd, "edited.txt"), "utf8")).toBe("mine\n");
  await expect(prompts(page)).toHaveCount(3);
  await expect(input(page)).toHaveValue("");

  const stop = chat(page).getByRole("button", { name: "Stop", exact: true });
  const hold = model.pause({ text: "Explaining." });
  try {
    await submit(page, "Explain again.");
    await expect(replies(page).last()).toContainText("Explaining.");
    expect(JSON.stringify(model.requests.at(-1)!.messages)).toContain("The user put these files back");
    await stop.click();
    await expect(stop).toHaveCount(0);
  } finally {
    hold();
  }
  // The Stop above must not end the summary asked for next; Cancel does, and the conversation stays.
  const before = server.history();
  let finish!: () => void;
  model.summaryReplies.push({ text: "Never used.", wait: new Promise<void>((ready) => (finish = ready)) });
  try {
    await submit(page, "/rewind ");
    await list.getByRole("option", { name: "Write both files." }).click();
    await confirm.getByRole("button", { name: "Summarize from here" }).click();
    await expect(confirm.getByRole("status")).toHaveText("Summarizing…");
    await expect.poll(() => model.summaryRequests.length).toBe(1);
    await capture(page, "rewind-summarizing");
    await confirm.getByRole("button", { name: "Cancel" }).click();
    await expect(confirm.getByRole("alert")).toContainText("Operation aborted");
  } finally {
    finish();
  }
  expect(server.history()).toEqual(before);

  model.summaryReplies.push({ text: "Two files were written and one was put back." });
  await confirm.getByRole("button", { name: "Summarize from here" }).click();
  await expect(confirm).toHaveCount(0);
  await expect(prompts(page)).toHaveText([/Keep the original conversation\./]);
  await expect(input(page)).toHaveValue("");
  const asked = JSON.stringify(model.summaryRequests[1]!.messages);
  expect(asked).toContain("Write both files.");
  expect(asked).not.toContain(original);
  const { terminal } = server;
  terminal.prompt("/rewind");
  await expect.poll(terminal.screen).toContain("pick this prompt");
  terminal.key("Enter");
  for (const option of [
    "Restore code and conversation",
    "Restore conversation, keep the files",
    "Restore code, keep the conversation",
    "Summarize from here",
  ])
    await expect.poll(terminal.screen).toContain(option);
  terminal.key("Esc");
  terminal.key("Esc");
  if (process.platform !== "win32") {
    // A new process of the session reads the summary from its file.
    const attached = await server.managed();
    await submit(page, "/reload ");
    await dialog(page, "/reload").getByRole("button", { name: "Restart this session", exact: true }).click();
    await expect.poll(() => attached.lines.some((line) => line.reloading)).toBe(true);
    await expect(dialog(page, "/reload")).toHaveCount(0);
  }
  model.replies.push({ text: "Going on from the summary." });
  await submit(page, "Go on.");
  await expect(replies(page).last()).toContainText("Going on from the summary.");
  const sent = JSON.stringify(model.requests.at(-1)!.messages);
  for (const text of [original, "Two files were written and one was put back."]) expect(sent).toContain(text);
  expect(sent).not.toContain("Write both files.");
  expect(readFileSync(join(cwd, "edited.txt"), "utf8")).toBe("mine\n");
  await expect(prompts(page)).toHaveCount(2);
});

test("/init waits for the turn, writes AGENTS.md after approval, and init.md replaces its prompt", async ({
  shared,
}) => {
  const { page } = await openSource(shared, { trustProject: true });
  const { home, cwd, model } = shared;
  const file = join(cwd, "AGENTS.md");
  const last = () => JSON.stringify(model.requests.at(-1)!.messages.findLast((message) => message.role === "user"));
  const release = model.pause({ text: "Still answering." });
  model.replies.push(
    { tool: { id: "agents-md", name: "Write", input: { file_path: "AGENTS.md", content: "# Orchard\n" } } },
    { text: "Wrote AGENTS.md." },
  );
  try {
    await submit(page, "Take your time.");
    await expect(replies(page).last()).toContainText("Still answering.");
    await submit(page, "/init the orchard ");
    await expect(chat(page).getByRole("list", { name: "Queued messages" })).toContainText("/init the orchard");
    expect(model.requests).toHaveLength(2);
  } finally {
    release();
  }
  const allow = chat(page).getByRole("button", { name: "Allow once", exact: true });
  await expect(allow).toBeVisible();
  expect(last()).toContain("AGENTS.md");
  expect(last()).toContain("the orchard");
  expect(existsSync(file)).toBe(false);
  await allow.click();
  await expect(replies(page).last()).toContainText("Wrote AGENTS.md.");
  expect(readFileSync(file, "utf8")).toBe("# Orchard\n");

  mkdirSync(join(home, ".agents", "prompts"), { recursive: true });
  writeFileSync(join(home, ".agents", "prompts", "init.md"), "Describe only $ARGUMENTS in AGENTS.md.");
  await done(await command(page, "/reload-skills"));
  model.replies.push({ text: "Followed the custom prompt." });
  await submit(page, "/init pears ");
  await expect(replies(page).last()).toContainText("Followed the custom prompt.");
  expect(last()).toContain("Describe only pears in AGENTS.md.");
});

test("/status, /hooks and /sandbox answer during a turn, and the sandbox holds a command in the project", async ({
  shared,
}) => {
  const { home, cwd, model } = shared;
  const path = join(home, ".agents", "settings.json");
  const settings = () => JSON.parse(readFileSync(path, "utf8"));
  // A hook writes where it was told the project is: the session itself works in a subfolder.
  const seen = join(home, "hook.txt");
  const hook = { type: "command", command: `printf '%s' "$AGENT_PROJECT_DIR" > "${seen.replaceAll("\\", "/")}"` };
  writeFileSync(
    path,
    JSON.stringify({
      ...settings(),
      hooks: { UserPromptSubmit: [{ hooks: [hook] }], PreToolUse: [{ matcher: "Edit", hooks: [hook] }] },
      before_tool: [{ match: "WebFetch", command: "./check-address.sh" }],
    }),
  );
  mkdirSync(join(cwd, ".git"), { recursive: true });
  mkdirSync(join(cwd, "packages"));
  model.replies.push({ text: "Original answer." });
  shared.startCLI({ directory: join(cwd, "packages") });
  const server = await shared.attach();
  const app = await shared.open();
  const { page } = app;
  await openExisting(page, server.session, "Running");
  await submit(page, original);
  await expect(replies(page)).toHaveText([/Original answer\./]);
  if (process.platform !== "win32") expect(readFileSync(seen, "utf8")).toBe(realpathSync(cwd));
  const release = model.pause({ text: "Still answering." });
  let backed = false;
  try {
    await submit(page, "Take your time.");
    await expect(replies(page).last()).toContainText("Still answering.");
    const status = await command(page, "/status");
    for (const row of ["Version", server.session, "Model", "Permissions", "MCP servers", "Context"])
      await expect(status.locator("pre")).toContainText(row);
    await capture(page, "status");
    await done(status);
    const hooks = await command(page, "/hooks");
    await expect(hooks.locator("pre")).toContainText("- UserPromptSubmit [*] (settings): printf");
    await expect(hooks.locator("pre")).toContainText("- PreToolUse [Edit] (settings)");
    await expect(hooks.locator("pre")).toContainText("- before_tool [WebFetch]: ./check-address.sh");
    await done(hooks);
    const sandbox = await command(page, "/sandbox");
    await expect(sandbox.locator("pre")).toContainText("mode: off");
    backed = /backend: (macOS|Linux)/.test(await sandbox.locator("pre").innerText());
    await sandbox.getByRole("button", { name: "Set to workspace-write" }).click();
    await expect(sandbox.locator("pre")).toContainText("mode: workspace-write");
    await expect(sandbox.locator("pre")).toContainText("network: blocked");
    await done(sandbox);
    expect(settings().sandbox).toMatchObject({ mode: "workspace-write", network: false });
  } finally {
    release();
  }
  await expect(chat(page).getByRole("button", { name: "Stop", exact: true })).toHaveCount(0);

  const outside = join(home, "outside.txt");
  const run = async (id: string, script: string) => {
    model.replies.push({ tool: { id, name: "Bash", input: { command: script } } }, { text: "Ran " + id + "." });
    await submit(page, "Run " + id + ".");
    const allow = chat(page).getByRole("button", { name: "Allow once", exact: true });
    await expect(allow.or(replies(page).filter({ hasText: "Ran " + id + "." }))).toBeVisible();
    if (await allow.isVisible()) await allow.click();
    await expect(replies(page).last()).toContainText("Ran " + id + ".");
    return JSON.stringify(model.requests.at(-1)!.messages.at(-1));
  };
  // Without a sandbox on this system, always so on Windows, the command is refused and not run in the open.
  const result = await run("inside", `echo in > inside.txt; echo out > '${outside}'`);
  expect(existsSync(join(cwd, "packages", "inside.txt"))).toBe(backed);
  // The sandbox leaves /tmp writable, and a home of these tests may be there.
  expect(existsSync(outside)).toBe(backed && /^(\/private)?\/tmp\//.test(home));
  if (!backed) expect(result).toContain("OS sandboxing is unavailable");
  if (process.platform === "darwin") expect(backed).toBe(true);
  await rejected(page, "/sandbox everything", "Unknown sandbox mode");
  await done(await command(page, "/sandbox read-only"));
  await run("readonly", "echo again > second.txt");
  expect(existsSync(join(cwd, "packages", "second.txt"))).toBe(false);
  await done(await command(page, "/sandbox off"));
  await run("free", `echo out > '${outside.replaceAll("\\", "/")}'`);
  expect(existsSync(outside)).toBe(true);
});

test("/vim edits the composer with the CLI's keys, survives a restart and leaves Escape to a running turn", async ({
  shared,
}) => {
  const { app, page } = await openSource(shared);
  const { home, model } = shared;
  const mode = (on: Page) => chat(on).getByRole("status", { name: "Vim mode" });
  const saved = () => JSON.parse(readFileSync(join(home, ".agents", "settings.json"), "utf8")).editor_mode;
  await expect(mode(page)).toHaveCount(0);
  const on = await command(page, "/vim");
  await expect(on.locator("pre")).toContainText("Vim mode on");
  await done(on);
  expect(saved()).toBe("vim");
  await expect(mode(page)).toHaveText("-- INSERT --");
  const field = input(page);
  await field.click();
  await page.keyboard.type("alpha beta gamma");
  await page.keyboard.press("Escape");
  await expect(mode(page)).toHaveText("-- NORMAL --");
  await capture(page, "vim");
  await page.keyboard.type("0dw");
  await expect(field).toHaveValue(" beta gamma");
  await page.keyboard.type("u");
  await expect(field).toHaveValue("alpha beta gamma");
  await page.keyboard.type("ddp");
  await expect(field).toHaveValue("alpha beta gamma");
  await page.keyboard.type("0ea,");
  await expect(mode(page)).toHaveText("-- INSERT --");
  await page.keyboard.type(" then");
  await expect(field).toHaveValue("alpha, then beta gamma");
  await page.keyboard.press("Escape");
  model.replies.push({ text: "Read it." });
  await page.keyboard.press("Enter");
  await expect(replies(page).last()).toContainText("Read it.");
  await expect(prompts(page).last()).toContainText("alpha, then beta gamma");
  await expect(mode(page)).toHaveText("-- INSERT --");

  // The first Escape is Vim's, the second stops the turn.
  const release = model.pause({ text: "Still answering." });
  try {
    await submit(page, "Take your time.");
    await expect(replies(page).last()).toContainText("Still answering.");
    const stop = chat(page).getByRole("button", { name: "Stop", exact: true });
    await field.press("Escape");
    await expect(mode(page)).toHaveText("-- NORMAL --");
    await expect(stop).toBeVisible();
    await field.press("Escape");
    await expect(stop).toHaveCount(0);
  } finally {
    release();
  }

  await app.quit();
  const next = await shared.open();
  await expect(mode(next.page)).toHaveText("-- INSERT --");
  const off = await command(next.page, "/vim");
  await expect(off.locator("pre")).toContainText("Vim mode off");
  await done(off);
  await expect(mode(next.page)).toHaveCount(0);
  expect(saved()).toBe("normal");
});

test("/agents creates and edits a subagent the next turn can start, and skips an untrusted project's", async ({
  shared,
}) => {
  const { cwd, home, model } = shared;
  mkdirSync(join(cwd, ".claude", "agents"), { recursive: true });
  const project = join(cwd, ".claude", "agents", "tester.md");
  writeFileSync(project, "---\nname: tester\ndescription: Runs the tests\n---\nTest.\n");
  const { page } = await openSource(shared);
  const list = await command(page, "/agents");
  await expect(list.locator("pre")).toContainText("tester (claude-project) [skipped: untrusted project]");
  await expect(list.getByRole("button", { name: /^Edit / })).toHaveCount(0);
  await list.getByRole("button", { name: "Create a subagent" }).click();
  await expect(input(page)).toHaveValue("/agents new ");
  const file = join(home, ".agents", "agents", "reviewer.md");
  await expect(list).toHaveCount(0);
  await submit(page, "/agents new reviewer ");
  const editor = dialog(page, "Edit subagent");
  const field = editor.getByRole("textbox", { name: "Document" });
  // The file is there once its editor is.
  await expect(field).toBeVisible();
  await expect(field).toHaveValue(readFileSync(file, "utf8"));
  const text = "---\nname: reviewer\ndescription: Reads pear diffs\ntools: Read\n---\nReview the pears.\n";
  await field.fill(text);
  await capture(page, "agents");
  await editor.getByRole("button", { name: "Save", exact: true }).click();
  await expect(editor.getByRole("status")).toHaveText("Saved the subagent.");
  expect(readFileSync(file, "utf8")).toBe(text);
  await editor.getByRole("button", { name: "Done" }).click();

  model.scriptChild("Look at the pears.", { text: "The pears are fine." });
  model.replies.push(
    {
      tool: {
        id: "child",
        name: "Agent",
        input: { prompt: "Look at the pears.", description: "Look at the pears", subagent_type: "reviewer" },
      },
    },
    { text: "Reviewed." },
  );
  await submit(page, "Ask the reviewer.");
  await chat(page).getByRole("button", { name: "Allow once", exact: true }).click();
  await expect(replies(page).last()).toContainText("Reviewed.");
  expect(
    JSON.stringify(model.requests.map((request) => request.messages.at(-1))),
    "the subagent runs with the text saved in the window",
  ).toContain("Review the pears.");

  const trust = await command(page, "/agents");
  await trust.getByRole("button", { name: "Review project trust" }).click();
  await dialog(page, "/trust").getByRole("button", { name: "Trust project" }).click();
  await done(dialog(page, "/trust"));
  const all = await command(page, "/agents");
  await all.getByRole("button", { name: "Edit tester · claude-project" }).click();
  await expect(field).toHaveValue(readFileSync(project, "utf8"));
  writeFileSync(project, "Changed elsewhere.");
  await field.fill("Mine.");
  await editor.getByRole("button", { name: "Save", exact: true }).click();
  await expect(editor.getByRole("alert")).toContainText("File changed on disk.");
  expect(readFileSync(project, "utf8")).toBe("Changed elsewhere.");
});
