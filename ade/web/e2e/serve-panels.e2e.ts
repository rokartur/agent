import { byAttention, unfold } from "./sidebar-helpers";
import type { Page } from "@playwright/test";
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { backToThread, invoke, readIndex, workspaceViewport } from "./app";
import { expect, test, transcriptOf, type Shared } from "./serve-fixture";
import {
  capture,
  chat,
  checkPrivatePanel,
  dialog,
  input,
  openSource,
  original,
  prompts,
  replies,
  submit,
} from "./serve-command-fixture";

test("/history restores the selected private prompt to the saved draft across restart", async ({ shared }) => {
  const prior = "Release checklist 1395\nFor tomorrow's meeting.";
  writeFileSync(
    join(shared.home, ".agents", "history.jsonl"),
    JSON.stringify({ prompt: prior, cwd: shared.cwd, session: "prior" }) + "\n",
  );
  const { app, page, id, server } = await openSource(shared);
  const initial = server.history();
  await submit(page, "/history ");
  const panel = dialog(page, "/history");
  await panel.getByRole("button", { name: prior.replace("\n", " ") }).click();
  await expect(panel).toHaveCount(0);
  await expect(input(page)).toHaveValue(prior);
  await expect.poll(() => readIndex(shared.home).findLast((record) => record.id === id)?.draft).toBe(prior);
  await app.quit();
  const next = await shared.open();
  await expect(chat(next.page)).toHaveAttribute("data-thread", id);
  await expect(input(next.page)).toHaveValue(prior);
  await expect(prompts(next.page)).toHaveText([/Keep the original conversation\./]);
  expect(server.history()).toEqual(initial);
  expect(shared.model.requests).toHaveLength(1);
  expect(shared.model.received("Release checklist 1395")).toBe(false);
  expect(JSON.stringify((await transcriptOf(next.page, id)).records)).not.toContain("Release checklist 1395");
});

for (const [name, width] of [
  ["/clone", 1100],
  ["/clone", 720],
  ["/branch", 1100],
] as const)
  test(`${name} opens a different session and Go back returns to the untouched source (${width}px)`, async ({
    shared,
  }) => {
    const { home, model } = shared;
    const { page, id, server } = await openSource(shared);
    await workspaceViewport(page, width);
    model.replies.push({ text: "Clone answer." }, { text: "Source answer." });
    const before = server.history();
    const savedSessions = () =>
      readdirSync(join(home, ".agents", "sessions"))
        .filter((file) => file.endsWith(".jsonl"))
        .sort();
    expect(savedSessions()).toEqual([server.session + ".jsonl"]);
    const panel = dialog(page, "/clone");
    const confirm = panel.getByRole("button", { name: "Clone conversation" });
    await submit(page, name + " ");
    await expect(confirm).toBeVisible();
    await panel.getByRole("button", { name: "Done" }).click();
    await expect(panel).toHaveCount(0);
    await expect(chat(page)).toHaveAttribute("data-thread", id);
    expect(server.history()).toEqual(before);
    expect(savedSessions()).toEqual([server.session + ".jsonl"]);
    await submit(page, name + " ");
    await confirm.click();
    await expect(panel).toHaveCount(0);
    await expect(chat(page)).not.toHaveAttribute("data-thread", id);
    await expect(chat(page)).toHaveAttribute("data-thread", /.+/);
    const copyId = (await chat(page).getAttribute("data-thread"))!;
    const copy = await shared.attach(server.pid);
    expect(copy.session).not.toBe(server.session);
    expect(savedSessions()).toEqual([server.session + ".jsonl", copy.session + ".jsonl"].sort());
    await expect
      .poll(() => readIndex(home).findLast((record) => record.id === copyId)?.agent_session)
      .toBe(copy.session);
    await expect(prompts(page)).toHaveText([/Keep the original conversation\./]);
    await expect(replies(page)).toHaveText([/Original answer\./]);
    expect(model.requests).toHaveLength(1);
    await submit(page, "Only the clone.");
    await expect(replies(page)).toHaveText([/Original answer\./, /Clone answer\./]);
    await expect.poll(copy.terminal.screen).toContain("Only the clone.");
    expect(server.history()).toEqual(before);
    const savedCopy = copy.history();
    expect(JSON.stringify(savedCopy)).toContain("Only the clone.");
    expect(JSON.stringify(model.requests[1]!.messages)).toContain(original);
    await backToThread(page);
    await expect(chat(page)).toHaveAttribute("data-thread", id);
    if (width === 720) await expect(input(page)).toBeFocused();
    await expect(prompts(page)).toHaveText([/Keep the original conversation\./]);
    await expect(replies(page)).toHaveText([/Original answer\./]);
    await submit(page, "Only the source.");
    await expect(replies(page)).toHaveText([/Original answer\./, /Source answer\./]);
    await expect.poll(server.terminal.screen).toContain("Only the source.");
    expect(copy.history()).toEqual(savedCopy);
    expect(JSON.stringify(server.history())).not.toContain("Only the clone.");
    expect(model.requests).toHaveLength(3);
    const context = JSON.stringify(model.requests[2]!.messages);
    expect(context).toContain(original);
    expect(context).not.toContain("Only the clone.");
    expect(context).not.toContain("Clone answer.");
    if (name === "/clone") return;
    const release = model.pause({ text: "Still answering." });
    try {
      await submit(page, "Take your time.");
      await expect(replies(page).last()).toContainText("Still answering.");
      await submit(page, name + " ");
      await expect(chat(page).getByRole("list", { name: "Queued messages" })).toContainText("/clone");
      await expect(panel).toHaveCount(0);
    } finally {
      release();
    }
    await expect(confirm).toBeVisible();
    await panel.getByRole("button", { name: "Done" }).click();
  });

