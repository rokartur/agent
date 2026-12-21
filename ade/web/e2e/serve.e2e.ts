import type { Page } from "@playwright/test";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { enableThreadWindows, invoke, poppedTab, readIndex, withPopup } from "./app";
import { expect, findExisting, openExisting, test, transcriptOf } from "./serve-fixture";
import { paintedTheme } from "./theme";
import { checkQuestionLayout } from "./serve-question";
// An append exposes duplicate execution as an extra line on disk.
const append = { id: "append", name: "Bash", input: { command: "echo approved >> receipt.txt" } };
const question = {
  id: "colour",
  name: "AskUserQuestion",
  input: {
    questions: [
      {
        question: "Which colour?",
        header: "Colour",
        options: [
          { label: "Red", description: "warm" },
          { label: "Blue", description: "cold" },
        ],
      },
    ],
  },
};
const allow = { outcome: { outcome: "selected", optionId: "allow_once" } };
const chat = (page: Page) => page.getByTestId("chat");
const message = (page: Page) => chat(page).getByRole("textbox", { name: "Message", exact: true });
const sent = (page: Page) => chat(page).locator('[data-row="user"]');
const replies = (page: Page) => chat(page).locator('[data-row="text"]');

/** T3 shows only the final reply until a finished turn's work is opened. */
async function showWork(page: Page) {
  const head = chat(page)
    .locator('[data-row="footer"]')
    .getByRole("button", { name: /^Worked for / })
    .first();
  await expect(head).toHaveAttribute("aria-expanded", "false");
  await head.click();
  await expect(head).toHaveAttribute("aria-expanded", "true");
}
async function prompt(page: Page, text: string) {
  await message(page).fill(text);
  await message(page).press("Enter");
}

