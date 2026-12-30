import { byAttention, unfold } from "./sidebar-helpers";
import type { Page } from "@playwright/test";
import { copyFileSync, existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { readIndex } from "./app";
import { expect, test, transcriptOf } from "./serve-fixture";
import {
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
