import { promisify } from "node:util";
import { execFile, execFileSync } from "node:child_process";
import type { Page } from "@playwright/test";
import { existsSync, mkdirSync, readFileSync, renameSync, unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { enableThreadWindows, freeCliKeys, invoke, poppedTab, readIndex, seedIndex, withPopup } from "./app";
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
  // The thread holds its end or its newest prompt in view until the user scrolls. A head above it that only the script
  // scrolled to is taken away again a frame later, at times between the press and its release.
  await chat(page).getByRole("log", { name: "Thread" }).hover();
  await page.mouse.wheel(0, -10_000);
  await expect(head).toBeInViewport();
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

async function readerPreferences(page: Page, level: "status" | "messages" | "everything") {
  await page.evaluate((level) => {
    const key = "agent.settings.device.v1";
    const newValue = JSON.stringify({
      ...JSON.parse(localStorage.getItem(key) ?? "{}"),
      version: 1,
      screenReaderWindowTitle: true,
      screenReaderAnnouncements: level,
    });
    localStorage.setItem(key, newValue);
    window.dispatchEvent(new StorageEvent("storage", { key, newValue }));
  }, level);
}

test("NAV-04 NAV-05: title, progress, approval and spoken tool detail follow the active turn in zen", async ({
  shared,
}) => {
  const { page } = await shared.open();
  await startProject(page, shared.cwd);
  await invoke(page, "set_setting", { project: null, path: ["tool_calls"], value: "zen" });
  await readerPreferences(page, "everything");
  const release = shared.model.pause({ text: "Starting", tool: append });
  shared.model.replies.push({ text: "Saved receipt" });
  await prompt(page, "Write a receipt");
  const status = chat(page).getByRole("status").first();
  await expect(status).toHaveText("Agent working");
  await expect(page).toHaveTitle(/\(Working\)/);
  release();
  await expect(status).toHaveText("Needs approval");
  await expect(page).toHaveTitle(/\(Needs approval\)/);
  await expect(chat(page).locator("[data-turn-detail]")).toContainText(/Bash|approved|receipt/);
  // A slow window gets the rest of the turn in one go and never draws it at work.
  await page.evaluate(() => {
    type Tauri = { __TAURI_INTERNALS__: { callbacks: Map<number, (data: unknown) => void> } };
    const { callbacks } = (window as unknown as Tauri).__TAURI_INTERNALS__;
    for (const [id, run] of callbacks) {
      const held: unknown[] = [];
      callbacks.set(id, (data) => {
        held.push(data);
        setTimeout(() => held.splice(0).forEach((late) => run(late)), 1000);
      });
    }
  });
  await chat(page).getByRole("button", { name: "Allow once" }).click();
  await expect(replies(page)).toContainText([/Saved receipt/]);
  await expect(status).toHaveText("Agent done");
  // VoiceOver says no status while nothing in the page has the focus, and the answered card had it.
  await expect(message(page)).toBeFocused();
  await expect(chat(page).locator("[data-turn-detail]")).toContainText("Saved receipt");
  await expect(page).not.toHaveTitle(/Needs approval|Working/);
});

test("SES-01: an answer in the TUI closes the GUI question once, and a late answer cannot override it", async ({
  shared,
}) => {
  const { model } = shared;
  model.replies.push({ tool: question }, { text: "Answer received." });
  const { page } = await shared.open();
  await startProject(page, shared.cwd);
  const { terminal, observer } = await shared.attach();
  await readerPreferences(page, "messages");
  const badges: number[] = [];
  page.on("response", (response) => {
    const url = new URL(response.url());
    if (url.pathname !== "/set_badge" || response.request().method() !== "POST" || !response.ok()) return;
    badges.push(response.request().postDataJSON().count);
  });
  await prompt(page, "Pick a colour.");
  const form = chat(page).getByRole("group", { name: "Which colour?" });
  await expect(form).toBeVisible();
  await expect(chat(page).locator('[data-row="question"]')).toHaveText("Input requested");
  await expect(chat(page).locator('[data-row="tools"]')).toHaveCount(0);
  await expect(form.getByRole("button", { name: "Blue" })).toBeVisible();
  await expect.poll(terminal.screen).toContain("Which colour?");
  await expect(page).toHaveTitle(/Needs your input/);
  await expect(chat(page).getByRole("status").first()).toHaveText("Needs your input");
  await expect.poll(() => badges.at(-1)).toBe(1);
  const request = observer.lines.find((line) => line.request)?.request;
  expect(request?.method).toBe("elicitation/create");
  terminal.key("Down");
  terminal.key("Enter");
  await expect(form).toHaveCount(0);
  await expect.poll(() => badges.at(-1)).toBe(0);
  await expect(page).not.toHaveTitle(/Needs your input/);
  await expect.poll(() => observer.lines.filter((line) => line.resolved)).toHaveLength(1);
  observer.send({ answer: { id: request!.id, result: { action: "accept", content: { q0: "Red" } } } });
  await expect(replies(page)).toHaveText([/Answer received\./]);
  await expect(chat(page).locator("[data-turn-detail]")).toHaveText("Answer received.");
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

test("CHAT-64: the open window resumes from its own cursor and receives a permission requested while offline", async ({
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
  await expect(chat(page).getByText(/This thread is read-only/)).toBeVisible();
  await expect(message(page)).toBeHidden();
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
  expect(shared.serving(pid)).toBe(false);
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

test("DOC-07: the GUI reopens a saved CLI session on disk without sending the original prompt again", async ({
  shared,
}) => {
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
  const id = await chat(page).getAttribute("data-thread");
  expect(id).toBeTruthy();
  await expect.poll(() => JSON.stringify(history())).toContain("The original answer.");
  const log = join(shared.home, ".agents", "app", "sessions", id + ".log");
  const persisted = existsSync(log) ? readFileSync(log, "utf8") : "";
  for (const phrase of ["Remember this.", "Remembered.", "What did you remember?", "The original answer."]) {
    expect(persisted).not.toContain(phrase);
  }
});

for (const keyboard of [false, true])
  test(
    (keyboard ? "KEY-02: " : "") +
      "Steer joins the current turn after the tool, Queue starts the next turn, and a late steer keeps its draft",
    async ({ shared }) => {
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
      if (keyboard) await message(page).press("Enter");
      else await steer.click();
      await expect(message(page)).toHaveValue("");
      await expect.poll(terminal.screen).toContain(steering);
      await message(page).fill(queued);
      await expect(queue).toBeEnabled();
      if (keyboard) await message(page).press("Alt+Enter");
      else await queue.click();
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
    },
  );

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
  await confirm.getByRole("button", { name: "Revert files too" }).click();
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
    expect(blocks.filter((item) => item.type === "tool_result")).toEqual([
      expect.objectContaining({ tool_use_id: tool.id, is_error: true }),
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
    expect(shared.serving(pid)).toBe(false);
  });
}

test("SES-01: the CLI receives several GUI choices in schema order and a typed answer once", async ({ shared }) => {
  const { model } = shared;
  const colours = {
    question: "Which colours?",
    header: "Colours",
    multiSelect: true,
    options: [...question.input.questions[0]!.options, { label: "Green", description: "<b>neutral</b>" }],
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
  const green = group.getByRole("button", { name: "Green" });
  await expect(green).toContainText("<b>neutral</b>");
  await expect(green.locator("b")).toHaveCount(0);
  expect(model.requests).toHaveLength(1);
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
  const result = '"Which colours?"="Red, Blue, Violet"';
  for (const messages of [model.requests[1]!.messages, history()]) {
    const blocks = messages.flatMap(({ content }) => (Array.isArray(content) ? content : []));
    expect(blocks.filter((item) => item.type === "tool_result")).toEqual([
      expect.objectContaining({ tool_use_id: tool.id, content: expect.stringContaining(result) }),
    ]);
  }
});

test("TOOL-20 PKEY-05: Decline ends the turn, and a question with option previews is refused before it is shown", async ({
  shared,
}) => {
  const { model } = shared;
  const [asked] = question.input.questions;
  const preview = { ...asked!, options: asked!.options.map((option) => ({ ...option, preview: "a sample" })) };
  model.replies.push({ tool: { ...question, id: "previewed", input: { questions: [preview] } } }, { tool: question });
  const { page } = await shared.open();
  await startProject(page, shared.cwd);
  const { observer } = await shared.attach();
  await prompt(page, "Pick a colour.");
  const form = chat(page).getByRole("region", { name: "Question from the agent" });
  await expect(form).toBeVisible();
  const result = (id: string) =>
    model.requests
      .at(-1)!
      .messages.flatMap(({ content }) => (Array.isArray(content) ? content : []))
      .find((part) => part.type === "tool_result" && part.tool_use_id === id);
  // Only the question without previews was asked; the model reads why the first one was not.
  expect(observer.lines.filter((line) => line.request)).toHaveLength(1);
  expect(JSON.stringify(result("previewed"))).toContain("preview");
  await form.getByRole("button", { name: "Decline", exact: true }).click();
  await expect(form).toHaveCount(0);
  await expect.poll(() => observer.lines.find((line) => line.turn === "end")?.stopReason).toBe("cancelled");
  expect(model.requests).toHaveLength(2);
  await expect(chat(page).getByRole("button", { name: "Stop", exact: true })).toHaveCount(0);
  model.replies.push({ text: "Nothing was picked." });
  await prompt(page, "Go on without it.");
  await expect(replies(page).last()).toContainText("Nothing was picked.");
  expect(JSON.stringify(result(question.id))).toContain("STOP what you are doing");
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

test("SESO-02 SESO-11 the picker filters unmounted sessions and Enter opens exactly the selected history", async ({
  shared,
}) => {
  shared.model.replies.push({ text: "Live response" });
  shared.startCLI();
  const { session, terminal, observer } = await shared.attach();
  terminal.prompt("Live prompt");
  await expect.poll(() => observer.lines.some((line) => line.turn === "end")).toBe(true);
  const dir = join(shared.home, ".agents", "sessions");
  const source = readFileSync(join(dir, session + ".jsonl"), "utf8");
  const archive = join(shared.cwd, "orchard-archive");
  mkdirSync(archive);
  const saved = (index: number) => "aa" + String(index).padStart(6, "0");
  for (let i = 0; i < 2000; i++) {
    const id = saved(i);
    const journal = source
      .replaceAll(session, id)
      .replaceAll("Live prompt", "Archived prompt " + i)
      .replaceAll(JSON.stringify(shared.cwd), JSON.stringify(i < 2 ? archive : shared.cwd));
    writeFileSync(join(dir, id + ".jsonl"), journal);
  }
  writeFileSync(join(dir, saved(2000) + ".jsonl"), source + "\n" + JSON.stringify({ type: "parent", session }) + "\n");
  writeFileSync(
    join(dir, saved(2001) + ".jsonl"),
    JSON.stringify({ type: "message", message: { role: "tool", content: [] } }) + "\n",
  );
  const { page } = await shared.open();
  const { dialog, row } = await findExisting(page, session, "Running");
  await expect(row).toHaveCount(1);
  await expect(row).toContainText(shared.cwd);
  const search = dialog.getByRole("searchbox");
  await search.fill("");
  await expect(dialog.getByText("2001 sessions", { exact: true })).toBeVisible();
  const rows = dialog.getByRole("listitem");
  const count = await rows.count();
  expect(count).toBeGreaterThan(0);
  expect(count).toBeLessThan(30);
  await expect(dialog.getByText(saved(0), { exact: false })).toHaveCount(0);
  await search.fill(saved(0) + " orchard-archive saved");
  await expect(rows).toHaveCount(1);
  await expect(rows.first()).toContainText(saved(0));
  await search.fill("orchard-archive running");
  await expect(dialog.getByText("No matching sessions.")).toBeVisible();
  await search.fill("orchard-archive saved");
  await expect(rows).toHaveCount(2);
  const active = dialog.locator('button[aria-current="true"]');
  const first = await active.innerText();
  for (const key of ["ArrowDown", "Enter"])
    await search.dispatchEvent("keydown", { key, code: key, isComposing: true });
  await expect(search).toBeFocused();
  expect(await active.innerText()).toBe(first);
  await search.press("ArrowDown");
  const selected = await active.innerText();
  expect(selected).not.toBe(first);
  await search.press("ArrowUp");
  expect(await active.innerText()).toBe(first);
  await search.press("ArrowDown");
  const index = selected.includes(saved(0)) ? 0 : 1;
  expect(selected).toContain(saved(index));
  await search.press("Enter");
  await expect(dialog).toHaveCount(0);
  await expect(sent(page)).toHaveText([new RegExp("Archived prompt " + index)]);
  const thread = await chat(page).getAttribute("data-thread");
  expect(readIndex(shared.home).findLast((record) => record.id === thread)?.agent_session).toBe(saved(index));
  await expect(replies(page)).toContainText("Live response");
});

test("UI-01 a streaming ui fence stays code until the closing marker arrives", async ({ shared }) => {
  const release = shared.model.pause({ text: '```ui\n{"stat":42,"label":"Tests"}\n', afterWait: "```" });
  const { page } = await shared.open();
  await startProject(page, shared.cwd);
  await prompt(page, "Show the result.");
  const block = chat(page).locator("[data-ui-block]");
  try {
    await expect(replies(page).getByRole("region", { name: "UI code" })).toContainText("Tests");
    await expect(block).toHaveCount(0);
  } finally {
    release();
  }
  await expect(block).toContainText("42");
  await expect(block).toContainText("Tests");
  await expect(replies(page).getByRole("region", { name: "UI code" })).toHaveCount(0);
});

test("SESO-09 only the selected host receives session discovery and resume, and refusal creates no local fallback", async ({
  shared,
}) => {
  test.skip(process.platform === "win32", "The isolated host relay uses a Unix socket and nc.");
  shared.startCLI();
  shared.model.replies.push({ text: "Orchard reply" });
  const { session, pid, terminal, observer } = await shared.attach();
  terminal.prompt("Orchard history");
  await expect.poll(() => observer.lines.some((line) => line.turn === "end")).toBe(true);
  const agent = join(shared.home, "bin", "agent");
  renameSync(agent, agent + "-real");
  const calls = () => readFileSync(join(shared.home, "calls"), "utf8").split("\n");
  const reject = join(shared.home, "reject");
  // Only the transport is local. The remote side is the real fixture CLI serving its own journal.
  writeFileSync(
    agent,
    `#!/bin/sh
echo "$*" >> "$HOME/calls"
case "$*" in
  "connect --sessions") echo '[]' ;;
  "connect --hosts") echo "orchard online" ;;
  "connect --sessions --on orchard")
    if test -f "$HOME/reject"; then echo "Host refused the request" >&2; exit 1; fi
    echo '[{"session":"${session}","title":"Orchard history","cwd":"/srv/orchard","running":true,"busy":false,"saved":true}]' ;;
  "connect --on orchard --session ${session} --cwd /srv/orchard") exec /usr/bin/nc -U "$HOME/.agents/serve/${pid}.sock" ;;
  *) exit 2 ;;
esac
`,
    { mode: 0o755 },
  );
  const { page } = await shared.open();
  await page.keyboard.press("ControlOrMeta+k");
  const palette = page.getByRole("dialog", { name: "Command palette" });
  await expect(palette.getByPlaceholder("Run a command...")).toBeFocused();
  await page.keyboard.type("Open Agent CLI session");
  await palette.getByRole("option", { name: "Open Agent CLI session" }).click();
  const panel = page.getByRole("dialog", { name: "Agent CLI sessions" });
  await expect(panel.getByText("No sessions on this computer.")).toBeVisible();
  expect(calls().filter((c) => c.startsWith("connect "))).toEqual(["connect --sessions"]);
  await panel.getByRole("button", { name: "Choose a remote host" }).click();
  await panel.getByLabel("Session host").selectOption("orchard");
  const row = panel.getByRole("button", { name: /Orchard history/ });
  await expect(row).toContainText("/srv/orchard");
  const before = readIndex(shared.home);
  writeFileSync(reject, "");
  await row.click();
  await expect(panel.getByRole("alert")).toContainText("Host refused the request");
  expect(readIndex(shared.home)).toEqual(before);
  expect(calls().some((c) => c.startsWith("serve"))).toBe(false);
  renameSync(reject, reject + "-done");
  await row.click();
  await expect(replies(page)).toContainText("Orchard reply");
  expect(calls()).toContain("connect --on orchard --session " + session + " --cwd /srv/orchard");
  expect(calls().filter((c) => c === "connect --sessions --on orchard").length).toBeGreaterThanOrEqual(3);
  expect(shared.model.requests).toHaveLength(1);
});

test("SESO-05 a server without session controls refuses changes and preserves the original session", async ({
  shared,
}) => {
  shared.startCLI();
  shared.model.replies.push({ text: "Original answer." });
  const server = await shared.attach();
  server.terminal.prompt("Original turn");
  await expect.poll(() => server.observer.lines.some((line) => line.turn === "end")).toBe(true);
  await server.relayWindow("no-controls");
  const { page } = await shared.open();
  await openExisting(page, server.session, "Running");
  await expect(replies(page)).toContainText("Original answer.");
  const id = await chat(page).getAttribute("data-thread");
  const before = server.history();
  for (const text of ["/model set fixture/second", "/rewind", "/clear", "/permissions full-access"]) {
    const error = await invoke(page, "session_action", { id, action: "command", text }).then(() => "", String);
    expect(error).toContain("does not support this action");
  }
  expect(server.history()).toEqual(before);
  expect(shared.model.requests).toHaveLength(1);
  expect(await invoke(page, "cli_sessions", { host: null })).toMatchObject([
    { session: server.session, running: true },
  ]);
  await expect(chat(page)).toHaveAttribute("data-thread", id!);
  await expect(sent(page)).toHaveText([/Original turn/]);
});

test("EVT-13 the generated title reaches the journal, CLI list, terminal title and sidebar", async ({ shared }) => {
  shared.model.replies.push({ text: "All trees recorded." });
  const { page } = await shared.open();
  await startProject(page, shared.cwd);
  const id = await chat(page).getAttribute("data-thread");
  const { session, terminal } = await shared.attach();
  await prompt(page, "Record the orchard.");
  await expect(replies(page)).toContainText("All trees recorded.");
  const title = "project｜Shared window";
  await expect.poll(terminal.title).toContain(title);
  const file = join(shared.home, ".agents", "sessions", session + ".jsonl");
  const entries = readFileSync(file, "utf8")
    .trim()
    .split("\n")
    .map((line) => JSON.parse(line));
  expect(entries).toContainEqual(expect.objectContaining({ type: "session_info", name: title }));
  expect(await invoke(page, "cli_sessions", { host: null })).toMatchObject([{ session, title }]);
  await expect(page.locator(`[data-session="${id}"]`)).toContainText("Shared window");
});

test("EVT-14 auto mode explains both decisions and sends the denial back to the model", async ({ shared }) => {
  const { home, cwd, model } = shared;
  const settings = join(home, ".agents", "settings.json");
  writeFileSync(settings, JSON.stringify({ ...JSON.parse(readFileSync(settings, "utf8")), permission_mode: "auto" }));
  model.reviewReplies.push({ text: "ALLOW Requested receipt" }, { text: "DENY Unrequested file" });
  model.replies.push(
    { tool: append },
    { tool: { id: "extra", name: "Bash", input: { command: "echo extra > extra.txt" } } },
    { text: "Only the receipt was written." },
  );
  const { page } = await shared.open();
  await startProject(page, cwd);
  await prompt(page, "Write the receipt only.");
  await expect(replies(page)).toContainText("Only the receipt was written.");
  expect(readFileSync(join(cwd, "receipt.txt"), "utf8").trim()).toBe("approved");
  expect(existsSync(join(cwd, "extra.txt"))).toBe(false);
  expect(JSON.stringify(model.requests.at(-1)?.messages)).toContain(
    "Denied by the auto-mode reviewer: Unrequested file",
  );
  await showWork(page);
  const decisions = chat(page)
    .locator('[data-row="note"]')
    .filter({ hasText: /^\* agent: auto / });
  await expect(decisions).toHaveText([
    "* agent: auto allowed: Requested receipt",
    "* agent: auto denied: Unrequested file",
  ]);
});

test("EVT-05 a foreground agent reports its status, label, calls, duration and tokens", async ({ shared }) => {
  const { model, cwd } = shared;
  const task = "Count the trees in orchard.txt";
  writeFileSync(join(cwd, "orchard.txt"), "Six trees.");
  model.scriptChild(
    task,
    { tool: { id: "trees", name: "Read", input: { file_path: join(cwd, "orchard.txt") } } },
    { text: "Six trees." },
  );
  model.replies.push(
    { tool: { id: "harvest", name: "Agent", input: { description: "Harvest report", prompt: task } } },
    { text: "The harvest report arrived." },
  );
  const { page } = await shared.open();
  await startProject(page, cwd);
  await prompt(page, "Request a harvest report.");
  await chat(page).getByRole("button", { name: "Allow once", exact: true }).click();
  await expect(replies(page).last()).toContainText("The harvest report arrived.");
  await showWork(page);
  await expect(chat(page).locator('[data-row="note"]').filter({ hasText: "Harvest report" })).toHaveText(
    /sa-1 Harvest report · done · 1 tool · \d+s · ↑200 ↓20 cache 0/,
  );
});

test("SES-02: the terminal and window share one permission, including after the window quits", async ({ shared }) => {
  const { model, cwd } = shared;
  const app = await shared.open();
  const { page } = app;
  await startProject(page, cwd);
  const { terminal, observer, watch } = await shared.attach();
  const peer = await watch();
  const file = join(cwd, "receipt.txt");
  const once = chat(page).getByRole("button", { name: "Allow once", exact: true });
  const ids: string[] = [];
  const ask = async (label: string, success: boolean) => {
    model.replies.push({ tool: { ...append, id: label } });
    if (success) model.replies.push({ text: "Finished " + label });
    await prompt(page, "Run " + label);
    await expect(once).toBeVisible();
    for (const client of [observer, peer]) {
      await expect.poll(() => client.lines.filter((line) => line.request)).toHaveLength(ids.length + 1);
    }
    const request = observer.lines.findLast((line) => line.request)!.request!;
    expect(request.method).toBe("session/request_permission");
    expect(request.id).toMatch(/^permission-\d+$/);
    expect(ids).not.toContain(request.id);
    expect(peer.lines.findLast((line) => line.request)?.request).toEqual(request);
    if (ids.length) peer.send({ answer: { id: ids.at(-1), result: allow } });
    ids.push(request.id);
  };
  const settled = async () => {
    for (const client of [observer, peer]) {
      await expect.poll(() => client.lines.filter((line) => line.turn === "end")).toHaveLength(ids.length);
      expect(client.lines.flatMap((line) => line.resolved ?? [])).toEqual(ids);
    }
    await expect(once).toHaveCount(0);
  };

  await ask("terminal", false);
  await expect.poll(terminal.screen).toContain(append.input.command);
  terminal.key("Esc");
  await settled();
  expect(existsSync(file)).toBe(false);

  await ask("reject", false);
  await chat(page).getByRole("button", { name: "Reject", exact: true }).click();
  await settled();
  expect(existsSync(file)).toBe(false);

  await ask("once", true);
  await once.click();
  await settled();
  expect(readFileSync(file, "utf8")).toBe("approved\n");

  await ask("session", true);
  await chat(page).getByRole("button", { name: "Allow for this session", exact: true }).click();
  await settled();
  model.replies.push({ tool: { ...append, id: "repeat" } }, { text: "Repeated" });
  await prompt(page, "Repeat the same command");
  await expect(replies(page).last()).toContainText("Repeated");
  expect(observer.lines.filter((line) => line.request)).toHaveLength(ids.length);
  expect(readFileSync(file, "utf8")).toBe("approved\napproved\napproved\n");

  const other = "echo detached >> receipt.txt";
  model.replies.push({ tool: { ...append, id: "detached", input: { command: other } } }, { text: "Detached" });
  await prompt(page, "Run a different command");
  await expect(once).toBeVisible();
  await expect.poll(terminal.screen).toContain(other);
  const pending = observer.lines.findLast((line) => line.request)!.request!.id;
  await app.quit();
  expect(observer.lines.some((line) => line.resolved === pending)).toBe(false);
  // The terminal ignores approvals during the first 400 ms of the permission prompt.
  await expect
    .poll(() => {
      if (!observer.lines.some((line) => line.resolved === pending)) terminal.key("Enter");
      return observer.lines.filter((line) => line.turn === "end");
    })
    .toHaveLength(6);
  expect(observer.lines.filter((line) => line.resolved === pending)).toHaveLength(1);
  expect(readFileSync(file, "utf8")).toBe("approved\napproved\napproved\ndetached\n");
});

test("SES-12: a managed window limits the terminal only during its turn", async ({ shared }) => {
  const { cwd, home, model } = shared;
  const first = await shared.open();
  await startProject(first.page, cwd);
  const server = await shared.attach();
  await server.requireControls();
  const id = await chat(first.page).getAttribute("data-thread");
  await expect(chat(first.page).getByRole("button", { name: /^Mode: ask$/i })).toBeVisible();
  await first.quit();
  seedIndex(
    home,
    readIndex(home).map((record) => (record.id === id ? { ...record, max_mode: "ask" } : record)),
  );
  const { page } = await shared.open();
  const picker = chat(page).getByRole("button", { name: /^Mode: ask$/i });
  await expect(picker).toBeVisible();
  await picker.click();
  const choices = page.getByRole("menuitemradio");
  await expect(choices).toHaveCount(2);
  await expect(choices.filter({ hasText: /^plan/i })).toHaveCount(1);
  await expect(choices.filter({ hasText: /^ask/i })).toHaveCount(1);
  await page.keyboard.press("Escape");
  const { terminal, handshake, observer } = server;
  for (const hello of [
    { capabilities: ["events"], max_mode: "ask" },
    { size: [80, 24], max_mode: "ask" },
    { capabilities: ["events", "session_controls"], max_mode: "unknown" },
  ]) {
    const client = handshake(hello);
    await expect.poll(() => client.lines[0]?.error).toContain("valid max_mode");
    expect(client.lines.some((line) => line.live)).toBe(false);
  }
  const release = model.pause({ text: "Working under ask" });
  try {
    await prompt(page, "Stay in ask");
    await expect(replies(page)).toHaveText([/Working under ask/]);
    terminal.prompt("/permissions accept-edits");
    await expect.poll(terminal.screen).toContain("managed limit");
    await expect(picker).toBeVisible();
  } finally {
    release();
  }
  await expect.poll(() => observer.lines.filter((line) => line.turn === "end")).toHaveLength(1);
  terminal.prompt("/permissions accept-edits");
  await expect.poll(terminal.screen).toContain("mode set to accept edits");
  await prompt(page, "Keep this draft");
  await expect(chat(page)).toContainText("managed limit");
  await expect(message(page)).toHaveValue("Keep this draft");
  const limited = handshake({ capabilities: ["events", "session_controls", "mode_limit"], max_mode: "ask" });
  await expect.poll(() => limited.lines.some((line) => line.live)).toBe(true);
  limited.send({ control: { id: 1, method: "command", text: "/permissions full-access" } });
  await expect
    .poll(() => limited.lines.find((line) => line.control?.id === 1)?.control?.error)
    .toContain("managed limit");
  expect(model.requests).toHaveLength(1);
});

test("SES-10: invalid rewind requests preserve the turn and conversation-only rewind keeps the edit", async ({
  shared,
}) => {
  const { page } = await shared.open();
  await startProject(page, shared.cwd);
  const server = await shared.attach();
  await server.requireControls();
  const client = await server.managed();
  shared.model.replies.push({ tool: append }, { text: "Appended" });
  await prompt(page, "Save this receipt");
  await chat(page).getByRole("button", { name: "Allow once" }).click();
  await expect(replies(page)).toHaveText([/Appended/]);
  const invalid = [
    [{}, "Select a prompt to rewind."],
    [{ nth: 0 }, "Specify whether to restore files."],
    [{ nth: 0, files: true, expected: 0 }, "Expected prompt must be text."],
    [{ nth: 0, files: true, expected: "Wrong prompt" }, "The conversation changed."],
  ] as const;
  for (const [index, [fields, error]] of invalid.entries()) {
    const id = index + 1;
    client.send({ control: { id, method: "rewind", ...fields } });
    await expect.poll(() => client.lines.find((line) => line.control?.id === id)?.control?.error).toContain(error);
  }
  await expect(sent(page)).toHaveText([/Save this receipt/]);
  await sent(page).hover();
  await sent(page).getByRole("button", { name: "Rewind to here" }).click();
  const peers = join(shared.home, ".agents", "peers");
  mkdirSync(peers, { recursive: true });
  const peer = join(peers, process.pid + ".json");
  const child = join(shared.cwd, "subfolder");
  mkdirSync(child);
  writeFileSync(peer, JSON.stringify({ session: "other", cwd: child, busy: true }), { flag: "wx" });
  try {
    await page.getByRole("button", { name: "Revert files too" }).click();
    await expect(page.getByRole("dialog").getByRole("alert")).toContainText(
      "Another active session uses this worktree",
    );
    await expect(sent(page)).toHaveCount(1);
    expect(readFileSync(join(shared.cwd, "receipt.txt"), "utf8")).toBe("approved\n");
  } finally {
    unlinkSync(peer);
  }
  await page.getByRole("button", { name: "Revert and keep changes", exact: true }).click();
  await expect(sent(page)).toHaveCount(0);
  await expect(message(page)).toHaveValue("Save this receipt");
  expect(readFileSync(join(shared.cwd, "receipt.txt"), "utf8")).toBe("approved\n");
});

test("SES-10: rewind reports the skipped repositories in a multi-repository project", async ({ shared }) => {
  renameSync(join(shared.cwd, ".git"), join(shared.cwd, ".original"));
  for (const repo of ["web", "services/api"]) {
    execFileSync("git", ["init", "-q", join(shared.cwd, repo)]);
  }
  const { page } = await shared.open();
  await startProject(page, shared.cwd);
  shared.model.replies.push({ text: "Ready" });
  await prompt(page, "Review both repositories");
  await expect(replies(page)).toHaveText([/Ready/]);
  await sent(page).hover();
  await sent(page).getByRole("button", { name: "Rewind to here" }).click();
  await page.getByRole("button", { name: "Revert files too" }).click();
  await expect(message(page)).toHaveValue("Review both repositories");
  await expect(chat(page)).toContainText(/Skipped repositories: services.+api, web\./);
});

test("SES-11: a waiting slash command runs after the queue and late controls never start another turn", async ({
  shared,
}) => {
  const { page } = await shared.open();
  await startProject(page, shared.cwd);
  const server = await shared.attach();
  await server.requireControls();
  const client = await server.managed();
  let next = 0;
  const send = async (method: string, text: string) => {
    const id = ++next;
    client.send({ control: { id, method, text } });
    const reply = () => client.lines.find((line) => line.control?.id === id)?.control;
    await expect.poll(reply).toBeDefined();
    return reply();
  };
  const finish = shared.model.pause({ text: "Working now", tool: append });
  shared.model.replies.push({ text: "Work finished" });
  const finishQueue = shared.model.pause({ text: "Queue finished" });
  try {
    await prompt(page, "Write this receipt");
    await expect(replies(page)).toHaveText([/Working now/]);
    for (const method of ["steer", "queue"]) expect((await send(method, "  "))?.error).toBe("Enter a message.");
    expect((await send("steer", "Add details"))?.result?.text).toBe("Sent to the running turn.");
    expect((await send("queue", "Review the receipt"))?.result?.text).toBe("Queued for the next turn.");
    expect((await send("steer", "Skip ahead"))?.error).toContain("Queue this one");
    await prompt(page, "/context ");
    await expect(chat(page).getByRole("list", { name: "Queued messages" })).toContainText("/context");
    finish();
    await chat(page).getByRole("button", { name: "Allow once" }).click();
    await expect(replies(page).last()).toContainText("Queue finished");
    await expect(page.getByRole("dialog", { name: "/context" })).toHaveCount(0);
  } finally {
    finish();
    finishQueue();
  }
  await expect(page.getByRole("dialog", { name: "/context" })).toBeVisible();
  expect(client.lines.map((line) => line.turn ?? line.steered).filter(Boolean)).toEqual([
    "start",
    "Add details",
    "end",
    "start",
    "end",
  ]);
  for (const method of ["steer", "queue"]) {
    expect((await send(method, "Already finished"))?.error).toContain("The turn already ended");
  }
  expect(shared.model.requests).toHaveLength(3);
  expect(shared.model.received("Already finished")).toBe(false);
});

for (const shortcut of ["ControlOrMeta+Enter", "Alt+Enter"])
  test(
    shortcut + " CHAT-17: Queue by default and the alternate shortcut steer the current turn independently",
    async ({ shared }) => {
      const { model, cwd } = shared;
      const release = model.pause({ text: "Preparing.", tool: append });
      model.replies.push({ text: "Signed." }, { text: "Listed." });
      const { page } = await shared.open();
      await startProject(page, cwd);
      await page.keyboard.press("ControlOrMeta+Comma");
      const settings = page.getByRole("region", { name: "Settings" });
      await settings
        .getByRole("navigation", { name: "Settings pages" })
        .getByRole("button", { name: "Chat", exact: true })
        .click();
      await settings.getByRole("combobox", { name: "Follow-up behavior" }).click();
      await page.getByRole("option", { name: "Queue", exact: true }).click();
      await settings.getByRole("button", { name: "Done", exact: true }).click();
      const { observer, terminal } = await shared.attach();
      await prompt(page, "Write a receipt.");
      await expect(replies(page)).toHaveText([/Preparing\./]);
      const steering = "Use initials.";
      const queued = "List receipts.";
      await message(page).fill(steering);
      await message(page).press(shortcut);
      await expect.poll(terminal.screen).toContain(steering);
      await message(page).fill(queued);
      await message(page).press("Enter");
      await expect.poll(terminal.screen).toContain(queued);
      release();
      await chat(page).getByRole("button", { name: "Allow once" }).click();
      await expect
        .poll(() => observer.lines.map((line) => line.turn ?? line.steered).filter(Boolean))
        .toEqual(["start", steering, "end", "start", "end"]);
      expect(JSON.stringify(model.requests[1]!.messages.at(-1)?.content)).toContain(steering);
      expect(JSON.stringify(model.requests[2]!.messages.at(-1)?.content)).toContain(queued);
    },
  );

test("KEY-30: double Escape reviews a previous prompt, then reports that no files changed", async ({ shared }) => {
  const { page } = await shared.open();
  await startProject(page, shared.cwd);
  const server = await shared.attach();
  await server.requireControls();
  shared.model.replies.push({ text: "First read." }, { text: "Second read." });
  await prompt(page, "Read spring");
  await expect(replies(page)).toHaveText([/First read/]);
  await prompt(page, "Read autumn");
  await expect(replies(page)).toHaveText([/First read/, /Second read/]);
  const field = message(page);
  const list = page.getByRole("listbox", { name: "Prompts" });
  await field.press("Escape");
  await expect(list).toHaveCount(0);
  await field.press("Escape");
  await expect(list).toBeFocused();
  await expect(list.getByRole("option", { selected: true })).toHaveText("Read autumn");
  await page.keyboard.press("ArrowDown");
  await expect(list.getByRole("option", { selected: true })).toHaveText("Read spring");
  await page.keyboard.press("Enter");
  const confirm = page.getByRole("dialog", { name: "Rewind session", exact: true });
  await expect(confirm).toContainText("Read spring");
  await confirm.getByRole("button", { name: "Cancel" }).click();
  await expect(sent(page)).toHaveCount(2);
  await field.press("Escape");
  await field.press("Escape");
  await expect(list).toBeFocused();
  await page.keyboard.press("Enter");
  await confirm.getByRole("button", { name: "Revert files too" }).click();
  await expect(sent(page)).toHaveText([/Read spring/]);
  await expect(message(page)).toHaveValue("Read autumn");
  await expect(chat(page)).toContainText("Rewound the conversation. No files to restore.");
  expect(shared.model.requests).toHaveLength(2);
});

test("KEY-25 KEY-26: page through a long answer and return to the end without losing the draft", async ({ shared }) => {
  const file = join(shared.home, ".agents", "settings.json");
  writeFileSync(file, JSON.stringify({ ...JSON.parse(readFileSync(file, "utf8")), scroll_lines: 7 }));
  const { page } = await shared.open();
  await startProject(page, shared.cwd);
  const server = await shared.attach();
  await server.requireControls();
  shared.model.replies.push({ text: "A paragraph to read.\n\n".repeat(90) + "End of answer." });
  await prompt(page, "Long answer");
  await expect(replies(page)).toContainText("End of answer.");
  const field = message(page);
  await field.fill("Unsent draft");
  const thread = chat(page).getByRole("log", { name: "Thread", exact: true });
  const pagesBehind = () => thread.evaluate((e) => (e.scrollHeight - e.scrollTop - e.clientHeight) / e.clientHeight);
  await field.press("Alt+ArrowDown");
  await expect.poll(pagesBehind).toBeLessThan(0.01);
  const lines = await thread.evaluate((e) => {
    const start = e.scrollTop;
    const event = new WheelEvent("wheel", {
      bubbles: true,
      cancelable: true,
      deltaY: -1,
      deltaMode: WheelEvent.DOM_DELTA_LINE,
    });
    e.dispatchEvent(event);
    return (start - e.scrollTop) / parseFloat(getComputedStyle(e).lineHeight);
  });
  expect(lines).toBeCloseTo(7, 1);
  await field.press("Alt+ArrowDown");
  await expect.poll(pagesBehind).toBeLessThan(0.01);
  await field.press("PageUp");
  await expect.poll(pagesBehind).toBeCloseTo(1, 1);
  await field.press("PageUp");
  await expect.poll(pagesBehind).toBeCloseTo(2, 1);
  await field.press("PageDown");
  await expect.poll(pagesBehind).toBeCloseTo(1, 1);
  await field.press("Alt+ArrowDown");
  await expect.poll(pagesBehind).toBeLessThan(0.01);
  await expect(field).toBeFocused();
  await expect(field).toHaveValue("Unsent draft");
  expect(shared.model.requests).toHaveLength(1);
});

for (const thinking of [true, false]) {
  test("KEY-21: Ctrl+O toggles tool details with expand_thinking=" + thinking, async ({ shared }) => {
    freeCliKeys(shared.home, "ade::OpenFavoriteEditor");
    const file = join(shared.home, ".agents", "settings.json");
    writeFileSync(
      file,
      JSON.stringify({
        ...JSON.parse(readFileSync(file, "utf8")),
        expand_tools: true,
        expand_thinking: thinking,
      }),
    );
    shared.model.replies.push({ thought: "Fixture reasoning.", tool: append }, { text: "Done." });
    const { page } = await shared.open();
    await startProject(page, shared.cwd);
    await shared.attach();
    await prompt(page, "Write a receipt.");
    await chat(page).getByRole("button", { name: "Allow once" }).click();
    await expect(replies(page)).toHaveText([/Done/]);
    const field = message(page);
    const tools = chat(page).getByRole("button", { name: /^1 tool call:/ });
    const thought = chat(page).getByRole("button", { name: "Thinking", exact: true });
    await expect(tools).toHaveAttribute("aria-expanded", "true");
    await expect(thought).toHaveAttribute("aria-expanded", String(thinking));
    await field.fill("Draft");
    await field.press("Control+o");
    await expect(tools).toHaveCount(0);
    await field.press("Control+o");
    await expect(tools).toHaveAttribute("aria-expanded", "true");
    await expect(thought).toHaveAttribute("aria-expanded", String(thinking));
    await expect(field).toHaveValue("Draft");
    expect(shared.model.requests).toHaveLength(2);
  });
}

for (const inline of [true, false]) {
  test("SET-55: an edit's diff shows under its closed call with inline_diffs=" + inline, async ({ shared }) => {
    const file = join(shared.home, ".agents", "settings.json");
    writeFileSync(file, JSON.stringify({ ...JSON.parse(readFileSync(file, "utf8")), inline_diffs: inline }));
    const pears = Array.from({ length: 20 }, (_, ix) => `pear ${ix}`).join("\n");
    writeFileSync(join(shared.cwd, "pears.txt"), "none yet\n");
    const { page } = await shared.open();
    await startProject(page, shared.cwd);
    await shared.attach();
    shared.model.replies.push(
      { tool: { id: "read", name: "Read", input: { file_path: "pears.txt" } } },
      {
        tool: {
          id: "edit",
          name: "Edit",
          input: { file_path: "pears.txt", old_string: "none yet", new_string: pears },
        },
      },
      { text: "Done." },
    );
    await prompt(page, "List the pears.");
    await chat(page).getByRole("button", { name: "Allow once" }).click();
    await expect(replies(page)).toHaveText([/Done/]);
    await chat(page)
      .getByRole("button", { name: /^Worked for/ })
      .click();
    const tools = chat(page).getByRole("button", { name: /^2 tool calls:/ });
    await expect(tools).toHaveAttribute("aria-expanded", "false");
    const diff = chat(page).locator("[data-inline-diff]");
    if (!inline) {
      await expect(diff).toHaveCount(0);
      return;
    }
    await expect(diff).toContainText("pears.txt");
    await expect(diff).toContainText("- none yet");
    await expect(diff).toContainText("+ pear 12");
    await expect(diff).not.toContainText("+ pear 13");
    // The rest is in the open call, which shows the diff once.
    await diff.getByRole("button", { name: /^\+\d+ lines$/ }).click();
    await expect(diff).toHaveCount(0);
    await expect(tools).toHaveAttribute("aria-expanded", "true");
    await expect(chat(page).getByText(/│pear 19/)).toHaveCount(1);
  });
}

for (const auto of [true, false]) {
  test("KEY-16: selecting a word uses the window clipboard only with copy_on_select=" + auto, async ({ shared }) => {
    const file = join(shared.home, ".agents", "settings.json");
    writeFileSync(file, JSON.stringify({ ...JSON.parse(readFileSync(file, "utf8")), copy_on_select: auto }));
    const { page } = await shared.open();
    await startProject(page, shared.cwd);
    await shared.attach();
    shared.model.replies.push({ text: "Sunrise" });
    await prompt(page, "One word");
    const word = replies(page).getByText("Sunrise", { exact: true });
    await expect(word).toBeVisible();
    await page.evaluate(() => {
      Object.defineProperty(navigator.clipboard, "writeText", {
        configurable: true,
        value: async (text: string) => {
          document.documentElement.dataset.lastCopied = text;
        },
      });
    });
    const copied = () => page.evaluate(() => document.documentElement.dataset.lastCopied ?? "");
    await word.click({ position: { x: 5, y: 7 } });
    expect(await copied()).toBe("");
    await word.dblclick({ position: { x: 5, y: 7 } });
    await expect.poll(() => page.evaluate(() => window.getSelection()?.toString().trim())).toBe("Sunrise");
    await expect.poll(copied).toBe(auto ? "Sunrise" : "");
    await page.evaluate(() => {
      document.addEventListener(
        "copy",
        (event) => {
          event.preventDefault();
          document.documentElement.dataset.manualCopy = window.getSelection()?.toString().trim() ?? "";
        },
        { once: true },
      );
    });
    await page.keyboard.press("ControlOrMeta+c");
    await expect.poll(() => page.evaluate(() => document.documentElement.dataset.manualCopy)).toBe("Sunrise");
  });
}

test("KEY-29: Escape before output brings the prompt back and never replaces a newer draft", async ({ shared }) => {
  const { page } = await shared.open();
  await startProject(page, shared.cwd);
  const server = await shared.attach();
  await server.requireControls();
  const field = message(page);
  const log = chat(page).getByRole("log", { name: "Thread", exact: true });
  for (const draft of ["", "New draft"]) {
    const release = shared.model.pause({});
    const instruction = draft ? "Second request" : "First request";
    try {
      await prompt(page, instruction);
      await expect.poll(() => shared.model.received(instruction)).toBe(true);
      await expect(log).toHaveAttribute("aria-busy", "true");
      if (draft) await field.fill(draft);
      await field.press("Escape");
      await expect(log).toHaveAttribute("aria-busy", "false");
      await expect(field).toHaveValue(draft || instruction);
    } finally {
      release();
    }
  }
  await field.press("Escape");
  await expect(chat(page)).toContainText("Press Esc again to rewind");
  await field.press("Escape");
  await expect(page.getByRole("listbox", { name: "Prompts" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(field).toHaveValue("New draft");
  expect(shared.model.requests).toHaveLength(2);
});

test("DOC-06: two terminals see the same live turn and its answer survives both disconnects", async ({ shared }) => {
  const release = shared.model.pause({ text: "Synchronized draft." });
  const app = await shared.open();
  await startProject(app.page, shared.cwd);
  const a = await shared.attach();
  const b = await shared.attach();
  expect(b.pid).toBe(a.pid);
  expect(b.session).toBe(a.session);
  a.terminal.prompt("Follow this shared turn");
  for (const client of [a, b]) {
    await expect.poll(client.terminal.screen).toContain("Follow this shared turn");
    await expect.poll(client.terminal.screen).toContain("Synchronized draft.");
  }
  await a.terminal.disconnect();
  await b.terminal.disconnect();
  await app.quit();
  release();
  await expect.poll(() => a.observer.lines.filter((line) => line.turn === "end")).toHaveLength(1);
  const rejoined = await shared.attach();
  expect(rejoined.pid).toBe(a.pid);
  expect(rejoined.session).toBe(a.session);
  await expect.poll(rejoined.terminal.screen).toContain("Synchronized draft.");
  expect(shared.model.requests).toHaveLength(1);
});

test("TOOL-20: print and headless never offer an interactive question", async ({ shared }) => {
  const { home, cwd, env, model } = shared;
  const agent = join(home, "bin", process.platform === "win32" ? "agent.exe" : "agent");
  for (const mode of ["-p", "--headless"]) {
    model.replies.push({ text: "Noninteractive response." });
    const child = promisify(execFile)(agent, [mode, "Answer without prompting."], { env, cwd, timeout: 15000 });
    child.child.stdin?.end();
    const { stdout } = await child;
    expect(stdout).toContain("Noninteractive response.");
    const tools = model.requests.at(-1)?.tools as { name: string }[];
    expect(tools.map((tool) => tool.name)).toContain("Read");
    expect(tools.map((tool) => tool.name)).not.toContain("AskUserQuestion");
  }
  expect(model.requests).toHaveLength(2);
});