test("/reload reattaches to the same session, on Unix with its PID, after a local restart with a new generation", async ({
  shared,
}) => {
  const windows = process.platform === "win32";
  const { page, id, server } = await openSource(shared, { trustProject: true });
  const { pid, session, managed } = server;
  const before = await managed();
  const generation = before.lines[0]!.generation;
  expect(generation).toEqual(expect.any(Number));
  const socket = join(shared.home, ".agents", "serve", pid + ".sock");
  // Windows has no exec: a restart takes this socket away and the new server listens under a PID of its own.
  const changedAt = () =>
    windows ? shared.serving(pid) : statSync(socket, { bigint: true, throwIfNoEntry: false })?.ctimeNs;
  const first = changedAt();
  const root = join(shared.home, ".agents");
  const skill = join(root, "skills", "harvest");
  mkdirSync(skill, { recursive: true });
  writeFileSync(join(skill, "SKILL.md"), "---\nname: harvest\ndescription: Inspect harvest.\n---\nReview harvest.\n");
  const plugin = join(root, "plugins", "receipts");
  mkdirSync(plugin, { recursive: true });
  copyFileSync("e2e/fixtures/serve-panel.cjs", join(plugin, "panel.cjs"));
  writeFileSync(
    join(plugin, "plugin.json"),
    JSON.stringify({
      version: "1.0.0",
      command: [process.execPath, "panel.cjs"],
      commands: [{ name: "pick", description: "Choose an entry" }],
    }),
  );
  for (const name of ["AGENTS.md", "CLAUDE.md"]) writeFileSync(join(shared.cwd, name), "Instruction 7921 from " + name);
  const settings = join(root, "settings.json");
  writeFileSync(settings, JSON.stringify({ ...JSON.parse(readFileSync(settings, "utf8")), disabled_mcp: ["orchard"] }));
  writeFileSync(join(root, "mcp.json"), JSON.stringify({ mcpServers: { orchard: { command: "fixture-orchard" } } }));
  await input(page).fill("An unsent note.");
  await page.keyboard.press("ControlOrMeta+k");
  const palette = page.getByRole("dialog", { name: "Command palette" });
  await palette.getByPlaceholder("Search commands, projects, and threads...").fill("Restart agent session");
  await palette.getByRole("option", { name: "Restart agent session" }).click();
  const panel = dialog(page, "/reload");
  // Release builds offer to install an update. Never click through that confirmation in a test.
  await expect(panel.locator("pre")).toHaveText(
    `Restart session ${session} in ${shared.cwd}? Every client will reconnect. Private panels and side chats will close.`,
  );
  await page.keyboard.press("Escape");
  await expect(panel).toHaveCount(0);
  await expect(input(page)).toHaveValue("An unsent note.");
  expect(changedAt()).toBe(first);
  await submit(page, "/reload ");
  await panel.getByRole("button", { name: "Restart this session", exact: true }).click();
  await expect(panel).toHaveCount(0);
  await expect.poll(() => before.lines.filter((line) => line.reloading)).toHaveLength(1);
  await expect
    .poll(() => {
      const now = changedAt();
      return now !== undefined && now !== first;
    })
    .toBe(true);
  const restarted = windows ? await shared.attach(pid) : server;
  const replay = await restarted.managed({ server: restarted.pid, seq: 0, generation });
  const current = replay.lines[0]!.generation;
  expect(current).toEqual(expect.any(Number));
  expect(current).not.toBe(generation);
  expect(replay.lines.find((line) => line.session)).toMatchObject({ session, replay: true });
  const resumed = await restarted.managed({ server: restarted.pid, seq: 0, generation: current });
  expect(resumed.lines.find((line) => line.session)).toMatchObject({ session, replay: false });
  await expect(chat(page)).toHaveAttribute("data-thread", id);
  await expect(chat(page).getByRole("button", { name: "Reconnect", exact: true })).toHaveCount(0);
  await expect(prompts(page)).toHaveText([/Keep the original conversation\./]);
  await expect(replies(page)).toHaveText([/Original answer\./]);
  expect(shared.model.requests).toHaveLength(1);
  shared.model.replies.push({ text: "After restart." });
  await submit(page, "Still attached?");
  await expect(replies(page)).toHaveText([/Original answer\./, /After restart\./]);
  await expect(prompts(page)).toHaveText([/Keep the original conversation\./, /Still attached\?/]);
  expect(shared.model.requests).toHaveLength(2);
  expect(JSON.stringify(shared.model.requests[1]!.messages)).toContain(original);
  expect(server.history().filter((message) => JSON.stringify(message.content).includes(original))).toHaveLength(1);
  const offered = () =>
    replay.lines
      .findLast((event) => event.update?.sessionUpdate === "available_commands_update")
      ?.update?.availableCommands?.map((row) => row.name);
  await expect.poll(offered).toEqual(expect.arrayContaining(["pick", "skill:harvest"]));
  for (const name of ["AGENTS.md", "CLAUDE.md"])
    expect(shared.model.received("Instruction 7921 from " + name)).toBe(true);
  await submit(page, "/mcp ");
  await expect(dialog(page, "/mcp")).toContainText("orchard · disabled · fixture-orchard");
});

test("a local plugin panel keeps private rows out of chat and dispatches a selection once", async ({ shared }) => {
  const plugin = join(shared.home, ".agents", "plugins", "receipts");
  mkdirSync(plugin, { recursive: true });
  copyFileSync("e2e/fixtures/serve-panel.cjs", join(plugin, "panel.cjs"));
  writeFileSync(
    join(plugin, "plugin.json"),
    JSON.stringify({
      version: "1.0.0",
      command: [process.execPath, "panel.cjs"],
      commands: [{ name: "pick", description: "Choose an entry" }],
    }),
  );
  const { app, page, id, server } = await openSource(shared);
  const observer = await server.managed();
  const selected = join(plugin, "selections");
  const panel = dialog(page, "Private choices");
  await submit(page, "/pick ");
  await expect(panel).toBeVisible();
  await expect(panel.getByText("Select a receipt")).toBeVisible();
  const row = panel.getByRole("list", { name: "Choices" }).getByRole("button", { name: /Receipt seven/ });
  await expect(row).toContainText("[secret]");
  const markup = await panel.innerHTML();
  expect(markup.includes("internal-row-3764") || markup.includes("ade-demo-placeholder")).toBe(false);
  expect(existsSync(selected)).toBe(false);
  await row.dblclick();
  await expect.poll(() => existsSync(selected) && readFileSync(selected, "utf8")).toBe("selected\n");
  await expect(panel).toHaveCount(0);
  const receipt = dialog(page, "/plugins");
  await expect(receipt).toContainText("Selection sent.");
  await receipt.getByRole("button", { name: "Done" }).click();
  expect(shared.model.requests).toHaveLength(1);
  shared.model.replies.push({ text: "No panel in this reply." });
  await submit(page, "Continue after the choice.");
  await expect(replies(page)).toHaveText([/Original answer\./, /No panel in this reply\./]);
  const history = (await transcriptOf(page, id)).records;
  await app.quit();
  const next = await shared.open();
  await expect(chat(next.page)).toHaveAttribute("data-thread", id);
  await expect(dialog(next.page, "Private choices")).toHaveCount(0);
  const replay = await server.managed();
  await checkPrivatePanel(
    shared,
    next.page,
    server.session,
    ["internal-row-3764", "ade-demo-placeholder", "Receipt seven", "Select a receipt", "Private choices"],
    [history, observer.lines, replay.lines, (await transcriptOf(next.page, id)).records],
  );
  expect(readFileSync(selected, "utf8")).toBe("selected\n");
});

async function openMemory(shared: Shared, { trustProject = true, relayWindow = false } = {}) {
  const source = await openSource(shared, { trustProject, relayWindow });
  const { page, server } = source;
  const folder = join(shared.cwd, ".agents", "memory");
  mkdirSync(folder, { recursive: true });
  const file = join(folder, "MEMORY.md");
  const read = () => readFileSync(file, "utf8");
  const initial = "Meeting notes.\r\n";
  writeFileSync(file, initial);
  const observer = await server.watch(undefined, ["events", "session_controls", "memory_documents"]);
  const panel = dialog(page, "/memory");
  const editor = dialog(page, "Edit memory document");
  const field = editor.getByRole("textbox", { name: "Memory document" });
  const save = editor.getByRole("button", { name: "Save", exact: true });
  /** The folder's row, which long paths before it push out of the list. */
  async function folderRow() {
    const list = panel.getByRole("list", { name: "Choices" });
    const row = panel.getByRole("button", { name: /^Project memory folder/ });
    await list.hover();
    await expect(async () => {
      if (!(await row.count())) await page.mouse.wheel(0, 120);
      expect(await row.count()).toBe(1);
    }).toPass();
    return row;
  }
  async function select() {
    await submit(page, "/memory ");
    await (await folderRow()).press("Enter");
    await panel.getByRole("button", { name: "MEMORY.md", exact: true }).press("Enter");
  }
  async function discard() {
    await page.keyboard.press("Escape");
    await page.getByRole("button", { name: "Discard changes", exact: true }).click();
    await expect(editor).toHaveCount(0);
  }
  async function checkPrivacy(...markers: string[]) {
    const replay = await server.watch(undefined, ["events", "session_controls", "memory_documents"]);
    const records = (await transcriptOf(page, source.id)).records;
    await checkPrivatePanel(shared, page, server.session, markers, [records, observer.lines, replay.lines]);
    expect(shared.model.requests).toHaveLength(1);
    await expect(prompts(page)).toHaveText([/Keep the original conversation\./]);
  }
  return {
    page,
    file,
    read,
    initial,
    panel,
    folderRow,
    editor,
    field,
    save,
    select,
    discard,
    checkPrivacy,
    relay: source.relay,
  };
}

