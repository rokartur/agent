import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { invoke, readIndex } from "./app";
import { capture, chat, dialog, input, openSource, original, prompts, replies, submit } from "./serve-command-fixture";
import { expect, test } from "./serve-fixture";

async function picker(page: Page, command: "/resume" | "/attach") {
  await submit(page, command + " ");
  const panel = page.getByRole("dialog", { name: "Agent CLI sessions" });
  const search = panel.getByRole("searchbox", { name: "Search CLI sessions" });
  await expect(search).toBeVisible();
  return { panel, search, row: (session: string) => panel.getByRole("button", { name: new RegExp(session) }) };
}

test("/clear restores a read-only boundary after a process restart and excludes later edits to the source", async ({
  shared,
}) => {
  const { app, page, id, server } = await openSource(shared);
  const { model, home, cwd } = shared;
  const sourceNote = "Record the last crate in the orchard ledger.";
  const destinationNote = "Start a new inventory.";
  const after = "A later message to the old conversation.";
  const filename = "orchard-source.txt";
  const path = join(cwd, filename);
  model.replies.push(
    { tool: { id: "save-old-crate", name: "Write", input: { file_path: filename, content: "Bartlett, 17\n" } } },
    { text: "The last crate has been recorded." },
    { text: "The new inventory is empty." },
    { text: "Update after the boundary." },
    { text: "Only new fruit." },
  );
  await submit(page, sourceNote);
  await chat(page).getByRole("button", { name: "Allow once", exact: true }).click();
  await expect(replies(page).last()).toContainText("The last crate has been recorded.");
  expect(readFileSync(path, "utf8")).toBe("Bartlett, 17\n");
  await submit(page, "/clear ");
  await expect(chat(page).getByText("Your next message starts a fresh session", { exact: true })).toBeVisible();
  await submit(page, destinationNote);
  await expect(chat(page)).not.toHaveAttribute("data-thread", id);
  const nextId = (await chat(page).getAttribute("data-thread"))!;
  const next = await shared.attach(server.pid);
  await expect(replies(page).last()).toContainText("The new inventory is empty.");
  const own = readIndex(home).findLast((record) => record.id === nextId);
  expect(own).toMatchObject({ previous_ade: id });
  expect(JSON.stringify(own)).not.toContain(sourceNote);
  expect(JSON.stringify(own)).not.toContain(filename);
  server.terminal.prompt(after);
  await expect.poll(() => server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(3);
  await expect(chat(page)).toHaveAttribute("data-thread", nextId);
  await expect(chat(page)).not.toContainText(after);
  await app.quit();
  await shared.stopServer();
  writeFileSync(path, "User edit after the boundary.\n");
  const reopened = await shared.open();
  const fresh = reopened.page;
  // A later message from the old CLI must not take over the active tab on restart.
  await expect(chat(fresh)).toHaveAttribute("data-thread", nextId);
  await expect(prompts(fresh)).toHaveText([/Keep the original/, /Record the last crate/, /Start a new inventory/]);
  await expect(chat(fresh)).not.toContainText(after);
  await expect(chat(fresh).locator('[data-row="divider"]').filter({ hasText: "New session" })).toHaveCount(1);
  await expect(chat(fresh).getByRole("button", { name: "Rewind to here" })).toHaveCount(1);
  await chat(fresh).getByRole("button", { name: "View previous changes" }).click();
  const review = dialog(fresh, "Previous changes");
  await expect(review).toContainText(filename);
  await expect(review).toContainText("Bartlett, 17");
  await expect(review).not.toContainText("User edit after the boundary.");
  await capture(fresh, "previous-changes");
  await fresh.keyboard.press("Escape");
  await submit(fresh, "Which fruit?");
  await expect(replies(fresh).last()).toContainText("Only new fruit.");
  const request = JSON.stringify(model.requests.at(-1)?.messages);
  expect(request).toContain(destinationNote);
  for (const hidden of [sourceNote, original, after, filename, "Bartlett, 17"]) {
    expect(request).not.toContain(hidden);
    expect(readFileSync(join(home, ".agents", "sessions", next.session + ".jsonl"), "utf8")).not.toContain(hidden);
  }
});

test("/clear refuses a changed source after restart while the new conversation remains usable", async ({ shared }) => {
  const { app, page, id, server } = await openSource(shared);
  const target = join(shared.home, ".agents", "sessions", server.session + ".jsonl");
  shared.model.replies.push({ text: "Now in the new conversation." });
  await submit(page, "/clear ");
  await expect(chat(page).getByText("Your next message starts a fresh session", { exact: true })).toBeVisible();
  await submit(page, "Independent prompt.");
  await expect(chat(page)).not.toHaveAttribute("data-thread", id);
  const nextId = (await chat(page).getAttribute("data-thread"))!;
  await expect(replies(page).last()).toContainText("Now in the new conversation.");
  await expect(prompts(page)).toHaveText([/Keep the original conversation/, /Independent prompt/]);
  const receipt = await invoke(page, "previous_history", { id: nextId });
  expect(receipt).toMatchObject({
    rows: [
      { role: "user", text: original },
      { role: "assistant", text: "Original answer." },
    ],
  });
  await app.quit();
  await shared.stopServer();
  const old = readFileSync(target, "utf8");
  expect(old).toContain(original);
  const replacement = "Replaced source canary.";
  writeFileSync(target, old.replace(original, replacement.padEnd(original.length)));
  const again = await shared.open();
  await expect(chat(again.page)).toHaveAttribute("data-thread", nextId);
  await expect(chat(again.page).getByRole("alert")).toContainText("earlier conversation is unavailable or has changed");
  await expect(prompts(again.page)).toHaveText([/Independent prompt/]);
  await expect(chat(again.page)).not.toContainText(replacement);
  shared.model.replies.push({ text: "The new thread still works." });
  await submit(again.page, "Keep working independently.");
  await expect(replies(again.page).last()).toContainText("The new thread still works.");
  expect(shared.model.received(replacement)).toBe(false);
  expect(JSON.stringify(shared.model.requests.at(-1)?.messages)).not.toContain(original);
});

for (const name of ["/clear", "/new"])
  test(`${name} waits for the current turn, resets defaults and keeps old messages above a local boundary`, async ({
    shared,
  }) => {
    const { home, model, cwd } = shared;
    const path = join(home, ".agents", "settings.json");
    const previous = JSON.parse(readFileSync(path, "utf8"));
    writeFileSync(path, JSON.stringify({ ...previous, default_model: "fixture/first", default_thinking: "low" }));
    const { page, server, id } = await openSource(shared);
    const pick = async (command: string) => {
      await submit(page, command + " ");
      const panel = dialog(page, command.split(" ")[0]!);
      await panel.getByRole("button", { name: "Done" }).click();
      await expect(panel).toHaveCount(0);
    };
    await pick("/model set fixture/second");
    await pick("/effort high");
    const selected = (name: string) => chat(page).getByRole("button", { name: "Model: fixture/" + name });
    await expect(selected("second")).toBeVisible();
    await submit(page, name + " ");
    await chat(page).getByRole("button", { name: "Keep the current session" }).click();
    await expect(chat(page)).toHaveAttribute("data-thread", id);
    const release = model.pause({ text: "Last answer in the original conversation.", inputTokens: 11000 });
    const fresh = chat(page).getByText("Your next message starts a fresh session", { exact: true });
    try {
      await submit(page, "Finish the orchid notes.");
      await expect(replies(page).last()).toContainText("Last answer in the original conversation.");
      await submit(page, name + " ");
      await expect(input(page)).toHaveValue("");
      await expect(fresh).toHaveCount(0);
      await expect(chat(page).getByRole("alert")).toHaveCount(0);
      expect(model.requests[1]!.model).toBe("second");
    } finally {
      release();
    }
    await expect(fresh).toBeVisible();
    const originalHistory = server.history();
    model.replies.push({ text: "New thread ready." });
    await submit(page, "Start with a blank slate.");
    await expect(fresh).toHaveCount(0);
    await expect(chat(page)).not.toHaveAttribute("data-thread", id);
    await expect(replies(page).last()).toContainText("New thread ready.");
    const newId = await chat(page).getAttribute("data-thread");
    const next = await shared.attach(server.pid);
    expect(next.session).not.toBe(server.session);
    const folder = join(home, ".agents", "sessions");
    const file = join(folder, next.session + ".jsonl");
    const lines = readFileSync(file, "utf8")
      .trimEnd()
      .split("\n")
      .map((line) => JSON.parse(line));
    expect(lines.findLast((line) => line.type === "config")).toMatchObject({ model: "fixture/first", effort: "low" });
    expect(lines.filter((line) => line.type === "message")).toHaveLength(2);
    expect(readIndex(home).findLast((row) => row.id === newId)?.cwd).toBe(cwd);
    await expect(selected("first")).toBeVisible();
    await expect(prompts(page)).toHaveText([
      /Keep the original conversation/,
      /Finish the orchid notes/,
      /Start with a blank slate/,
    ]);
    const boundary = chat(page).locator('[data-row="divider"]').filter({ hasText: "New session" });
    await expect(boundary).toHaveCount(1);
    await expect(chat(page).getByRole("button", { name: "Rewind to here" })).toHaveCount(1);
    await capture(page, "clear-boundary");
    await submit(page, "/context ");
    const context = dialog(page, "/context");
    await expect(context.locator("pre")).toContainText(/Messages\s+[1-9]/);
    await expect(context.locator("pre")).toContainText(/Tool results\s+0\b/);
    await context.getByRole("button", { name: "Done" }).click();
    expect(model.requests.at(-1)?.model).toBe("first");
    const sent = JSON.stringify(model.requests.at(-1)?.messages);
    expect(sent).toContain("Start with a blank slate.");
    expect(sent).not.toContain(original);
    expect(sent).not.toContain("orchid");
    expect(server.history()).toEqual(originalHistory);
    expect(readFileSync(file, "utf8")).not.toContain(original);
    const { row, search, panel } = await picker(page, "/resume");
    await search.fill(server.session);
    await expect(row(server.session)).toContainText("2 turns");
    await search.press("Enter");
    await expect(panel).toHaveCount(0);
    await expect(chat(page)).toHaveAttribute("data-thread", id);
    await expect(selected("second")).toBeVisible();
    await expect(boundary).toHaveCount(0);
    expect(model.requests).toHaveLength(3);
  });

test("/attach requires two separate X presses on the same live server and refuses an outdated process", async ({
  shared,
}) => {
  const { page, server, id } = await openSource(shared);
  shared.startCLI({ title: "A second process" });
  const target = await shared.attach(server.pid);
  const stop = (session: string, pid: number) =>
    invoke(page, "stop_cli_session", { source: id, host: null, session, server: pid });
  await expect(stop(server.session, server.pid)).rejects.toThrow("changed or stopped");
  await expect(stop(target.session, server.pid)).rejects.toThrow("changed or stopped");
  expect(shared.serving(target.pid)).toBe(true);
  server.terminal.prompt("/attach ");
  await expect.poll(server.terminal.screen).toContain("x stop");
  server.terminal.send({ input: { type: "key", char: "x", mods: 0, state: 0, kind: "press" } });
  await expect.poll(server.terminal.screen).toContain("x again stops it");
  server.terminal.key("Up");
  server.terminal.key("Esc");
  expect(shared.serving(target.pid)).toBe(true);
  const { panel, row, search } = await picker(page, "/attach");
  const chosen = row(target.session);
  await expect(chosen).toBeVisible();
  await search.fill("x");
  await expect(search).toHaveValue("x");
  await search.clear();
  await chosen.focus();
  const status = panel.getByRole("status");
  await chosen.press("x");
  await expect(status).toContainText("x again");
  await chosen.press("ArrowUp");
  await expect(status).not.toContainText("x again");
  expect(shared.serving(target.pid)).toBe(true);
  await chosen.dispatchEvent("keydown", { key: "x", code: "KeyX", isComposing: true });
  await chosen.dispatchEvent("keyup", { key: "x", code: "KeyX" });
  await expect(status).not.toContainText("x again");
  await page.keyboard.down("x");
  await expect(status).toContainText("x again");
  await page.keyboard.down("x");
  await page.keyboard.up("x");
  await expect(status).toContainText("x again");
  expect(shared.serving(target.pid)).toBe(true);
  await capture(page, "attach-stop");
  await chosen.press("x");
  await expect.poll(() => shared.serving(target.pid)).toBe(false);
  await expect(chosen).toHaveCount(0);
  await expect(status).toHaveText("No other session is running.");
  await expect(stop(target.session, target.pid)).rejects.toThrow("changed or stopped");
  expect(shared.serving(server.pid)).toBe(true);
  await page.keyboard.press("Escape");
  await expect(chat(page)).toHaveAttribute("data-thread", id);
  await expect(prompts(page)).toHaveText([/Keep the original conversation/]);
  expect(shared.model.requests).toHaveLength(1);
});

test("/attach switches private conversations with Enter, hiding titles, age, turns and the current process", async ({
  shared,
}) => {
  const { page, server, id } = await openSource(shared, { noSession: true });
  const privateTitle = "Unpublished greenhouse prices";
  const privatePrompt = "Read the unpublished greenhouse prices.";
  shared.startCLI({ title: privateTitle, noSession: true });
  const other = await shared.attach(server.pid);
  shared.model.replies.push({ text: "The greenhouse list is ready." });
  other.terminal.prompt(privatePrompt);
  await expect.poll(() => other.observer.lines.some((line) => line.turn === "end")).toBe(true);
  const { row, search, panel } = await picker(page, "/attach");
  await expect(row(other.session)).toContainText("Private session");
  await expect(row(other.session)).not.toContainText(/turns? ·|greenhouse/i);
  await expect(row(other.session).locator("time")).toHaveCount(0);
  await expect(row(server.session)).toHaveCount(0);
  await expect(
    invoke(page, "stop_cli_session", { source: id, host: null, session: server.session, server: server.pid }),
  ).rejects.toThrow("changed or stopped");
  await search.fill("greenhouse");
  await expect(panel.getByRole("status")).toHaveText("No matching sessions.");
  await search.fill(other.session);
  await expect(row(other.session)).toBeVisible();
  await search.press("Enter");
  await expect(panel).toHaveCount(0);
  await expect(chat(page)).not.toHaveAttribute("data-thread", id);
  await expect(prompts(page)).toHaveText([/Read the unpublished greenhouse prices/]);
  await expect(replies(page)).toHaveText([/The greenhouse list is ready/]);
  const resumed = await picker(page, "/resume");
  await resumed.panel.getByText("All workspaces", { exact: true }).click();
  await expect(resumed.panel.getByRole("status")).toHaveText("No saved sessions.");
  await page.keyboard.press("Escape");
  const running = await picker(page, "/attach");
  await expect(running.row(server.session)).toBeVisible();
  await expect(running.row(other.session)).toHaveCount(0);
  await running.row(server.session).press("Enter");
  await expect(running.panel).toHaveCount(0);
  await expect(chat(page)).toHaveAttribute("data-thread", id);
  await expect(prompts(page)).toHaveText([/Keep the original conversation/]);
  const stored = JSON.stringify(readIndex(shared.home));
  for (const marker of [server.session, other.session, privateTitle, privatePrompt])
    expect(stored.includes(marker)).toBe(false);
  expect(shared.model.requests).toHaveLength(2);
});

test("/resume excludes the current conversation and /attach excludes stopped and current servers", async ({
  shared,
}) => {
  const { page, server, id } = await openSource(shared);
  const resumed = await picker(page, "/resume");
  await expect(resumed.panel.getByRole("status")).toHaveText("No saved sessions.");
  server.terminal.prompt("/resume ");
  await expect.poll(server.terminal.screen).toContain("No matching sessions.");
  server.terminal.key("Esc");
  await expect(resumed.panel.getByText("Current workspace", { exact: true })).toBeVisible();
  await expect(resumed.row(server.session)).toHaveCount(0);
  await resumed.panel.getByText("All workspaces", { exact: true }).click();
  await expect(resumed.panel.getByRole("status")).toHaveText("No saved sessions.");
  await page.keyboard.press("Escape");
  const running = await picker(page, "/attach");
  await expect(running.panel.getByRole("status")).toHaveText("No other session is running.");
  await expect(running.row(server.session)).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(chat(page)).toHaveAttribute("data-thread", id);
  await expect(prompts(page)).toHaveText([/Keep the original conversation/]);
  expect(shared.model.requests).toHaveLength(1);
});

test("/resume lists saved conversations by workspace, age and turns and Enter reopens the selected one", async ({
  shared,
}) => {
  const { model, cwd, home } = shared;
  const other = join(home, "other project");
  mkdirSync(other);
  const saved: string[] = [];
  for (const [directory, title] of [
    [cwd, "Local orchid notes"],
    [other, "Other orchid notes"],
  ] as const) {
    shared.startCLI({ title, directory });
    const archived = await shared.attach();
    saved.push(archived.session);
    for (let turn = 1; turn <= 2; turn++) {
      model.replies.push({ text: "Orchid detail " + turn + "." });
      archived.terminal.prompt(title + " turn " + turn + ".");
      await expect.poll(() => archived.observer.lines.filter((line) => line.turn === "end")).toHaveLength(turn);
    }
    await shared.stopServer();
  }
  const { page, server, id } = await openSource(shared);
  server.terminal.prompt("/resume ");
  await expect.poll(server.terminal.screen).toContain("Current workspace");
  await expect.poll(server.terminal.screen).toContain("Local orchid notes");
  await expect.poll(server.terminal.screen).toContain("2 turns");
  server.terminal.key("Tab");
  await expect.poll(server.terminal.screen).toContain("Other orchid notes");
  server.terminal.key("Esc");
  const { panel, search, row } = await picker(page, "/resume");
  const local = row(saved[0]!);
  const remote = row(saved[1]!);
  await expect(local).toContainText("Local orchid notes");
  await expect(local).toContainText(cwd);
  await expect(local).toContainText("2 turns");
  await expect(local).toContainText(/now|\d+m/);
  await expect(remote).toHaveCount(0);
  await expect(row(server.session)).toHaveCount(0);
  await search.press("Tab");
  await expect(remote).toBeVisible();
  await search.press("Shift+Tab");
  await expect(remote).toHaveCount(0);
  await panel.getByText("All workspaces", { exact: true }).click();
  await expect(remote).toContainText("Other orchid notes");
  await expect(remote).toContainText(other);
  await expect(local).toBeVisible();
  await capture(page, "resume-saved");
  const { violations } = await new AxeBuilder({ page }).include('[role="dialog"]').setLegacyMode().analyze();
  expect(violations).toEqual([]);
  await search.fill("missing session");
  await expect(panel.getByRole("status")).toHaveText("No matching sessions.");
  await search.fill("orchid other");
  await expect(local).toHaveCount(0);
  await expect(remote).toBeVisible();
  await search.press("Enter");
  await expect(panel).toHaveCount(0);
  await expect(chat(page)).not.toHaveAttribute("data-thread", id);
  await expect(prompts(page)).toHaveText([/Other orchid notes turn 1/, /Other orchid notes turn 2/]);
  await expect(replies(page)).toHaveText([/Orchid detail 1/, /Orchid detail 2/]);
  const selected = await chat(page).getAttribute("data-thread");
  await expect.poll(() => readIndex(home).findLast((row) => row.id === selected)?.agent_session).toBe(saved[1]);
  expect(model.requests).toHaveLength(5);
  const active = await picker(page, "/attach");
  await expect(active.row(server.session)).toBeVisible();
  await expect(active.row(saved[0]!)).toHaveCount(0);
  await expect(active.row(saved[1]!)).toHaveCount(0);
  await active.search.press("Enter");
  await expect(active.panel).toHaveCount(0);
  await expect(chat(page)).toHaveAttribute("data-thread", id);
  await expect(prompts(page)).toHaveText([/Keep the original conversation/]);
});

test("PKEY-32: /resume previews, renames, deletes and filters saved sessions by branch", async ({ shared }) => {
  const { model, cwd, home } = shared;
  const branch = (name: string) => writeFileSync(join(cwd, ".git", "HEAD"), "ref: refs/heads/" + name + "\n");
  execFileSync("git", ["init", "-q"], { cwd });
  const saved: string[] = [];
  for (const [on, title] of [
    ["harvest", "Orchid ledger"],
    ["winter", "Pear cellar"],
    ["winter", "Plum cellar"],
  ] as const) {
    branch(on);
    shared.startCLI({ title });
    const archived = await shared.attach();
    saved.push(archived.session);
    model.replies.push({ text: "Counted the " + title + "." });
    archived.terminal.prompt("Count the " + title + ".");
    await expect.poll(() => archived.observer.lines.filter((line) => line.turn === "end")).toHaveLength(1);
    await shared.stopServer();
  }
  const [ledger, pears, plums] = saved as [string, string, string];
  const { page, server } = await openSource(shared);
  const { panel, search, row } = await picker(page, "/resume");
  const key = (value: string) => page.keyboard.press(value);
  const preview = panel.getByRole("region", { name: "Session preview" });
  await expect(row(ledger)).toContainText("harvest");
  await expect(row(pears)).toContainText("winter");
  const only = panel.getByRole("checkbox", { name: "Only winter" });
  await expect(only).not.toBeChecked();
  await expect(search).toBeFocused();
  await key("Control+b");
  await expect(only).toBeChecked();
  await expect(row(ledger)).toHaveCount(0);
  await expect(row(pears)).toBeVisible();
  await only.click();
  await expect(row(ledger)).toBeVisible();
  await search.focus();
  const scope = (name: string) => panel.getByRole("tab", { name });
  await key("Control+a");
  await expect(scope("All workspaces")).toHaveAttribute("aria-selected", "true");
  await key("Control+a");
  await expect(scope("Current workspace")).toHaveAttribute("aria-selected", "true");

  // The newest session is the first row.
  await key("Space");
  await expect(search).toHaveValue("");
  await expect(preview).toContainText("You: Count the Plum cellar.");
  await expect(preview).toContainText("Agent: Counted the Plum cellar.");
  await key("ArrowDown");
  await expect(preview).toContainText("Count the Pear cellar.");
  await capture(page, "resume-preview");
  await key("Escape");
  await expect(preview).toHaveCount(0);
  await key("Control+p");
  await expect(preview).toBeVisible();
  await key("Control+p");
  await expect(preview).toHaveCount(0);

  await key("Control+r");
  const name = panel.getByRole("textbox", { name: "Session name" });
  await expect(name).toHaveValue("Pear cellar");
  await key("Escape");
  await expect(name).toHaveCount(0);
  await expect(search).toBeFocused();
  await key("Control+r");
  await name.fill("Winter pears");
  await name.press("Enter");
  await expect(row(pears)).toContainText("Winter pears");
  await expect(search).toBeFocused();
  server.terminal.prompt("/resume ");
  await expect.poll(server.terminal.screen).toContain("Winter pears");
  server.terminal.key("Esc");

  const file = (session: string) => join(home, ".agents", "sessions", session + ".jsonl");
  await search.fill("pears");
  await expect(panel.getByRole("listitem")).toHaveCount(1);
  await key("Control+d");
  await expect(panel.getByRole("status")).toContainText("Any other key keeps it");
  await key("x");
  await expect(search).toHaveValue("pears");
  await key("d");
  await expect(search).toHaveValue("pearsd");
  expect(existsSync(file(pears))).toBe(true);
  await search.fill("pears");
  await key("Control+d");
  await key("d");
  await expect(row(pears)).toHaveCount(0);
  await expect.poll(() => existsSync(file(pears))).toBe(false);
  await search.fill("");
  await row(plums).hover();
  await panel.getByRole("button", { name: "Delete Plum cellar", exact: true }).click();
  await panel.getByRole("button", { name: "Confirm delete Plum cellar", exact: true }).click();
  await expect(row(plums)).toHaveCount(0);
  expect(saved.map((session) => existsSync(file(session)))).toEqual([true, false, false]);
  const { violations } = await new AxeBuilder({ page }).include('[role="dialog"]').setLegacyMode().analyze();
  expect(violations).toEqual([]);
  await search.press("Enter");
  await expect(panel).toHaveCount(0);
  await expect(prompts(page)).toHaveText([/Count the Orchid ledger/]);
});

test("PKEY-17: /env edits the typing terminal's saved names and returns its selected destination", async ({
  shared,
}) => {
  test.skip(process.platform === "win32", "The fake Tailscale executable uses sh");
  writeFileSync(join(shared.home, "bin", "tailscale"), "#!/bin/sh\nexit 1\n", { mode: 0o755 });
  const { server } = await openSource(shared);
  const local = server.terminal;
  const settings = () =>
    JSON.parse(readFileSync(join(shared.home, ".agents", "settings.json"), "utf8")).environments ?? [];
  const type = (terminal: typeof local, text: string) => {
    for (const char of text) terminal.send({ input: { type: "key", char, mods: 0, state: 0, kind: "press" } });
  };
  local.prompt("/env ");
  await expect.poll(local.screen).toContain("Add environment");
  local.key("Enter");
  local.key("Down");
  local.key("Enter");
  await expect.poll(local.screen).toContain("New environment");
  type(local, "orchard");
  local.key("Enter");
  await expect.poll(settings).toEqual(["orchard"]);
  type(local, "d");
  await expect.poll(local.screen).toContain("d again removes orchard");
  local.key("Up");
  await expect
    .poll(() => local.screen().slice(local.screen().lastIndexOf("d again removes orchard")))
    .toContain("esc close");
  local.key("Down");
  type(local, "d");
  await expect.poll(() => local.screen().split("d again removes orchard").length).toBe(3);
  expect(settings()).toEqual(["orchard"]);
  type(local, "d");
  await expect.poll(settings).toEqual([]);
  local.key("Esc");

  // A second terminal is attached to the same server, but has its own saved names.
  const remote = server.handshake({
    size: [120, 40],
    environment: "apples",
    environments: ["local", "apples", "pears"],
    saved: ["pears"],
  });
  await expect.poll(remote.screen).not.toBe("");
  remote.prompt("/env ");
  await expect.poll(remote.screen).toContain("pears");
  remote.key("Down");
  remote.key("Enter");
  remote.key("Down");
  type(remote, "d");
  await expect.poll(remote.screen).toContain("d again removes pears");
  type(remote, "d");
  await expect.poll(() => remote.lines.some((line) => "forget" in line && line.forget === "pears")).toBe(true);
  expect(local.lines.some((line) => "forget" in line)).toBe(false);
  expect(settings()).toEqual([]);
  remote.send({ place: { environment: "apples", environments: ["local", "apples"], saved: [] } });
  remote.key("Up");
  remote.key("Enter");
  await expect.poll(() => remote.lines.some((line) => "switch" in line && line.switch === "local")).toBe(true);
  expect(server.history()).toHaveLength(2);
});