async function startProject(page: Page, folder: string) {
  await chat(page).getByRole("button", { name: "Add project" }).click();
  const project = page.getByRole("dialog", { name: "Add project" });
  await expect(project).toBeVisible();
  await project.getByRole("option", { name: /^Local folder\b/ }).click();
  const path = project.getByRole("combobox", { name: /^Enter path/ });
  await path.fill(folder);
  await expect(project.getByRole("button", { name: /^Add \(/ })).toBeEnabled();
  await path.press("Enter");
  await expect(project).toHaveCount(0);
  await expect(message(page)).toBeVisible();
}

test("a new project session streams, asks before writing, and reattaches to the same agent serve after quit", async ({
  shared,
}) => {
  const { model, home, cwd } = shared;
  const file = join(cwd, "receipt.txt");
  const release = model.pause({ text: "Preparing the receipt.", tool: append });
  model.replies.push({ text: "Receipt written." }, { text: "Continued." });
  const first = await shared.open();
  await startProject(first.page, cwd);
  const id = await chat(first.page).getAttribute("data-thread");
  const { observer, session, terminal: original, history } = await shared.attach();
  await prompt(first.page, "Make a receipt.");
  await expect(replies(first.page)).toHaveText([/Preparing the receipt\./]);
  const approve = chat(first.page).getByRole("button", { name: "Allow once" });
  await expect(approve).toHaveCount(0);
  await original.disconnect();
  const { terminal, session: rejoined } = await shared.attach();
  expect(rejoined).toBe(session);
  await expect.poll(terminal.screen).toContain("Make a receipt.");
  release();
  await expect(approve).toBeVisible();
  await expect
    .poll(() => invoke(first.page, "activity"))
    .toContainEqual(expect.objectContaining({ id, kind: "needs_you", unread: true }));
  await first.page.getByRole("button", { name: "Notifications, 1 waiting" }).click();
  await first.page.getByRole("button", { name: "Show activity" }).click();
  const activity = first.page.getByRole("region", { name: "Activity" });
  await expect(activity.getByRole("list", { name: "Activity list" })).toContainText("Needs you");
  await expect(activity.getByRole("button", { name: "Mark all read" })).toBeDisabled();
  await activity.getByRole("button", { name: "Done" }).click();
  await expect(approve).toBeVisible();
  expect(existsSync(file)).toBe(false);
  await approve.click();
  await expect(replies(first.page)).toHaveText([/Receipt written\./]);
  await showWork(first.page);
  await expect(replies(first.page)).toHaveText([/Preparing the receipt\./, /Receipt written\./]);
  await expect(approve).toHaveCount(0);
  expect(readFileSync(file, "utf8").trim()).toBe("approved");
  await expect.poll(() => readIndex(home).findLast((record) => record.id === id)?.agent_session).toBe(session);
  await expect
    .poll(() => invoke(first.page, "activity"))
    .toContainEqual(expect.objectContaining({ id, kind: "finished", unread: false, reply: "Receipt written." }));
  await first.quit();

  // A turn started in the terminal while the app was closed cannot have come from ADE's local log.
  terminal.prompt("Keep working after quit.");
  await expect.poll(() => observer.lines.filter((line) => line.turn === "end")).toHaveLength(2);
  const next = await shared.open();
  await expect(chat(next.page)).toHaveAttribute("data-thread", id!);
  await expect(sent(next.page)).toHaveText([/Make a receipt\./, /Keep working after quit\./]);
  await expect(replies(next.page)).toHaveText([/Receipt written\./, /Continued\./]);
  await showWork(next.page);
  await expect(replies(next.page)).toHaveText([/Preparing the receipt\./, /Receipt written\./, /Continued\./]);
  await expect
    .poll(() => invoke(next.page, "activity"))
    .toContainEqual(expect.objectContaining({ id, kind: "finished", reply: "Continued." }));
  await expect(chat(next.page).getByRole("button", { name: "Allow once" })).toHaveCount(0);
  expect(readFileSync(file, "utf8").trim()).toBe("approved");
  expect(
    history().filter((entry) => entry.role === "user" && JSON.stringify(entry.content).includes("Make a receipt.")),
  ).toHaveLength(1);
  expect(model.requests).toHaveLength(3);
  expect(observer.lines.filter((line) => line.resolved)).toHaveLength(1);
});

test("SES-01: an answer in the TUI closes the GUI question once, and a late answer cannot override it", async ({
  shared,
}) => {
  const { model } = shared;
  model.replies.push({ tool: question }, { text: "Answer received." });
  const { page } = await shared.open();
  await startProject(page, shared.cwd);
  const { terminal, observer } = await shared.attach();
  await prompt(page, "Pick a colour.");
  const form = chat(page).getByRole("group", { name: "Which colour?" });
  await expect(form).toBeVisible();
  await expect(chat(page).locator('[data-row="question"]')).toHaveText("Input requested");
  await expect(chat(page).locator('[data-row="tools"]')).toHaveCount(0);
  await expect(form.getByRole("button", { name: "Blue" })).toBeVisible();
  await expect.poll(terminal.screen).toContain("Which colour?");
  const request = observer.lines.find((line) => line.request)?.request;
  expect(request?.method).toBe("elicitation/create");
  terminal.key("Down");
  terminal.key("Enter");
  await expect(form).toHaveCount(0);
  await expect.poll(() => observer.lines.filter((line) => line.resolved)).toHaveLength(1);
  observer.send({ answer: { id: request!.id, result: { action: "accept", content: { q0: "Red" } } } });
  await expect(replies(page)).toHaveText([/Answer received\./]);
  await expect(chat(page).locator('[data-row="question"]')).toHaveCount(1);
  await expect(chat(page).locator('[data-row="question"]')).not.toContainText("Input requested");
  expect(model.requests).toHaveLength(2);
  expect(model.requests[1]!.messages.at(-1)?.content).toContainEqual(
    expect.objectContaining({
      type: "tool_result",
      tool_use_id: question.id,
      content: expect.stringContaining('"Which colour?"="Blue"'),
    }),
  );
  expect(observer.lines.filter((line) => line.resolved).map((line) => line.resolved)).toEqual([request!.id]);

  // Reverse the direction. Both questions use the same schema and text, but have distinct request ids.
  model.replies.push({ tool: { ...question, id: "colour-again" } }, { text: "Second answer received." });
  terminal.prompt("Ask me again.");
  await expect(form).toBeVisible();
  await expect.poll(() => observer.lines.filter((line) => line.request)).toHaveLength(2);
  const second = observer.lines.findLast((line) => line.request)!.request!;
  expect(second.id).not.toBe(request!.id);
  observer.send({ answer: { id: request!.id, result: { action: "accept", content: { q0: "Blue" } } } });
  const red = form.getByRole("button", { name: "Red" });
  await expect(red).toHaveAttribute("aria-pressed", "false");
  await expect(form.getByRole("button", { name: "Blue" })).toHaveAttribute("aria-pressed", "false");
  await red.click();
  await expect(form).toHaveCount(0);
  await expect(replies(page)).toHaveText([/Answer received\./, /Second answer received\./]);
  await expect.poll(terminal.screen).toContain("Second answer received.");
  expect(model.requests).toHaveLength(4);
  expect(model.requests[3]!.messages.at(-1)?.content).toContainEqual(
    expect.objectContaining({
      type: "tool_result",
      tool_use_id: "colour-again",
      content: expect.stringContaining('"Which colour?"="Red"'),
    }),
  );
  expect(observer.lines.filter((line) => line.resolved).map((line) => line.resolved)).toEqual([request!.id, second.id]);
});

test("a terminal session opens in the GUI, rejects a write, and keeps streaming past a window restart", async ({
  shared,
}) => {
  const { model, cwd, home } = shared;
  model.replies.push({ text: "Terminal ready." }, { tool: append });
  const release = model.pause({ text: "Working without the window." });
  model.replies.push({ text: "Back again." });
  shared.startCLI();
  const { terminal, observer, session, pid, watch, history } = await shared.attach();
  terminal.prompt("Start in the terminal.");
  await expect.poll(() => observer.lines.filter((line) => line.turn === "end")).toHaveLength(1);

  const first = await shared.open();
  const page = first.page;
  await openExisting(page, session, "Running");
  await expect(sent(page)).toHaveText([/Start in the terminal\./]);
  await expect(replies(page)).toHaveText([/Terminal ready\./]);
  const id = await chat(page).getAttribute("data-thread");
  terminal.prompt("Try to write.");
  await expect(sent(page)).toHaveText([/Start in the terminal\./, /Try to write\./]);
  await chat(page).getByRole("button", { name: "Reject", exact: true }).click();
  await expect
    .poll(() => observer.lines.filter((line) => line.turn === "end").map((line) => line.stopReason))
    .toEqual(["end_turn", "cancelled"]);
  expect(history().at(-1)?.content).toContainEqual(
    expect.objectContaining({ type: "tool_result", tool_use_id: append.id, is_error: true }),
  );
  expect(existsSync(join(cwd, "receipt.txt"))).toBe(false);

  terminal.prompt("Continue while detached.");
  await expect(replies(page).last()).toContainText("Working without the window.");
  await message(page).fill("An unsent thought");
  await expect.poll(() => readIndex(home).findLast((record) => record.id === id)?.draft).toBe("An unsent thought");
  await first.quit();
  await observer.disconnect();
  const seq = observer.lines.findLast((line) => line.seq !== undefined)?.seq;
  expect(seq).toBeDefined();
  release();
  const resumed = await watch({ server: pid, seq: seq! });
  expect(resumed.lines.find((line) => line.session)).toMatchObject({ session, replay: false });
  await expect.poll(() => resumed.lines.filter((line) => line.turn === "end")).toHaveLength(1);
  const events = [...observer.lines, ...resumed.lines].filter((line) => line.seq !== undefined);
  expect(events.map((line) => line.seq)).toEqual(events.map((_, n) => events[0]!.seq! + n));
  const replay = await watch({ server: pid + 1, seq: seq! });
  expect(replay.lines.find((line) => line.session)).toMatchObject({ session, replay: true });
  expect(replay.lines.filter((line) => line.seq !== undefined)).toEqual(events);
  const next = await shared.open();
  await expect(chat(next.page)).toHaveAttribute("data-thread", id!);
  await expect(message(next.page)).toHaveValue("An unsent thought");
  await expect(sent(next.page)).toHaveText([/Start in the terminal\./, /Try to write\./, /Continue while detached\./]);
  await expect(replies(next.page)).toHaveText([/Terminal ready\./, /Working without the window\./]);
  await prompt(next.page, "Continue in the window.");
  await expect(replies(next.page).last()).toContainText("Back again.");
  await expect.poll(terminal.screen).toContain("Continue in the window.");
  expect(JSON.stringify(history())).not.toContain("An unsent thought");
  expect(model.requests).toHaveLength(4);
  expect(model.received("An unsent thought")).toBe(false);
});

test("the open window resumes from its own cursor and receives a permission requested while offline", async ({
  shared,
}) => {
  const { model, cwd } = shared;
  model.replies.push({ text: "Ready." });
  const release = model.pause({ text: "Checking the receipt.", tool: append });
  model.replies.push({ text: "Checked." });
  shared.startCLI();
  const { terminal, observer, session, relayWindow, pid, managed } = await shared.attach();
  const generation = (await managed()).lines[0]!.generation;
  expect(generation).toEqual(expect.any(Number));
  terminal.prompt("Open a session.");
  await expect.poll(() => observer.lines.some((line) => line.turn === "end")).toBe(true);
  const relay = await relayWindow();
  const { page } = await shared.open();
  await openExisting(page, session, "Running");
  await expect(replies(page)).toHaveText([/Ready\./]);
  await prompt(page, "Check the receipt.");
  await expect(replies(page)).toHaveText([/Ready\./, /Checking the receipt\./]);
  await message(page).fill("Pending local note");
  const seq = observer.lines.findLast((line) => line.seq !== undefined)?.seq;
  expect(seq).toBeDefined();
  relay.drop();
  await expect.poll(() => relay.greetings).toHaveLength(2);
  expect(relay.greetings[1]!.resume).toEqual({ server: pid, seq, generation });
  release();
  await expect.poll(() => observer.lines.filter((line) => line.request)).toHaveLength(1);
  const approve = chat(page).getByRole("button", { name: "Allow once" });
  await expect(approve).toHaveCount(0);
  expect(existsSync(join(cwd, "receipt.txt"))).toBe(false);
  relay.resume();
  await expect(approve).toBeVisible();
  await expect(message(page)).toHaveValue("Pending local note");
  await approve.click();
  await expect(sent(page)).toHaveText([/Open a session\./, /Check the receipt\./]);
  await showWork(page);
  await expect(replies(page)).toHaveText([/Ready\./, /Checking the receipt\./, /Checked\./]);
  await expect(approve).toHaveCount(0);
  await expect(message(page)).toHaveValue("Pending local note");
  expect(observer.lines.filter((line) => line.resolved)).toHaveLength(1);
  expect(readFileSync(join(cwd, "receipt.txt"), "utf8").trim()).toBe("approved");
  expect(model.requests).toHaveLength(3);
});

test("the CLI picker rejects a stale row and drops a stopped server without any prompts", async ({ shared }) => {
  shared.startCLI();
  const { session, pid, history } = await shared.attach();
  const { page } = await shared.open();
  const { dialog, row } = await findExisting(page, session, "Running");
  await shared.stopServer();
  expect(existsSync(join(shared.home, ".agents", "serve", pid + ".sock"))).toBe(false);
  const path = join(shared.home, ".agents", "sessions", session + ".jsonl");
  if (existsSync(path)) expect(history()).toEqual([]);
  await row.click();
  await expect(dialog.getByRole("alert")).toContainText("no longer on the selected host");
  await dialog.getByRole("button", { name: "Refresh" }).click();
  await expect(row).toHaveCount(0);
  await expect(dialog.getByRole("alert")).toHaveCount(0);
  await expect.poll(() => invoke(page, "cli_sessions", { host: null })).toEqual([]);
  expect(readIndex(shared.home).some((record) => record.agent_session === session)).toBe(false);
  expect(shared.model.requests).toHaveLength(0);
});

test("the GUI reopens a saved CLI session on disk without sending the original prompt again", async ({ shared }) => {
  shared.model.replies.push({ text: "Remembered." }, { text: "The original answer." });
  shared.startCLI();
  const { terminal, observer, session, history } = await shared.attach();
  terminal.prompt("Remember this.");
  await expect.poll(() => observer.lines.some((line) => line.turn === "end")).toBe(true);
  const { page } = await shared.open();
  const { dialog, row } = await findExisting(page, session, "Running");
  const stored = history();
  expect(JSON.stringify(stored)).toContain("Remember this.");
  await shared.stopServer();
  await dialog.getByRole("button", { name: "Refresh" }).click();
  await expect(row).toContainText("Saved");
  await expect(row).toHaveCount(1);
  expect(history()).toEqual(stored);
  await row.click();
  await expect(dialog).toHaveCount(0);
  const reopened = await shared.attach();
  expect(reopened.session).toBe(session);
  await expect(sent(page)).toHaveText([/Remember this\./]);
  await expect(replies(page)).toHaveText([/Remembered\./]);
  expect(shared.model.requests).toHaveLength(1);
  await prompt(page, "What did you remember?");
  await expect(replies(page)).toHaveText([/Remembered\./, /The original answer\./]);
  await expect.poll(reopened.terminal.screen).toContain("What did you remember?");
  expect(shared.model.requests).toHaveLength(2);
  expect(JSON.stringify(shared.model.requests[1]!.messages)).toContain("Remember this.");
});

test("Steer joins the current turn after the tool, Queue starts the next turn, and a late steer keeps its draft", async ({
  shared,
}) => {
  const { model, home, cwd } = shared;
  const steering = "Use a short signature.";
  const queued = "List the receipts afterwards.";
  const rejected = "This should stay here.";
  const release = model.pause({ text: "Starting a receipt.", tool: append });
  model.replies.push({ text: "Signed." }, { text: "One receipt." });
  const first = await shared.open();
  const { page } = first;
  await startProject(page, cwd);
  const id = await chat(page).getAttribute("data-thread");
  const { observer, terminal, history, watch } = await shared.attach();
  await prompt(page, "Write a receipt.");
  await expect(replies(page)).toHaveText([/Starting a receipt\./]);
  const steer = chat(page).getByRole("button", { name: "Steer", exact: true });
  const queue = chat(page).getByRole("button", { name: "Queue", exact: true });
  await message(page).fill(steering);
  await expect(steer).toBeEnabled();
  await steer.click();
  await expect(message(page)).toHaveValue("");
  await expect.poll(terminal.screen).toContain(steering);
  await message(page).fill(queued);
  await expect(queue).toBeEnabled();
  await queue.click();
  await expect(message(page)).toHaveValue("");
  await expect.poll(terminal.screen).toContain(queued);
  await message(page).fill(rejected);
  await steer.click();
  await expect(chat(page).getByRole("alert")).toContainText("A message is already waiting");
  await expect(message(page)).toHaveValue(rejected);
  expect(model.requests).toHaveLength(1);
  expect(existsSync(join(cwd, "receipt.txt"))).toBe(false);
  release();
  const allowOnce = chat(page).getByRole("button", { name: "Allow once" });
  await expect(allowOnce).toBeVisible();
  await allowOnce.click();
  await showWork(page);
  await expect(replies(page)).toHaveText([/Starting a receipt\./, /Signed\./, /One receipt\./]);
  const note = (window: Page) => chat(window).getByText("Steered: " + steering, { exact: true });
  await expect(note(page)).toHaveCount(1);
  await expect.poll(() => observer.lines.filter((line) => line.turn === "end")).toHaveLength(2);
  const turns = (lines: typeof observer.lines) => lines.map((line) => line.turn ?? line.steered).filter(Boolean);
  expect(turns(observer.lines)).toEqual(["start", steering, "end", "start", "end"]);
  expect(turns((await watch()).lines)).toEqual(turns(observer.lines));
  expect(model.requests).toHaveLength(3);
  const followup = JSON.stringify(model.requests[1]!.messages.at(-1)?.content);
  expect(followup).toContain(steering);
  expect(followup).toContain("tool_result");
  expect(followup).not.toContain(queued);
  expect(JSON.stringify(model.requests[2]!.messages.at(-1)?.content)).toContain(queued);
  await expect(message(page)).toHaveValue(rejected);
  await expect.poll(() => readIndex(home).findLast((record) => record.id === id)?.draft).toBe(rejected);
  await first.quit();
  await shared.stopServer();
  expect(readFileSync(join(cwd, "receipt.txt"), "utf8").trim()).toBe("approved");
  const stored = JSON.stringify(history());
  expect(stored.split(steering)).toHaveLength(2);
  expect(stored.split(queued)).toHaveLength(2);
  expect(stored.indexOf(steering)).toBeLessThan(stored.indexOf(queued));
  expect(stored).not.toContain(rejected);
  expect(model.received(rejected)).toBe(false);

  const reopened = await shared.open();
  await expect(chat(reopened.page)).toHaveAttribute("data-thread", id!);
  await expect(sent(reopened.page)).toHaveText([/Write a receipt\./, /List the receipts afterwards\./]);
  await expect(note(reopened.page)).toHaveCount(1);
  await expect(message(reopened.page)).toHaveValue(rejected);
  expect(model.requests).toHaveLength(3);
  expect(readFileSync(join(cwd, "receipt.txt"), "utf8").trim()).toBe("approved");
});

test("switching model keeps context, and rewind restores files without overwriting later edits", async ({ shared }) => {
  const { cwd, model } = shared;
  const file = join(cwd, "receipt.txt");
  const edited = join(cwd, "edited.txt");
  writeFileSync(file, "header\n");
  writeFileSync(edited, "original\n");
  const write = { ...append, input: { command: "echo approved >> receipt.txt && echo generated >> edited.txt" } };
  model.replies.push({ text: "Initial context." }, { tool: write }, { text: "Appended." }, { text: "After rewind." });
  const { page } = await shared.open();
  await startProject(page, cwd);
  const { terminal, observer, session, watch } = await shared.attach();
  terminal.prompt("Keep this context.");
  await expect(replies(page)).toHaveText([/Initial context\./]);
  await chat(page).getByRole("button", { name: "Model: fixture/first" }).click();
  await page.getByRole("menuitemradio", { name: "fixture/second" }).click();
  await expect(chat(page).getByRole("button", { name: "Model: fixture/second" })).toBeVisible();
  expect(model.requests).toHaveLength(1);
  await prompt(page, "Append to both files.");
  await chat(page).getByRole("button", { name: "Allow once" }).click();
  await expect(replies(page)).toHaveText([/Initial context\./, /Appended\./]);
  expect(model.requests.map((request) => request.model)).toEqual(["first", "second", "second"]);
  expect(JSON.stringify(model.requests[1]!.messages)).toContain("Keep this context.");
  expect(readFileSync(file, "utf8").trim().split(/\r?\n/)).toEqual(["header", "approved"]);
  expect(readFileSync(edited, "utf8")).toContain("generated");
  writeFileSync(edited, "user edit\n");
  const rewind = async () => {
    const row = sent(page).last();
    await row.hover();
    await row.getByRole("button", { name: "Rewind to here" }).click();
    return page.getByRole("dialog", { name: "Rewind session" });
  };
  await (await rewind()).getByRole("button", { name: "Cancel" }).click();
  await expect(sent(page)).toHaveCount(2);
  expect(readFileSync(file, "utf8")).toContain("approved");
  const confirm = await rewind();
  await confirm.getByRole("button", { name: "Rewind conversation and files" }).click();
  await expect(confirm).toHaveCount(0);
  await expect(sent(page)).toHaveText([/Keep this context\./]);
  await expect(message(page)).toHaveValue("Append to both files.");
  await expect.poll(() => observer.lines.filter((line) => line.session === session && line.replay)).toHaveLength(2);
  expect(readFileSync(file, "utf8")).toBe("header\n");
  expect(readFileSync(edited, "utf8")).toBe("user edit\n");
  const history = await watch();
  expect(JSON.stringify(history.lines)).not.toContain("Append to both files.");
  terminal.prompt("Continue after rewind.");
  await expect(replies(page)).toHaveText([/Initial context\./, /After rewind\./]);
  expect(model.requests).toHaveLength(4);
  const context = JSON.stringify(model.requests.at(-1)!.messages);
  expect(context).toContain("Keep this context.");
  expect(context).not.toContain("Append to both files.");
  expect(context).not.toContain("Appended.");
  expect(readFileSync(file, "utf8")).toBe("header\n");
});

test("/history and /help are private panels and a restored draft stays out of the conversation", async ({ shared }) => {
  const { home, model, cwd } = shared;
  const previous = "Personal checklist 7426\nFor the release meeting.";
  const prompts = Array.from({ length: 8 }, (_, index) => "Other session entry " + index);
  const historyPath = join(home, ".agents", "history.jsonl");
  writeFileSync(
    historyPath,
    [...prompts, previous].map((prompt) => JSON.stringify({ prompt, cwd, session: "other" }) + "\n").join(""),
  );
  model.replies.push({ text: "Starting here." }, { text: "Still here." });
  const first = await shared.open();
  const { page } = first;
  await startProject(page, cwd);
  const id = (await chat(page).getAttribute("data-thread"))!;
  const { observer, watch, terminal, history } = await shared.attach();
  await prompt(page, "Current thread.");
  await expect(replies(page)).toHaveText([/Starting here\./]);
  await expect.poll(() => observer.lines.some((line) => line.turn === "end")).toBe(true);
  // The server publishes the automatic title independently after the turn ends.
  const titled = () =>
    observer.lines.some(
      (line) => line.update?.sessionUpdate === "session_info_update" && line.update.title === "project｜Shared window",
    );
  await expect.poll(titled).toBe(true);
  const events = () => observer.lines.filter((line) => line.seq !== undefined);
  const before = events();
  const original = history();
  const input = message(page);
  const labels: string[] = [];
  async function panel(command: string) {
    await input.click();
    await input.pressSequentially(command);
    const option = page.getByRole("listbox", { name: "Commands" }).getByRole("option", { selected: true });
    await expect(option).toContainText(command);
    labels.push((await option.innerText()).split(/\s+/)[0]);
    await input.press("Tab");
    await expect(input).toHaveValue(command + " ");
    await input.press("Enter");
    const dialog = page.getByRole("dialog", { name: command, exact: true });
    await expect(dialog).toBeVisible();
    return dialog;
  }
  const choices = await panel("/history");
  const summary = choices.locator("pre");
  await expect(summary).toContainText("Global · 10 matching prompts.");
  const privateEntry = choices.getByRole("button", { name: previous.replace("\n", " ") });
  await expect(privateEntry).toBeVisible();
  await choices.getByRole("button", { name: "Session", exact: true }).click();
  await expect(summary).toContainText("Session · 1 matching prompts.");
  await expect(privateEntry).toHaveCount(0);
  await expect(choices.getByRole("button", { name: "Current thread." })).toBeVisible();
  await choices.getByRole("button", { name: "Global", exact: true }).click();
  const filter = choices.getByRole("searchbox", { name: "Filter choices" });
  await expect(filter).toBeVisible();
  await filter.fill("7426");
  await expect(choices.getByRole("list", { name: "Choices" }).getByRole("button")).toHaveCount(1);
  await privateEntry.click();
  await expect(choices).toHaveCount(0);
  await expect(input).toHaveValue(previous);
  await input.fill("");
  const help = await panel("/help");
  const text = help.locator("pre");
  await expect(text).toContainText(/\d+ commands/);
  await expect(text).toContainText(/\/history\s+Search previous prompts/);
  await expect(text).toContainText(/\/help\s+/);
  const count = (await text.innerText()).split("\n")[0];
  await help.getByRole("button", { name: "Done" }).click();
  await expect(help).toHaveCount(0);
  await expect(input).toHaveValue("");
  expect(events()).toEqual(before);
  expect(history()).toEqual(original);
  expect(model.requests).toHaveLength(1);
  await prompt(page, "Continue normally.");
  await expect(replies(page)).toHaveText([/Starting here\./, /Still here\./]);
  await expect(sent(page)).toHaveText([/Current thread\./, /Continue normally\./]);
  expect(model.requests).toHaveLength(2);
  const replay = await watch();
  const conversation = (await transcriptOf(page, id)).records.filter((record) => record.event.type !== "commands");
  await first.quit();
  const next = await shared.open();
  await expect(chat(next.page)).toHaveAttribute("data-thread", id);
  await expect(message(next.page)).toHaveValue("");
  await expect(sent(next.page)).toHaveText([/Current thread\./, /Continue normally\./]);
  await expect(replies(next.page)).toHaveText([/Starting here\./, /Still here\./]);
  await expect(next.page.getByRole("dialog", { name: /^\/(?:history|help)$/ })).toHaveCount(0);
  const restored = (await transcriptOf(next.page, id)).records.filter((record) => record.event.type !== "commands");
  const logs = [history(), replay.lines, conversation, restored, terminal.screen()].map((log) => JSON.stringify(log));
  expect(model.requests).toHaveLength(2);
  for (const fragment of ["Personal checklist 7426", "matching prompts", count, "/history", "/help"]) {
    expect(model.received(fragment)).toBe(false);
    for (const log of logs) expect(log).not.toContain(fragment);
  }
  expect(labels).toEqual(["/history", "/help"]);
});

test("agent serve accepts a racing approval only once across two independent event connections", async ({ shared }) => {
  shared.model.replies.push({ tool: append }, { text: "Done." });
  shared.startCLI();
  const { terminal, observer, watch } = await shared.attach();
  const second = await watch();
  terminal.prompt("Run exactly once.");
  for (const client of [observer, second]) {
    await expect.poll(() => client.lines.filter((line) => line.request)).toHaveLength(1);
  }
  const id = observer.lines.find((line) => line.request)!.request!.id;
  expect(second.lines.find((line) => line.request)!.request!.id).toBe(id);
  for (const client of [observer, second]) client.send({ answer: { id, result: allow } });
  for (const client of [observer, second]) {
    await expect.poll(() => client.lines.filter((line) => line.turn === "end")).toHaveLength(1);
    expect(client.lines.filter((line) => line.resolved).map((line) => line.resolved)).toEqual([id]);
  }
  expect(readFileSync(join(shared.cwd, "receipt.txt"), "utf8").trim()).toBe("approved");
  expect(shared.model.requests).toHaveLength(2);
});

for (const tool of [append, question]) {
  test(`Stop closes a pending ${tool.name} request once and runs the queued turn`, async ({ shared }) => {
    const { model, cwd } = shared;
    model.replies.push({ tool }, { text: "Queued turn finished." });
    const { page } = await shared.open();
    await startProject(page, cwd);
    const { observer, watch } = await shared.attach();
    const form =
      tool === append
        ? chat(page).getByRole("button", { name: "Allow once" })
        : chat(page).getByRole("group", { name: "Which colour?" });
    await prompt(page, "Ask before proceeding.");
    await expect(form).toBeVisible();
    await expect.poll(() => observer.lines.filter((line) => line.request)).toHaveLength(1);
    const id = observer.lines.find((line) => line.request)!.request!.id;
    const queued = "Continue without the pending action.";
    if (tool === question) await chat(page).getByRole("button", { name: "Write a follow-up" }).click();
    await message(page).fill(queued);
    await chat(page).getByRole("button", { name: "Queue", exact: true }).click();
    await expect(message(page)).toHaveValue("");
    await expect(form).toBeVisible();
    expect(model.requests).toHaveLength(1);
    await chat(page).getByRole("button", { name: "Stop", exact: true }).click();
    await expect(form).toHaveCount(0);
    await expect(replies(page).last()).toContainText("Queued turn finished.");
    await expect.poll(() => observer.lines.filter((line) => line.turn === "end")).toHaveLength(2);
    expect(observer.lines.filter((line) => line.resolved).map((line) => line.resolved)).toEqual([id]);
    for (const client of [observer, await watch()]) {
      expect(client.lines.filter((line) => line.turn).map((line) => line.stopReason ?? line.turn)).toEqual([
        "start",
        "cancelled",
        "start",
        "end_turn",
      ]);
    }
    expect(model.requests).toHaveLength(2);
    expect(JSON.stringify(model.requests[1]!.messages.at(-1)?.content)).toContain(queued);
    const blocks = model.requests[1]!.messages.flatMap(({ content }) => (Array.isArray(content) ? content : []));
    const result =
      tool === append ? { is_error: true } : { is_error: false, content: "User declined to answer questions" };
    expect(blocks.filter((item) => item.type === "tool_result")).toEqual([
      expect.objectContaining({ tool_use_id: tool.id, ...result }),
    ]);
    expect(existsSync(join(cwd, "receipt.txt"))).toBe(false);
  });
}

for (const stage of ["streaming", "asking for permission"]) {
  test(`the fixture can stop a CLI that is still ${stage} without approving a tool`, async ({ shared }) => {
    const release = shared.model.pause({ text: "Preparing to ask.", tool: append });
    if (stage === "asking for permission") release();
    shared.startCLI();
    const { pid, terminal, observer } = await shared.attach();
    terminal.prompt("Check shutdown.");
    try {
      if (stage === "streaming") await expect.poll(terminal.screen).toContain("Preparing to ask.");
      else await expect.poll(() => observer.lines.some((line) => line.request)).toBe(true);
      await shared.stopServer();
    } finally {
      release();
    }
    expect(existsSync(join(shared.cwd, "receipt.txt"))).toBe(false);
    expect(existsSync(join(shared.home, ".agents", "serve", pid + ".sock"))).toBe(false);
  });
}

test("SES-01: the CLI receives several GUI choices in schema order and a typed answer once", async ({ shared }) => {
  const { model } = shared;
  const colours = {
    question: "Which colours?",
    header: "Colours",
    multiSelect: true,
    options: [...question.input.questions[0]!.options, { label: "Green", description: "neutral" }],
  };
  const tool = { ...question, input: { questions: [colours] } };
  model.replies.push({ tool }, { text: "Three colours recorded." });
  const { page } = await shared.open();
  await startProject(page, shared.cwd);
  const { terminal, observer, history } = await shared.attach();
  await prompt(page, "Pick two colours and suggest one more.");
  const form = chat(page).getByRole("region", { name: "Question from the agent" });
  await expect(form).toBeVisible();
  await expect.poll(terminal.screen).toContain(colours.question);
  const group = form.getByRole("group", { name: colours.question });
  const red = group.getByRole("button", { name: "Red" });
  const blue = group.getByRole("button", { name: "Blue" });
  await expect(group.getByRole("button", { pressed: true })).toHaveCount(0);
  await blue.click();
  await red.click();
  const typed = form.getByRole("textbox", { name: "Your own answer" });
  await typed.fill("Violet");
  await expect(group.getByRole("button", { pressed: true })).toHaveCount(2);
  const submit = form.getByRole("button", { name: "Submit answer", exact: true });
  const shots = process.env.ADE_SERVE_SHOTS;
  if (shots) {
    mkdirSync(shots, { recursive: true });
    const cdp = await page.context().newCDPSession(page);
    for (const [width, height] of [
      [720, 620],
      [1100, 780],
      [1440, 900],
    ] as const) {
      await cdp.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 2, mobile: false });
      await expect
        .poll(() => page.evaluate(() => [innerWidth, innerHeight, devicePixelRatio]))
        .toEqual([width, height, 2]);
      await page.mouse.move(width - 1, height - 1);
      for (const scheme of ["light", "dark"] as const) {
        await paintedTheme(page, scheme);
        await expect(submit).toBeInViewport();
        await submit.click({ trial: true });
        await page.mouse.move(width - 1, height - 1);
        await expect(typed).toHaveValue("Violet");
        const banner = form.locator(":scope > div").first();
        await expect(banner).toHaveCSS("margin-left", "22px");
        await expect(banner).toHaveCSS("margin-right", "22px");
        await expect(banner).toHaveCSS("border-top-left-radius", "16px");
        await expect(banner).toHaveCSS("margin-bottom", "-17px");
        await expect(red).toHaveCSS("column-gap", "10px");
        await expect(red.getByText("Red", { exact: true })).toHaveCSS("font-size", "14px");
        await expect(red.getByText("warm", { exact: true })).toHaveCSS("font-size", "11px");
        const path = join(shots, `question-${width}-${scheme}.png`);
        const png = await page.screenshot({ path, scale: "css", animations: "disabled", caret: "hide" });
        expect([png.readUInt32BE(16), png.readUInt32BE(20)]).toEqual([width, height]);
        await checkQuestionLayout(page, form, shots, scheme);
      }
    }
    await cdp.detach();
  }
  expect(observer.lines.filter((line) => line.resolved)).toHaveLength(0);
  expect(model.requests).toHaveLength(1);
  expect(model.received("Violet")).toBe(false);
  await submit.click();
  await expect(form).toHaveCount(0);
  await expect(replies(page).last()).toContainText("Three colours recorded.");
  await expect.poll(() => observer.lines.filter((line) => line.turn === "end")).toHaveLength(1);
  const pending = observer.lines.filter((line) => line.request);
  expect(pending).toHaveLength(1);
  expect(observer.lines.filter((line) => line.resolved).map((line) => line.resolved)).toEqual([
    pending[0]!.request!.id,
  ]);
  expect(model.requests).toHaveLength(2);
  const result = '"Which colours?"="Red, Blue, Violet".';
  for (const messages of [model.requests[1]!.messages, history()]) {
    const blocks = messages.flatMap(({ content }) => (Array.isArray(content) ? content : []));
    expect(blocks.filter((item) => item.type === "tool_result")).toEqual([
      expect.objectContaining({ tool_use_id: tool.id, content: expect.stringContaining(result) }),
    ]);
  }
});