test("PKEY-14: Space and Enter switch memory without sending a prompt", async ({ shared }) => {
  const { page, panel } = await openMemory(shared);
  for (const [label, key, mode] of [
    ["Disable memory", "Space", "off"],
    ["Enable memory", "Enter", "on"],
  ] as const) {
    await submit(page, "/memory ");
    await panel.getByRole("button", { name: label }).press(key);
    await expect(panel).toContainText("Memory mode " + mode);
    await panel.getByRole("button", { name: "Done" }).click();
  }
  expect(shared.model.requests).toHaveLength(1);
});

test("PKEY-29: Control+E and Control+G open a memory document in the editor", async ({ shared }) => {
  const { page, panel, folderRow, editor, field } = await openMemory(shared);
  const document = panel.getByRole("button", { name: "MEMORY.md", exact: true });
  for (const key of ["Control+e", "Control+g"]) {
    await submit(page, "/memory ");
    const folder = await folderRow();
    await folder.press(key);
    await expect(folder).toBeFocused();
    await folder.press("Enter");
    await document.press(key);
    await expect(field).toHaveValue("Meeting notes.\n");
    await expect(field).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(editor).toHaveCount(0);
  }
  expect(shared.model.requests).toHaveLength(1);
});

test("/memory only offers the project's files after /trust is confirmed", async ({ shared }) => {
  const { page, file, read, panel, editor, field, select, checkPrivacy } = await openMemory(shared, {
    trustProject: false,
  });
  const initial = "\uFEFFPrivate journal.\r\n";
  writeFileSync(file, initial);
  const trusted = () =>
    JSON.parse(readFileSync(join(shared.home, ".agents", "settings.json"), "utf8")).trusted_projects ?? [];
  const confirm = dialog(page, "/trust");
  async function review() {
    await submit(page, "/memory ");
    await expect(panel).toContainText("Review project trust before opening memory documents.");
    await expect(panel.getByRole("button", { name: /^Project memory folder/ })).toHaveCount(0);
    await panel.getByRole("button", { name: "Review project trust" }).click();
    await expect(confirm).toContainText(shared.cwd);
    await expect(confirm.getByRole("button", { name: "Trust project" })).toBeVisible();
    expect(trusted()).toEqual([]);
  }
  await review();
  await confirm.getByRole("button", { name: "Done" }).click();
  await expect(confirm).toHaveCount(0);
  expect(read()).toBe(initial);
  await review();
  await confirm.getByRole("button", { name: "Trust project" }).click();
  await expect.poll(trusted).toEqual([shared.cwd]);
  await confirm.getByRole("button", { name: "Done" }).click();
  await select();
  await expect(field).toHaveValue("Private journal.\n");
  await field.fill("Private journal 5824.\n");
  await field.press("Control+s");
  await expect(editor.getByRole("status")).toHaveText("Saved the memory document.");
  await editor.getByRole("button", { name: "Done" }).click();
  expect(read()).toBe("\uFEFFPrivate journal 5824.\r\n");
  await checkPrivacy("Private journal");
});

test("/memory keeps or discards unsaved edits and preserves CRLF when saving", async ({ shared }) => {
  const { page, read, initial, editor, field, save, select, discard, checkPrivacy } = await openMemory(shared);
  await select();
  await expect(field).toHaveValue("Meeting notes.\n");
  await expect(save).toBeDisabled();
  const draft = "Agenda 8320\nZażółć gęślą jaźń.\n";
  await field.fill(draft);
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Keep editing", exact: true }).click();
  await expect(field).toHaveValue(draft);
  expect(read()).toBe(initial);
  await discard();
  expect(read()).toBe(initial);
  await select();
  await expect(field).toHaveValue("Meeting notes.\n");
  await field.fill(draft);
  await save.click();
  await expect(field).toHaveCount(0);
  await expect(editor.getByRole("status")).toHaveText("Saved the memory document.");
  await editor.getByRole("button", { name: "Done" }).click();
  expect(read()).toBe(draft.replaceAll("\n", "\r\n"));
  await select();
  await expect(field).toHaveValue(draft);
  await page.keyboard.press("Escape");
  await expect(editor).toHaveCount(0);
  await checkPrivacy("Agenda 8320", "Meeting notes.");
});

test("/memory protects a newer file and keeps private or rejected edits out of shared history", async ({ shared }) => {
  const { file, read, panel, editor, field, save, select, discard, checkPrivacy } = await openMemory(shared);
  await select();
  const stale = "Do not replace the new copy.";
  await field.fill(stale);
  const changed = "Other editor 9321.\r\n";
  writeFileSync(file, changed);
  await save.click();
  await expect(editor.getByRole("alert")).toContainText("File changed on disk");
  await expect(field).toHaveValue(stale);
  await expect(save).toBeDisabled();
  expect(read()).toBe(changed);
  await discard();
  await select();
  await expect(field).toHaveValue("Other editor 9321.\n");
  const synthetic = "API_KEY=ade-demo-placeholder";
  await field.fill(synthetic);
  await save.click();
  await expect(editor.getByRole("alert")).toContainText("may contain credentials");
  expect((await field.inputValue()) === synthetic).toBe(true);
  expect(read()).toBe(changed);
  await discard();
  writeFileSync(file, synthetic);
  await select();
  await expect(panel).toContainText("Private documents are hidden.");
  await expect(panel).toContainText("[secret]");
  await expect(editor).toHaveCount(0);
  expect((await panel.innerHTML()).includes("ade-demo-placeholder")).toBe(false);
  await panel.getByRole("button", { name: "Done" }).click();
  await checkPrivacy(stale, "Other editor 9321", "ade-demo-placeholder");
});

test("/memory keeps the draft after a reconnect but requires a fresh selection before writing", async ({ shared }) => {
  const { page, initial, read, editor, field, save, select, discard, checkPrivacy, relay } = await openMemory(shared, {
    relayWindow: true,
  });
  if (!relay) throw new Error("Missing session relay");
  await select();
  const draft = "Notes entered before disconnection.";
  await field.fill(draft);
  // The dialog makes the conversation inert. Watch its connection status without moving focus out of the editor.
  const reconnect = chat(page)
    .locator("button")
    .filter({ hasText: /^Reconnect$/ });
  relay.drop();
  await expect.poll(() => relay.greetings).toHaveLength(2);
  await expect(reconnect).toHaveCount(1);
  await expect(field).toHaveValue(draft);
  relay.resume();
  await expect(reconnect).toHaveCount(0);
  await save.click();
  await expect(editor.getByRole("alert")).toContainText("The connection or document changed.");
  await expect(editor.getByRole("alert")).toContainText("reopen the document");
  await expect(field).toHaveValue(draft);
  await expect(save).toBeDisabled();
  expect(read()).toBe(initial);
  await discard();
  await select();
  await expect(field).toHaveValue("Meeting notes.\n");
  const fresh = "Shared after reconnect.";
  await field.fill(fresh);
  await save.click();
  await expect(editor.getByRole("status")).toHaveText("Saved the memory document.");
  await editor.getByRole("button", { name: "Done" }).click();
  expect(read()).toBe(fresh);
  await checkPrivacy(draft, fresh);
});

test("/todos changes only the chosen rows and restores saved edits in a fresh CLI", async ({ shared }) => {
  const { app, page, server } = await openSource(shared);
  const { model } = shared;
  const create = (id: string, subject: string) => ({
    tool: { id, name: "Todo", input: { action: "create", subject } },
  });
  model.replies.push(
    create("first", "Check the invoice"),
    create("second", "Write a summary"),
    { text: "Two tasks recorded." },
    { text: "Changes received." },
  );
  await submit(page, "Make two tasks.");
  await expect(replies(page).last()).toContainText("Two tasks recorded.");
  const above = page.locator('[data-slot="composer-todos"]');
  await expect(above.locator("summary")).toContainText("Tasks 0/2");
  await above.locator("summary").click();
  await expect(above.locator("li")).toContainText(["Check the invoice", "Write a summary"]);
  const initial = server.history();
  await submit(page, "/todos ");
  const panel = dialog(page, "/todos");
  const text = panel.locator("pre");
  const second = "#2 · pending · Write a summary";
  await expect(text).toHaveText("Todos · 2\n#1 · pending · Check the invoice\n" + second);
  await capture(page, "todos");
  const cycle = (id: number) => panel.getByRole("button", { name: "Change status of #" + id });
  await expect(cycle(1)).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await expect(cycle(2)).toBeFocused();
  await page.keyboard.press("ArrowUp");
  await expect(cycle(1)).toBeFocused();
  for (const status of ["in_progress", "completed", "pending"]) {
    await page.keyboard.press("Space");
    await expect(text).toHaveText("Todos · 2\n#1 · " + status + " · Check the invoice\n" + second);
  }
  await page.keyboard.press("d");
  await expect(text).toHaveText("Todos · 1\n" + second);
  await expect(panel.getByRole("button", { name: /#1$/ })).toHaveCount(0);
  await panel.getByRole("button", { name: "Change status of #2" }).click();
  const remaining = "Todos · 1\n#2 · in_progress · Write a summary";
  await expect(text).toHaveText(remaining);
  await capture(page, "todos-edited");
  await expect(above.locator("summary")).toContainText("Tasks 0/1");
  await expect(above.locator("li")).toHaveCount(1);
  await expect(above.locator("li")).toContainText("Write a summary");
  await panel.getByRole("button", { name: "Done" }).click();
  expect(server.history()).toEqual(initial);
  expect(model.requests).toHaveLength(4);
  await submit(page, "Review the changes.");
  await expect(replies(page).last()).toContainText("Changes received.");
  const notes = /The user (set|deleted) todo #/;
  await expect(prompts(page).filter({ hasText: notes })).toHaveCount(0);
  const context = model.requests[4]!.messages.at(-1)!.content;
  expect(context).toContainEqual({
    type: "text",
    text: [
      'The user set todo #1 "Check the invoice" to in_progress.',
      'The user set todo #1 "Check the invoice" to completed.',
      'The user set todo #1 "Check the invoice" to pending.',
      'The user deleted todo #1 "Check the invoice".',
      'The user set todo #2 "Write a summary" to in_progress.',
    ].join("\n"),
  });
  expect(model.received("Todos ·")).toBe(false);
  await app.quit();
  await shared.stopServer();
  const saved = readFileSync(join(shared.home, ".agents", "sessions", server.session + ".jsonl"), "utf8")
    .trimEnd()
    .split("\n")
    .map((line) => JSON.parse(line))
    .findLast((record) => record.type === "todo");
  expect(saved?.tasks).toMatchObject([
    { id: 1, subject: "Check the invoice", status: "deleted" },
    { id: 2, subject: "Write a summary", status: "in_progress" },
  ]);
  const next = await shared.open();
  await expect(replies(next.page).last()).toContainText("Changes received.");
  await expect(prompts(next.page)).toHaveCount(3);
  await expect(prompts(next.page).filter({ hasText: notes })).toHaveCount(0);
  await submit(next.page, "/todos ");
  await expect(dialog(next.page, "/todos").locator("pre")).toHaveText(remaining);
  const resumed = await shared.attach();
  expect(resumed.session).toBe(server.session);
  expect(model.requests).toHaveLength(5);
});

test("/todos saves an edit even when the CLI stops before the next prompt", async ({ shared }) => {
  const { app, page, server } = await openSource(shared);
  shared.model.replies.push(
    { tool: { id: "archive", name: "Todo", input: { action: "create", subject: "Archive notes" } } },
    { text: "Task saved." },
  );
  await submit(page, "Remember to archive.");
  await expect(replies(page).last()).toContainText("Task saved.");
  await submit(page, "/todos ");
  const panel = dialog(page, "/todos");
  await panel.getByRole("button", { name: "Change status of #1" }).click();
  const edited = "Todos · 1\n#1 · in_progress · Archive notes";
  await expect(panel.locator("pre")).toHaveText(edited);
  await panel.getByRole("button", { name: "Done" }).click();
  await app.quit();
  await shared.stopServer();
  const next = await shared.open();
  await expect(replies(next.page).last()).toContainText("Task saved.");
  await submit(next.page, "/todos ");
  await expect(dialog(next.page, "/todos").locator("pre")).toHaveText(edited);
  const resumed = await shared.attach();
  expect(resumed.session).toBe(server.session);
  expect(shared.model.requests).toHaveLength(3);
});

test("CHAT-62 BAR-29 /tasks inspects and stops a running background terminal after a real permission decision", async ({
  shared,
}) => {
  const { app, page } = await openSource(shared);
  const { cwd, model } = shared;
  copyFileSync("e2e/fixtures/serve-report.cjs", join(cwd, "report.cjs"));
  const runner = process.execPath.replaceAll("\\", "/").replaceAll("'", "'\\''");
  const command = `'${runner}' -e 'console.log("report-row ".repeat(1100));require("./report.cjs")'`;
  model.replies.push(
    {
      tool: { id: "local-job", name: "Bash", input: { command, description: "Local report", run_in_background: true } },
    },
    { text: "Report started." },
    { text: "Report stopped." },
  );
  const pidFile = join(cwd, "job.pid");
  await submit(page, "Run the report in the background.");
  const allow = chat(page).getByRole("button", { name: "Allow once" });
  await expect(allow).toBeVisible();
  expect(existsSync(pidFile)).toBe(false);
  await allow.click();
  await expect(replies(page).last()).toContainText("Report started.");
  await expect.poll(() => existsSync(pidFile)).toBe(true);
  await byAttention(page);
  await unfold(page.getByTestId("sidebar-working-shelf-toggle"));
  await expect(chat(page).locator("[data-status-line]")).toHaveText("Waiting for background work");
  const thread = await chat(page).getAttribute("data-thread");
  await expect(page.locator(`[data-session="${thread}"]`)).toHaveAttribute("data-section", "working");
  const pid = Number(readFileSync(pidFile, "utf8"));
  expect(Number.isInteger(pid) && pid > 1).toBe(true);
  const running = () => {
    try {
      return process.kill(pid, 0);
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code === "ESRCH") return false;
      throw error;
    }
  };
  await submit(page, "/tasks ");
  const panel = dialog(page, "/tasks");
  const text = panel.locator("pre");
  await expect(text).toHaveText("bt-1 · running · Local report");
  await expect(panel.getByRole("group", { name: "Terminal bt-1" })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(text).toContainText("first-line");
  await expect(text).not.toContainText("second-line");
  await expect(text).toBeFocused();
  const top = () => text.evaluate((el) => el.scrollTop);
  for (const [up, down] of [
    ["ArrowUp", "ArrowDown"],
    ["PageUp", "PageDown"],
  ] as const) {
    const bottom = await top();
    await page.keyboard.press(up);
    await expect.poll(top).toBeLessThan(bottom);
    await page.keyboard.press(down);
    await expect.poll(top).toBe(bottom);
  }
  writeFileSync(join(cwd, "refresh"), "");
  await expect.poll(() => existsSync(join(cwd, "printed"))).toBe(true);
  await panel.getByRole("button", { name: "Refresh" }).click();
  await expect(text).toContainText("first-line\nsecond-line");
  await page.keyboard.press("Escape");
  const stop = panel.getByRole("button", { name: "Stop bt-1" });
  await expect(stop).toBeVisible();
  expect(running()).toBe(true);
  expect(model.requests).toHaveLength(3);
  await panel.getByRole("button", { name: "View terminal bt-1" }).click();
  await expect(text).toBeFocused();
  await page.keyboard.press("x");
  // Windows stops the whole Job Object. On Unix we can also observe SIGTERM before the process exits.
  if (process.platform !== "win32") await expect.poll(() => existsSync(join(cwd, "stopped"))).toBe(true);
  await expect(text).toHaveText("bt-1 · killed · Local report");
  await expect(stop).toHaveCount(0);
  await panel.getByRole("button", { name: "View terminal bt-1" }).click();
  await expect(text).toContainText("first-line\nsecond-line");
  await panel.getByRole("button", { name: "Done" }).click();
  await expect(panel).toHaveCount(0);
  expect(model.received("Back to tasks")).toBe(false);
  // The CLI keeps the finished process's PID reserved until it exits to prevent signalling a reused process group.
  await app.quit();
  await shared.stopServer();
  await expect.poll(running).toBe(false);
});

test("/memory approves only the reviewed instruction file and forgets the approval on restart", async ({ shared }) => {
  const { cwd, home, model } = shared;
  const parent = join(cwd, "CLAUDE.md");
  const target = join(home, "external.md");
  const initial = "Instructions before review 6159.";
  const approved = "Use metric units in report 7204.";
  const synthetic = "ade-demo-placeholder";
  writeFileSync(target, initial);
  writeFileSync(parent, "@../external.md");
  // Keep the project trusted across both processes. Only approval for this particular import must expire.
  const settings = join(home, ".agents", "settings.json");
  // The start-up question about imports outside the project is answered no: this is about approving one of them.
  writeFileSync(
    settings,
    JSON.stringify({
      ...JSON.parse(readFileSync(settings, "utf8")),
      trusted_projects: [cwd],
      external_imports: { [cwd]: false },
    }),
  );
  const { app, page, server, id } = await openSource(shared);
  const observer = await server.watch(undefined, ["events", "session_controls", "memory_documents"]);
  const panel = dialog(page, "/memory");
  const allow = panel.getByRole("button", { name: "Allow this external import" });
  const done = panel.getByRole("button", { name: "Done" });
  const review = async (window: Page) => {
    await submit(window, "/memory ");
    const list = dialog(window, "/memory");
    const item = list.getByRole("button", { name: /^Review import of .*external\.md$/ });
    await expect(list.getByRole("list", { name: "Choices" })).toBeVisible();
    const search = list.getByRole("searchbox", { name: "Filter choices" });
    if (await search.count()) await search.fill("Review import");
    await expect(item).toBeVisible();
    await item.click();
    const question = list.locator("pre");
    await expect(question).toContainText(parent);
    await expect(question).toContainText(target);
    await expect(question).toContainText("sent to the model");
    const content = await list.innerHTML();
    expect([initial, synthetic, approved].some((text) => content.includes(text))).toBe(false);
  };
  model.replies.push({ text: "No import." }, { text: "Approved for this process." }, { text: "Fresh process." });
  await review(page);
  await done.click();
  await submit(page, "Continue before approval.");
  await expect(replies(page).last()).toContainText("No import.");
  expect(model.received(initial)).toBe(false);
  await review(page);
  writeFileSync(target, "API_KEY=" + synthetic);
  await allow.click();
  await expect(panel.getByRole("alert")).toContainText("The instruction files or their permissions changed.");
  await done.click();
  await review(page);
  await allow.click();
  await expect(panel.getByRole("alert")).toContainText("This import may contain credentials");
  expect((await panel.innerHTML()).includes(synthetic)).toBe(false);
  await done.click();
  writeFileSync(target, approved);
  await review(page);
  await allow.press("a");
  await expect(panel).toContainText("Import allowed for this workspace until the session process exits.");
  await done.click();
  expect(model.requests).toHaveLength(2);
  await submit(page, "Continue with the approved import.");
  await expect(replies(page).last()).toContainText("Approved for this process.");
  expect(JSON.stringify(model.requests[2]!.system)).toContain(approved);
  expect(JSON.stringify(model.requests[2]!.messages)).not.toContain(approved);
  await app.quit();
  await shared.stopServer();
  const next = await shared.open();
  await expect(replies(next.page).last()).toContainText("Approved for this process.");
  await review(next.page);
  await dialog(next.page, "/memory").getByRole("button", { name: "Done" }).click();
  await submit(next.page, "Do not renew the import.");
  await expect(replies(next.page).last()).toContainText("Fresh process.");
  expect(model.requests).toHaveLength(4);
  expect(JSON.stringify(model.requests[3])).not.toContain(approved);
  const restored = await shared.attach();
  expect(restored.session).toBe(server.session);
  const records = (await transcriptOf(next.page, id)).records;
  const snapshots = [observer.lines, restored.observer.lines, records];
  await checkPrivatePanel(shared, next.page, server.session, [synthetic, initial], snapshots);
  expect(snapshots.some((record) => JSON.stringify(record).includes(approved))).toBe(false);
  expect(readFileSync(join(home, ".agents", "sessions", server.session + ".jsonl"), "utf8")).not.toContain(approved);
});

async function openPermissions(shared: Shared) {
  const { page, server, id } = await openSource(shared);
  const before = server.history();
  const peer = await server.managed();
  let request = 0;
  const command = async (text: string) => {
    const id = ++request;
    peer.send({ control: { id, method: "command", text } });
    const reply = () => peer.lines.find((line) => line.control?.id === id)?.control;
    await expect.poll(reply).toBeDefined();
    expect(reply()?.error).toBeUndefined();
    return reply()?.result?.text;
  };
  const mode = async (expected: "ask" | "accept-edits" | "full-access") => {
    expect(await command("/permissions")).toBe("Mode: " + expected);
    expect(server.history()).toEqual(before);
    expect(shared.model.requests).toHaveLength(1);
    expect(JSON.parse(readFileSync(join(shared.home, ".agents", "settings.json"), "utf8")).permission_mode).toBe("ask");
  };
  const picker = chat(page).getByRole("button", { name: /^Mode:/ });
  await mode("ask");
  return { page, id, command, mode, picker };
}

test("/permissions keeps every full-access alias pending until a user confirms it", async ({ shared }) => {
  const { page, command, mode, picker } = await openPermissions(shared);
  const panel = dialog(page, "/permissions");
  const text = panel.locator("pre");
  const done = panel.getByRole("button", { name: "Done" });
  const allow = panel.getByRole("button", { name: "Allow full access", exact: true });
  const keep = panel.getByRole("button", { name: "Keep the current mode" });
  const review = async () => {
    await expect(text).toContainText("run every tool without asking");
    await expect(text).toContainText("commands and file changes");
    await expect(allow).toBeVisible();
    await expect(keep).toBeVisible();
    await mode("ask");
  };
  await submit(page, "/permissions ");
  await expect(text).toHaveText("Mode: ask");
  await panel.getByRole("button", { name: /^full access\b/i }).click();
  await review();
  await done.click();
  await mode("ask");
  for (const alias of ["full-access", "full", "full access", "yolo", "FuLL AcCeSs"]) {
    await submit(page, "/permissions " + alias + " ");
    await review();
    await keep.click();
    await expect(text).toHaveText("Permission mode unchanged.");
    await done.click();
    await mode("ask");
  }
  // An older confirmation cannot supersede the decision in another client.
  await submit(page, "/permissions full ");
  await review();
  await command("/permissions edits");
  await mode("accept-edits");
  await allow.click();
  await expect(panel.getByRole("alert")).toHaveText(
    "That confirmation expired. Choose the action again in this window.",
  );
  await done.click();
  await mode("accept-edits");
  await command("/permissions ask");
  // Returning to the original mode also invalidates a decision the user was already reviewing.
  await submit(page, "/permissions full ");
  await review();
  await command("/permissions edits");
  await mode("accept-edits");
  await command("/permissions ask");
  await mode("ask");
  await allow.click();
  await expect(panel.getByRole("alert")).toHaveText(
    "That confirmation expired. Choose the action again in this window.",
  );
  await done.click();
  await mode("ask");
  await submit(page, "/permissions full-access ");
  await review();
  await allow.click();
  await expect(text).toHaveText("Mode set to full access.");
  await done.click();
  await mode("full-access");
  await expect(picker).toHaveAccessibleName(/^Mode: full access$/i);
  // No prompt, tool or external action runs while the mode is elevated.
  await submit(page, "/permissions ask ");
  await expect(text).toHaveText("Mode set to ask.");
  await done.click();
  await mode("ask");
  await expect(picker).toHaveAccessibleName(/^Mode: ask$/i);
});

test("the Mode picker asks before enabling full access and leaves the CLI unchanged on cancel", async ({ shared }) => {
  const { page, mode, picker } = await openPermissions(shared);
  const confirm = dialog(page, "Allow full access?");
  const choose = async () => {
    await picker.click();
    await page.getByRole("menuitemradio", { name: /^full access\b/i }).click();
    await expect(confirm).toContainText("change files and run commands without asking");
    await mode("ask");
  };
  await choose();
  await confirm.getByRole("button", { name: "Cancel" }).click();
  await expect(confirm).toHaveCount(0);
  await mode("ask");
  await choose();
  await confirm.getByRole("button", { name: "Allow full access" }).click();
  await expect(picker).toHaveAccessibleName(/^Mode: full access$/i);
  await mode("full-access");
  await picker.click();
  await page.getByRole("menuitemradio", { name: /^ask\b/i }).click();
  await expect(picker).toHaveAccessibleName(/^Mode: ask$/i);
  await mode("ask");
});

test("set_option rejects a missing or negative confirmation without changing the session mode", async ({ shared }) => {
  const { page, id, mode, picker } = await openPermissions(shared);
  await expect(picker).toHaveAccessibleName(/^Mode: ask$/i);
  const option = await modeOption(page, id);
  expect(option.choices.some((choice) => choice.value === "full-access")).toBe(true);
  for (const decision of [{}, { confirmed: false }]) {
    const refusal = await invoke(page, "set_option", { id, option, value: "full-access", ...decision }).then(
      () => null,
      (reason: unknown) => String(reason),
    );
    expect(refusal).toContain("Confirm full access in the permissions menu first.");
    await mode("ask");
    await expect(picker).toHaveAccessibleName(/^Mode: ask$/i);
  }
});

test("the Mode picker withdraws a full access confirmation when a second client changes permissions", async ({
  shared,
}) => {
  const { page, command, mode, picker } = await openPermissions(shared);
  const confirm = dialog(page, "Allow full access?");
  await picker.click();
  await page.getByRole("menuitemradio", { name: /^full access\b/i }).click();
  await expect(confirm).toBeVisible();
  await mode("ask");
  await command("/permissions edits");
  await mode("accept-edits");
  await expect(confirm).toHaveCount(0);
  await expect(chat(page).getByRole("alert")).toContainText(
    "The permission mode changed. Review it again before allowing full access.",
  );
  await mode("accept-edits");
  await picker.click();
  await page.getByRole("menuitemradio", { name: /^ask\b/i }).click();
  await expect(picker).toHaveAccessibleName(/^Mode: ask$/i);
  await mode("ask");
});

test("switching between two live streams keeps their approvals, drafts and files separate", async ({ shared }) => {
  const { model, cwd } = shared;
  const { page, id, server } = await openSource(shared);
  await submit(page, "/clone ");
  await dialog(page, "/clone").getByRole("button", { name: "Clone conversation" }).click();
  await expect(chat(page)).not.toHaveAttribute("data-thread", id);
  await expect(chat(page)).toHaveAttribute("data-thread", /.+/);
  const copyId = (await chat(page).getAttribute("data-thread"))!;
  const copy = await shared.attach(server.pid);
  expect(copy.session).not.toBe(server.session);
  // Provider tool IDs are only unique within one conversation.
  const turn = (name: string) => ({
    text: "Preparing " + name + " only.",
    tool: { id: "receipt", name: "Bash", input: { command: `echo ${name} >> ${name}.txt` } },
  });
  const releaseCopy = model.pause(turn("copy"));
  const releaseSource = model.pause(turn("source"));
  model.replies.push({ text: "Copy complete." });
  const back = page.getByRole("button", { name: "Go back", exact: true });
  const forward = page.getByRole("button", { name: "Go forward", exact: true });
  const allow = chat(page).getByRole("button", { name: "Allow once" });
  await submit(page, "Write the copy.");
  await expect(replies(page).last()).toContainText("Preparing copy only.");
  await input(page).fill("Copy draft");
  await back.click();
  await expect(chat(page)).toHaveAttribute("data-thread", id);
  await expect(input(page)).toHaveValue("");
  await submit(page, "Write the source.");
  await expect(replies(page).last()).toContainText("Preparing source only.");
  await input(page).fill("Source draft");
  releaseCopy();
  await expect.poll(() => copy.observer.lines.filter((line) => line.request)).toHaveLength(1);
  await expect(allow).toHaveCount(0);
  await expect(replies(page)).toHaveText([/Original answer\./, /Preparing source only\./]);
  releaseSource();
  await expect(allow).toBeVisible();
  await expect.poll(() => server.observer.lines.filter((line) => line.request)).toHaveLength(1);
  await chat(page).getByRole("button", { name: "Reject", exact: true }).click();
  await expect.poll(() => server.observer.lines.filter((line) => line.resolved)).toHaveLength(1);
  await expect.poll(() => server.observer.lines.some((line) => line.stopReason === "cancelled")).toBe(true);
  await expect(input(page)).toHaveValue("Source draft");
  expect(copy.observer.lines.filter((line) => line.resolved)).toHaveLength(0);
  expect(existsSync(join(cwd, "source.txt"))).toBe(false);
  expect(existsSync(join(cwd, "copy.txt"))).toBe(false);
  await forward.click();
  await expect(chat(page)).toHaveAttribute("data-thread", copyId);
  await expect(input(page)).toHaveValue("Copy draft");
  await expect(replies(page)).toHaveText([/Original answer\./, /Preparing copy only\./]);
  await expect(allow).toBeVisible();
  await allow.click();
  await expect(replies(page).last()).toContainText("Copy complete.");
  await expect.poll(() => copy.observer.lines.filter((line) => line.resolved)).toHaveLength(1);
  await back.click();
  await expect(chat(page)).toHaveAttribute("data-thread", id);
  await expect(input(page)).toHaveValue("Source draft");
  await expect(allow).toHaveCount(0);
  expect(existsSync(join(cwd, "source.txt"))).toBe(false);
  expect(readFileSync(join(cwd, "copy.txt"), "utf8").trim()).toBe("copy");
  expect(model.requests).toHaveLength(4);
  expect(model.received("Copy draft")).toBe(false);
  expect(model.received("Source draft")).toBe(false);
  for (const [client, own, other] of [
    [copy, "copy", "source"],
    [server, "source", "copy"],
  ] as const) {
    const records = JSON.stringify(client.history());
    expect(records).toContain(`Write the ${own}.`);
    expect(records).toContain(`Preparing ${own} only.`);
    expect(records).not.toContain(`Write the ${other}.`);
    expect(records).not.toContain(`Preparing ${other} only.`);
    expect(records).not.toContain(other + ".txt");
  }
});

async function modeOption(page: Page, id: string) {
  const option = (await transcriptOf(page, id)).records
    .flatMap(({ event }) => (event.type === "config" ? event.options : []))
    .findLast((item) => item.category === "mode");
  if (!option) throw new Error("Missing session mode in the window transcript");
  return option;
}

test("set_option rejects an outdated mode even if the second client restored its previous name", async ({ shared }) => {
  const { page, id, command, mode, picker } = await openPermissions(shared);
  const previous = await modeOption(page, id);
  expect(previous.current).toBe("ask");
  await command("/permissions edits");
  await expect.poll(async () => (await modeOption(page, id)).current).toBe("accept-edits");
  await command("/permissions ask");
  await expect.poll(async () => (await modeOption(page, id)).current).toBe("ask");
  // Reapplying ask never increases access, including on an older app that doesn't yet track revisions.
  const apply = (option: typeof previous) => invoke(page, "set_option", { id, option, value: "ask" });
  const refusal = await apply(previous).then(
    () => null,
    (reason: unknown) => String(reason),
  );
  expect(refusal).toContain("The permission mode changed.");
  await mode("ask");
  const latest = await modeOption(page, id);
  const revision = (option: typeof previous) => ("mode_revision" in option ? option.mode_revision : undefined);
  expect(revision(previous)).toEqual(expect.any(String));
  expect(revision(latest)).toEqual(expect.any(String));
  expect(revision(latest)).not.toBe(revision(previous));
  await apply(latest);
  await expect(picker).toHaveAccessibleName(/^Mode: ask$/i);
  await mode("ask");
});

test("Mark all read clears a background turn but keeps a pending request active in the selected session", async ({
  shared,
}) => {
  const { model, home, cwd } = shared;
  const { page, id, server } = await openSource(shared);
  const selected = (key: string) => page.locator(`[data-session="${key}"]`);
  const unread = (key: string) => readIndex(home).findLast((row) => row.id === key)?.unread ?? false;
  const release = model.pause({ text: "My background result." });
  model.replies.push(
    { tool: { name: "Bash", id: "held", input: { command: "echo rejected > refused.txt" } } },
    { text: "Visible turn complete." },
  );
  await submit(page, "/clone ");
  await dialog(page, "/clone").getByRole("button", { name: "Clone conversation" }).click();
  await expect(chat(page)).not.toHaveAttribute("data-thread", id);
  await expect(chat(page)).toHaveAttribute("data-thread", /.+/);
  const copy = (await chat(page).getAttribute("data-thread"))!;
  await submit(page, "Leave this running.");
  await expect(replies(page).last()).toContainText("My background result.");
  await selected(id).click();
  await expect(chat(page)).toHaveAttribute("data-thread", id);
  await submit(page, "Ask about the file.");
  const reject = chat(page).getByRole("button", { name: "Reject", exact: true });
  await expect(reject).toBeVisible();
  // Reordering puts the finished row under the pointer. Hovering it replaces Done with Settle.
  await reject.hover();
  release();
  await expect.poll(() => unread(copy)).toBe(true);
  await expect(selected(copy).getByRole("img", { name: "Done" })).toBeVisible();
  await expect(selected(id).getByRole("img", { name: "Needs you" })).toBeVisible();
  await page.getByRole("button", { name: "Notifications, 2 waiting" }).click();
  const list = page.getByRole("list", { name: "Waiting sessions" });
  await expect(list.getByRole("button")).toHaveText([/Needs you/, /Finished/]);
  await capture(page, "unread");
  await page.getByRole("button", { name: "Show activity" }).click();
  const activity = page.getByRole("region", { name: "Activity" });
  await expect(activity.getByRole("list", { name: "Activity list" })).toContainText("My background result.");
  const mark = activity.getByRole("button", { name: "Mark all read" });
  await mark.click();
  await expect.poll(() => unread(copy)).toBe(false);
  await expect(mark).toBeDisabled();
  await expect(activity.getByRole("list", { name: "Activity list" })).toContainText("Needs you");
  await capture(page, "pending");
  await activity.getByRole("button", { name: "Done" }).click();
  await page.getByRole("button", { name: "Notifications, 1 waiting" }).click();
  await expect(list.getByRole("button")).toHaveText([/Needs you/]);
  await expect(page.getByRole("button", { name: "Mark all read" })).toBeDisabled();
  await list.getByRole("button").click();
  await expect(reject).toBeVisible();
  expect(server.observer.lines.filter((line) => line.resolved)).toHaveLength(0);
  await reject.click();
  await expect.poll(() => server.observer.lines.some((line) => line.stopReason === "cancelled")).toBe(true);
  await expect(page.getByRole("button", { name: "Notifications", exact: true })).toBeVisible();
  await submit(page, "Continue here.");
  await expect(replies(page).last()).toContainText("Visible turn complete.");
  await expect.poll(() => server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(3);
  await expect(selected(id).getByRole("img", { name: "Done" })).toHaveCount(0);
  await expect(selected(copy).getByRole("img", { name: "Done" })).toHaveCount(0);
  expect(unread(id)).toBe(false);
  expect(unread(copy)).toBe(false);
  expect(existsSync(join(cwd, "refused.txt"))).toBe(false);
  expect(model.requests).toHaveLength(4);
});

test("SES-18: the command and skill menus show each prefix once and Tab only changes the draft", async ({ shared }) => {
  const root = join(shared.home, ".agents", "skills", "orchard-audit");
  mkdirSync(root, { recursive: true });
  writeFileSync(
    join(root, "SKILL.md"),
    "---\nname: orchard-audit\ndescription: Check the orchard.\n---\nInspect sample 5176.\n",
  );
  const { page, server } = await openSource(shared);
  const field = input(page);
  const original = server.history();
  for (const [menu, token, inserted] of [
    ["Commands", "/help", "/help "],
    ["Commands", "/history", "/history "],
    ["Skills", "$orchard-audit", "/skill:orchard-audit "],
  ] as const) {
    await field.fill("");
    await field.pressSequentially(token);
    const list = page.getByRole("listbox", { name: menu, exact: true });
    const selected = list.getByRole("option", { selected: true });
    await expect(selected.getByText(token, { exact: true })).toBeVisible();
    await expect(list.getByText(token, { exact: true })).toHaveCount(1);
    await expect(list).not.toContainText(token[0] + token);
    await expect(field).toBeFocused();
    if (menu === "Skills") await capture(page, "skill-completion");
    await field.press("Tab");
    await expect(list).toHaveCount(0);
    await expect(field).toHaveValue(inserted);
  }
  await expect(prompts(page)).toHaveCount(1);
  expect(server.history()).toEqual(original);
  expect(shared.model.requests).toHaveLength(1);
  expect(shared.model.received("Inspect sample 5176.")).toBe(false);
});

test("SES-23: losing a /memory save reply keeps the text and cannot overwrite a later edit", async ({ shared }) => {
  const { page, file, read, editor, field, save, select, discard, checkPrivacy, relay } = await openMemory(shared, {
    relayWindow: true,
  });
  if (!relay) throw new Error("Missing session relay");
  await select();
  const saved = "The file arrived before the acknowledgement.\n";
  await field.fill(saved);
  await relay.hold();
  await save.click();
  await relay.held();
  expect(read()).toBe(saved.replaceAll("\n", "\r\n"));
  await expect(editor.getByRole("status")).toHaveText("Saving the document…");
  await expect(field).not.toBeEditable();
  await page.keyboard.press("Escape");
  await expect(editor).toBeVisible();
  relay.drop();
  await expect.poll(() => relay.greetings).toHaveLength(2);
  await expect(editor.getByRole("alert")).toContainText("reopen the document");
  await expect(field).toBeEditable();
  await expect(field).toHaveValue(saved);
  const newer = "Updated after the acknowledgement went missing.";
  writeFileSync(file, newer);
  relay.resume();
  await expect(
    chat(page)
      .locator("button")
      .filter({ hasText: /^Reconnect$/ }),
  ).toHaveCount(0);
  await expect(save).toBeDisabled();
  await field.press("ControlOrMeta+s");
  await expect(field).toHaveValue(saved);
  await capture(page, "memory-lost-reply");
  await discard();
  await select();
  await expect(field).toHaveValue(newer);
  expect(read()).toBe(newer);
  await page.keyboard.press("Escape");
  await expect(editor).toHaveCount(0);
  await checkPrivacy(saved.trim(), newer);
});

test("SES-24: a reconnected client or a new turn invalidates a reviewed permission mode", async ({ shared }) => {
  const { page, id, server, relay } = await openSource(shared, { relayWindow: true });
  if (!relay) throw new Error("Missing session relay");
  const picker = chat(page).getByRole("button", { name: /^Mode:/ });
  const confirm = dialog(page, "Allow full access?");
  const notice = "The permission mode changed. Review it again before allowing full access.";
  for (const event of ["reconnect", "turn"]) {
    await expect(picker).toHaveAccessibleName(/^Mode: ask$/i);
    const previous = await modeOption(page, id);
    expect(previous.mode_revision).toEqual(expect.any(String));
    await picker.click();
    await page.getByRole("menuitemradio", { name: /^full access\b/i }).click();
    await expect(confirm).toBeVisible();
    if (event === "reconnect") {
      relay.drop();
      await expect.poll(() => relay.greetings).toHaveLength(2);
      relay.resume();
    } else {
      shared.model.replies.push({ text: "No changes made." });
      server.terminal.prompt("Report the current state.");
      await expect.poll(() => server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(2);
    }
    await expect(confirm).toHaveCount(0);
    await expect(chat(page).getByRole("alert")).toContainText(notice);
    await expect.poll(async () => (await modeOption(page, id)).mode_revision).not.toBe(previous.mode_revision);
    const latest = await modeOption(page, id);
    expect(latest.mode_revision).toEqual(expect.any(String));
    expect(latest.current).toBe("ask");
    // Applying the same safe value also requires a fresh revision. No tool can run with increased permissions.
    const apply = (option: typeof latest) => invoke(page, "set_option", { id, option, value: "ask" });
    const refusal = await apply(previous).then(
      () => null,
      (reason: unknown) => String(reason),
    );
    expect(refusal).toContain("The permission mode changed.");
    await apply(latest);
    await expect(picker).toHaveAccessibleName(/^Mode: ask$/i);
  }
  expect(shared.model.requests).toHaveLength(2);
});

test("WIN-107: a missing choice or an in-flight turn leaves the current mode unchanged", async ({ shared }) => {
  const { page, id } = await openSource(shared);
  const picker = chat(page).getByRole("button", { name: /^Mode:/ });
  const denied = async (value: string, reason: string) => {
    const option = await modeOption(page, id);
    expect(option.current).toBe("ask");
    const refusal = await invoke(page, "set_option", { id, option, value, confirmed: true }).then(
      () => null,
      (error: unknown) => String(error),
    );
    expect(refusal).toContain(reason);
    expect((await modeOption(page, id)).current).toBe("ask");
    await expect(picker).toHaveAccessibleName(/^Mode: ask$/i);
  };
  await denied("missing-mode", "The agent did not offer this value");
  const release = shared.model.pause({ text: "Working in ask mode." });
  try {
    await submit(page, "Hold the current turn.");
    await expect(replies(page).last()).toContainText("Working in ask mode.");
    await denied("full-access", "Wait for the current turn to finish");
  } finally {
    release();
  }
  await expect.poll(() => invoke(page, "working")).toBe(false);
  await expect(picker).toHaveAccessibleName(/^Mode: ask$/i);
});

test("TOOL-15: TaskOutput lists jobs, returns on timeout, and waits for both output tails", async ({ shared }) => {
  const { page } = await openSource(shared);
  const { model, cwd } = shared;
  const runner = process.execPath.replaceAll("\\", "/").replaceAll("'", "'\\''");
  writeFileSync(
    join(cwd, "tail-job.cjs"),
    `
    const fs = require("node:fs");
    console.log("first-row");
    const timer=setInterval(()=>{
      if(fs.existsSync("finish-job")){
        clearInterval(timer);
        console.log("final-report");
        console.error("final-diagnostic");
      }
    },25);
    setTimeout(()=>process.exit(1),20000).unref();
  `,
  );
  const task = (id: string, input: Record<string, unknown>) => ({ tool: { id, name: "TaskOutput", input } });
  model.replies.push(
    {
      tool: {
        id: "run",
        name: "Bash",
        input: { command: "'" + runner + "' tail-job.cjs", description: "Tail report", run_in_background: true },
      },
    },
    task("list", {}),
    task("short", { task_id: "bt-1", block: true, timeout: 100 }),
    task("long", { task_id: "bt-1", block: true, timeout: 12000 }),
    { text: "Collected report." },
  );
  await submit(page, "Run the report and collect its output.");
  await chat(page).getByRole("button", { name: "Allow once" }).click();
  const last = (i: number) => JSON.stringify(model.requests[i]?.messages.at(-1) ?? "");
  await expect.poll(() => last(3)).toMatch(/bt-1.*running.*Tail report.*pid [0-9]+.*exit -.*stdout.*stderr/);
  await expect.poll(() => last(4)).toContain("Still running");
  writeFileSync(join(cwd, "finish-job"), "done");
  await expect.poll(() => last(5)).toContain("final-diagnostic");
  expect(last(5)).toMatch(/bt-1.*done.*exit 0.*first-row.*final-report/);
  await expect(replies(page).last()).toContainText("Collected report.");
});