test("WIN-59: an active CLI turn follows the detached chat and returns with one pending approval", async ({
  shared,
}) => {
  const { model, cwd } = shared;
  const release = model.pause({ text: "Preparing the receipt.", tool: append });
  model.replies.push({ text: "Receipt written." });
  const app = await shared.open();
  const { page } = app;
  await startProject(page, cwd);
  const { observer } = await shared.attach();
  await enableThreadWindows(page);
  await prompt(page, "Write a receipt once.");
  await expect(replies(page)).toHaveText([/Preparing the receipt\./]);
  await page.locator('[data-tab="chat"]').click({ button: "right" });
  await page.getByRole("menuitem", { name: "Pop out" }).click();
  const target = await poppedTab(app.port, "chat", 2);
  const approval = (p: Page) => chat(p).getByRole("button", { name: "Allow once", exact: true });
  await withPopup(
    app.port,
    target,
    async (popup) => {
      await expect(replies(popup)).toHaveText([/Preparing the receipt\./]);
      await message(popup).fill("Keep this draft");
      release();
      await expect(approval(popup)).toBeVisible();
      await popup.getByRole("button", { name: "Return to main window", exact: true }).click();
      await expect(approval(page)).toBeVisible();
    },
    false,
  );
  const receipt = join(cwd, "receipt.txt");
  expect(existsSync(receipt)).toBe(false);
  await approval(page).click();
  await expect(replies(page)).toHaveText([/Receipt written\./]);
  await expect(sent(page)).toHaveText([/Write a receipt once\./]);
  await expect(message(page)).toHaveValue("Keep this draft");
  expect(readFileSync(receipt, "utf8").trim()).toBe("approved");
  expect(observer.lines.filter((line) => line.request)).toHaveLength(1);
  expect(observer.lines.filter((line) => line.resolved)).toHaveLength(1);
  expect(model.requests).toHaveLength(2);
});
