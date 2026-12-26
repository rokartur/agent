// CMD-06, CHAT-66 and CHAT-69 to CHAT-72 on the packaged app, through the window itself: what is typed, selected,
// clicked and closed. `side-chat.e2e.ts` holds the same rules at the commands the page calls, and what each must do,
// and at which edges, is in `plans/ade-t3-evidence/side-chat.md`.
// - Every session's agent is the witness, the scripted ACP agent of `side-chat.e2e.ts`. It writes down the folder it
//   was started in, each prompt it was sent, the user's own words apart from what the window handed over with them,
//   and each picker it was set to. So a test reads what a fork or a side chat really started from. A spec cannot
//   import another spec: it is here too, word for word.
// - The window is 1440 px wide, where the panel stands beside the thread as on a desktop. Under 981 px it is a
//   sheet over the thread, and there is nothing beside it to look at.
import type { Locator, Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Relations } from "../src/side-chat-bindings";
import { expect, invoke, newHome, readIndex, readSession, seedIndex, seedSession, test } from "./app";
import type { Launch } from "./app";

/** The folder under a test's home with the witness's script and what it was sent. It is not the app's. */
const WITNESS = "witness-agent";
const SUMMARY = "The witness's summary.";

// Plain CommonJS, run by the Node that runs Playwright, speaking ACP on stdio as far as `ade-core` asks. A prompt of
// `hold` is held until it is cancelled. A file `fail` beside the script makes every other prompt fail. A file
// `models`, a comma list read once as the process starts, gives it a model picker on the first of them.
const AGENT = String.raw`
const fs = require("node:fs");
const path = require("node:path");
const dir = process.argv[2];
const file = (name) => path.join(dir, name);
const note = (entry) => fs.appendFileSync(file("sent.jsonl"), JSON.stringify({ pid: process.pid, ...entry }) + "\n");
const send = (message) => process.stdout.write(JSON.stringify({ jsonrpc: "2.0", ...message }) + "\n");
const offered = fs.existsSync(file("models")) ? fs.readFileSync(file("models"), "utf8").split(",").filter(Boolean) : [];
let model = offered[0] || "";
const pickers = () => {
  if (offered.length === 0) return [];
  const options = offered.map((value) => ({ value, name: value }));
  return [{ id: "model", name: "Model", category: "model", type: "select", currentValue: model, options }];
};
let held;

function prompt(id, { sessionId, prompt }) {
  const text = (handed) =>
    prompt
      .filter((block) => block.type === "text" && Boolean(block._meta && block._meta.adeContext) === handed)
      .map((block) => block.text)
      .join("\n");
  const own = text(false);
  note({ method: "session/prompt", session: sessionId, own, context: text(true) });
  if (own === "hold") {
    held = id;
    return;
  }
  if (fs.existsSync(file("fail"))) {
    return send({ id, error: { code: -32000, message: "The witness was told to fail." } });
  }
  const reply = own.startsWith("Summarize this conversation") ? ${JSON.stringify(SUMMARY)} : "Answer to: " + own;
  const update = { sessionUpdate: "agent_message_chunk", content: { type: "text", text: reply } };
  send({ method: "session/update", params: { sessionId, update } });
  send({ id, result: { stopReason: "end_turn" } });
}

function handle(message) {
  if (message.method === "session/cancel") {
    if (held !== undefined) send({ id: held, result: { stopReason: "cancelled" } });
    held = undefined;
    return;
  }
  // An answer, or another notification: nothing to say back.
  if (message.method === undefined || message.id === undefined) return;
  if (message.method === "initialize") {
    const agentInfo = { name: "witness", version: "1" };
    return send({ id: message.id, result: { protocolVersion: 1, agentCapabilities: {}, agentInfo } });
  }
  if (message.method === "session/new") {
    const sessionId = "witness-" + process.pid;
    note({ method: "session/new", session: sessionId, cwd: message.params.cwd });
    return send({ id: message.id, result: { sessionId, configOptions: pickers() } });
  }
  if (message.method === "session/set_config_option") {
    const { sessionId, configId, value } = message.params;
    if (configId === "model") model = value;
    note({ method: "session/set_config_option", session: sessionId, option: configId, value });
    return send({ id: message.id, result: { configOptions: pickers() } });
  }
  if (message.method === "session/prompt") return prompt(message.id, message.params);
  send({ id: message.id, result: {} });
}

let buffer = "";
process.stdin.setEncoding("utf8");
process.stdin.on("data", (chunk) => {
  buffer += chunk;
  for (let end = buffer.indexOf("\n"); end >= 0; end = buffer.indexOf("\n")) {
    const line = buffer.slice(0, end).trim();
    buffer = buffer.slice(end + 1);
    if (line) handle(JSON.parse(line));
  }
});
process.stdin.on("end", () => process.exit(0));
`;

/** What the witness wrote down, one entry for each start, prompt and picker. */
type Sent = {
  pid: number;
  method: "session/new" | "session/prompt" | "session/set_config_option";
  session: string;
  cwd?: string;
  /** The prompt's own text. */
  own?: string;
  /** What the window handed over with it: the copied history, a mentioned session. */
  context?: string;
  option?: string;
  value?: string;
};

/** The witness as a session's command under `home`, offering `models` in its picker when there are any. */
function witness(home: string, models = "") {
  const dir = join(home, WITNESS);
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, "agent.cjs"), AGENT);
  if (models) writeFileSync(join(dir, "models"), models);
  return [process.execPath, join(dir, "agent.cjs"), dir];
}

function sent(home: string): Sent[] {
  const path = join(home, WITNESS, "sent.jsonl");
  if (!existsSync(path)) return [];
  return readFileSync(path, "utf8")
    .split("\n")
    .filter(Boolean)
    .map((line) => JSON.parse(line) as Sent);
}

const prompts = (home: string) => sent(home).filter((entry) => entry.method === "session/prompt");
/** The start of the agent session a prompt went to: the folder it works in. */
const startOf = (home: string, session: string) =>
  sent(home).find((entry) => entry.method === "session/new" && entry.session === session);

const turn = (prompt: string, reply: string) => [
  { type: "user", text: prompt, attachments: [] },
  { type: "turn_start" },
  { type: "agent_text", text: reply },
  { type: "turn_end", stop_reason: "end_turn" },
];
const records = (events: unknown[]) => events.map((event, seq) => ({ seq, at: 1_700_000_000_000 + seq, event }));
/** What two whole turns say, in order. */
const FOUR = ["first question", "first answer", "second question", "second answer"];
const TWO_TURNS = records([...turn("first question", "first answer"), ...turn("second question", "second answer")]);

/** Session `s`, "Source", with two whole turns, in `cwd` on the witness; `more` sessions beside it. */
function seed(home: string, more: Record<string, unknown>[] = [], cwd = home) {
  const command = witness(home);
  seedIndex(home, [
    ...more.map((session) => ({ cwd, updated: 1, command, ...session })),
    { id: "s", title: "Source", cwd, updated: 2, command },
  ]);
  seedSession(home, "s", TWO_TURNS);
}

/** A repository with one commit on `main`. */
function repository(cwd: string) {
  mkdirSync(cwd, { recursive: true });
  const git = (...args: string[]) => execFileSync("git", args, { cwd, encoding: "utf8" }).trim();
  git("init", "-q", "-b", "main");
  git("config", "user.email", "t@example.com");
  git("config", "user.name", "t");
  writeFileSync(join(cwd, "tracked.txt"), "base");
  git("add", ".");
  git("commit", "-qm", "first");
  return git;
}
type Git = ReturnType<typeof repository>;
const worktrees = (git: Git) => git("worktree", "list", "--porcelain").match(/^worktree /gm)?.length ?? 0;
/** Makes `setup` the setup script of the project in `cwd`, committed: a worktree made from it has the script too. */
function setupScript(cwd: string, git: Git, setup: string) {
  writeFileSync(join(cwd, "agent.json"), JSON.stringify({ scripts: { setup } }));
  git("add", "agent.json");
  git("commit", "-qm", "setup script");
}

const latest = (home: string, id: string) =>
  readIndex(home)
    .filter((entry) => entry.id === id && entry.kind === undefined)
    .at(-1);
/** What the store holds of session `id`: its index records and whether it has a log. */
const traces = (home: string, id: string) => ({
  index: readIndex(home).filter((entry) => entry.id === id).length,
  log: existsSync(join(home, ".agents", "app", "sessions", `${id}.log`)),
});
const NONE = { index: 0, log: false };
/** What was said in session `id`, prompts and replies in order. */
const conversation = (home: string, id: string) =>
  readSession(home, id)
    .map((record) => record.event as { type: string; text?: string })
    .filter((event) => event.type === "user" || event.type === "agent_text")
    .map((event) => event.text);
/** The side chats the store holds of session `source`, or its forks. */
const branches = (home: string, side = true, source = "s") => [
  ...new Set(
    readIndex(home)
      .filter((entry) => entry.kind === undefined && entry.forked_from === source && (entry.side === true) === side)
      .map((entry) => String(entry.id)),
  ),
];
/** The side chat an action made of `source`: the one that was not there `before`. With `side` false, the fork. */
async function madeAfter(home: string, before: string[] = [], side = true, source = "s") {
  const made = () => branches(home, side, source).filter((id) => !before.includes(id));
  await expect.poll(made, { message: `one ${side ? "side chat" : "fork"} was made` }).toHaveLength(1);
  return made()[0]!;
}
const relations = (page: Page, id: string) => invoke(page, "branch_relations", { id }) as Promise<Relations>;

/** The head of a side chat's thread. A `header` inside a section is no landmark, so it is found by its label. */
const HEAD = 'header[aria-label="Side chat"]';
const QUOTE = "> first answer\n\n";
const row = (page: Page, id: string) => page.locator(`[data-session="${id}"]`);
const field = (thread: Locator) => thread.getByRole("textbox", { name: "Message" });
const act = (head: Locator, name: string) => head.getByRole("button", { name, exact: true });
const forkFrom = (reply: Locator) => reply.getByRole("button", { name: "Fork from this response", exact: true });
/** The question about a worktree's setup script, and one of its three answers. */
const setupQuestion = (page: Page) => page.getByRole("dialog", { name: "Run the worktree setup script?" });
const answer = (page: Page, name: string) => setupQuestion(page).getByRole("button", { name, exact: true });
const lastPrompt = (thread: Locator) => thread.locator('[data-row="user"]').last();
const lastReply = (thread: Locator) => thread.locator('[data-row="text"]').last();

/** Types `text` into the thread's composer and sends it with Enter. */
async function send(thread: Locator, text: string) {
  await field(thread).fill(text);
  await field(thread).press("Enter");
}

/** The app on `home` in a desktop window, with session `s` open in the main view. */
async function open(launch: Launch, home: string) {
  const app = await launch(home);
  const { page } = app;
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Emulation.setDeviceMetricsOverride", {
    width: 1440,
    height: 900,
    deviceScaleFactor: 2,
    mobile: false,
  });
  await expect.poll(() => page.evaluate(() => innerWidth)).toBe(1440);
  await expect(page.locator("main.workspace")).toHaveAttribute("data-compact", "false");
  const main = page.getByTestId("chat");
  await expect(main).toHaveAttribute("data-thread", "s");
  await expect(lastReply(main)).toContainText("second answer");
  return { app, page, main, lane: (id: string) => page.getByTestId(`lane-${id}`) };
}

/** Selects the first reply of the main thread, as a drag over it does, and gives the bar that opens over it. */
async function selectReply(page: Page) {
  const bar = page.getByRole("toolbar", { name: "Selection actions" });
  // A selection left from before is the same text: taken away first, so this one is a new one.
  await page.evaluate(() => getSelection()!.removeAllRanges());
  await expect(bar).toHaveCount(0);
  await page.evaluate(() => {
    const paragraph = document.querySelector('[data-testid="chat"] [data-row="text"] [data-cite-source] p')!;
    const range = document.createRange();
    range.selectNodeContents(paragraph);
    getSelection()!.removeAllRanges();
    getSelection()!.addRange(range);
  });
  await expect(bar).toBeVisible();
  return bar;
}

/** The open thread's details, where its side chats and forks are listed. They fold away when the thread narrows. */
async function details(page: Page) {
  const region = page.getByRole("region", { name: "Thread details", exact: true });
  const toggle = page.getByRole("button", { name: "Toggle thread details panel", exact: true });
  await expect(async () => {
    if ((await toggle.getAttribute("aria-pressed")) !== "true") await toggle.click();
    await expect(region).toBeVisible({ timeout: 1_000 });
  }).toPass();
  return region;
}

/** The right panel, open. */
async function panel(page: Page) {
  const toggle = page.getByRole("button", { name: "Right panel", exact: true });
  if ((await toggle.getAttribute("aria-pressed")) !== "true") await toggle.click();
  await expect(toggle).toHaveAttribute("aria-pressed", "true");
  return toggle;
}

/** `+ → Side chat` in the panel's tab bar. */
async function sideChatFromMenu(page: Page) {
  await panel(page);
  await page.getByRole("button", { name: "New panel tab", exact: true }).click();
  await page.getByRole("menuitem", { name: "Side chat", exact: true }).click();
}

test("/side asks its question in a side chat beside the thread, and Add to chat hands it to the source's next message", async ({
  launch,
}) => {
  const home = newHome();
  seed(home);
  const { app, page, main, lane } = await open(launch, home);

  await send(main, "/side Why twice?");
  const id = await madeAfter(home);
  const side = lane(id);
  const head = side.locator(HEAD);
  await expect(head).toBeVisible();
  await expect(act(head, "Context from Source")).toBeVisible();
  // The question went to the side chat, and its answer came back there.
  await expect(lastPrompt(side)).toContainText("Why twice?");
  await expect(lastReply(side)).toContainText("Answer to: Why twice?");
  // It started from the whole conversation, in its source's folder.
  const asked = prompts(home).at(-1)!;
  expect(asked.own).toBe("Why twice?");
  for (const line of ["User: first question", "Agent: first answer", "User: second question", "Agent: second answer"])
    expect(asked.context).toContain(line);
  expect(startOf(home, asked.session)?.cwd).toBe(home);
  expect(latest(home, id)).toMatchObject({ forked_from: "s", side: true, cwd: home });

  // The source was sent nothing, and nothing of the command stays in it: not a turn, not a row, not a draft.
  expect(prompts(home)).toHaveLength(1);
  expect(conversation(home, "s")).toEqual(FOUR);
  await expect(field(main)).toHaveValue("");
  await expect(main.locator('[data-row="user"]')).toHaveCount(2);
  await expect.poll(() => latest(home, "s")?.draft ?? "").toBe("");
  // A side chat is found beside its source, not among the sessions of the sidebar.
  await expect(row(page, "s")).toBeVisible();
  await expect(row(page, id)).toHaveCount(0);

  // "Add to chat": the side chat is named in its source's composer, once, ready to write after.
  const link = `ade://session/${id}`;
  await expect(act(head, "Add to chat")).not.toHaveAttribute("aria-disabled", "true");
  await act(head, "Add to chat").click();
  await expect(field(main)).toHaveValue(`${link} `);
  await expect(field(main)).toBeFocused();
  await act(head, "Add to chat").click();
  await expect(field(main)).toHaveValue(`${link} `);
  // The side chat stays where it is.
  await expect(head).toBeVisible();

  // The source's next message hands its agent what the side chat found, and keeps only the link itself.
  const next = `${link} What did the side chat find?`;
  await send(main, next);
  await expect(lastReply(main)).toContainText("Answer to:");
  const told = prompts(home).at(-1)!;
  expect(told.own).toBe(next);
  expect(told.context).toContain(`(session ${id})`);
  expect(told.context).toContain("User: Why twice?");
  expect(told.context).toContain("Agent: Answer to: Why twice?");
  await expect.poll(() => conversation(home, "s").slice(-2)).toEqual([next, `Answer to: ${next}`]);
  expect(conversation(home, "s").join("\n")).not.toContain("Why twice?");
  await app.quit();
});

test("/btw during a turn opens a side chat and leaves the turn running, with nothing queued behind it", async ({
  launch,
}) => {
  const home = newHome();
  seed(home);
  const { app, main, lane } = await open(launch, home);
  const stop = main.getByRole("button", { name: "Stop", exact: true });

  await send(main, "hold");
  await expect(stop).toBeVisible();
  await expect.poll(() => prompts(home).map((entry) => entry.own)).toEqual(["hold"]);
  // The side chat reads the log, which hears of the prompt a moment after the agent does.
  await expect.poll(() => conversation(home, "s")).toEqual([...FOUR, "hold"]);

  await send(main, "/btw What now?");
  const id = await madeAfter(home);
  const side = lane(id);
  await expect(lastPrompt(side)).toContainText("What now?");
  await expect(lastReply(side)).toContainText("Answer to: What now?");
  // An agent of its own answered, which was handed the turn that still runs.
  const [held, asked] = prompts(home);
  expect(prompts(home)).toHaveLength(2);
  expect(asked!.own).toBe("What now?");
  expect(asked!.context).toContain("User: hold");
  expect(asked!.pid).not.toBe(held!.pid);

  // The source's turn runs on. The command was not steered into it and does not wait behind it.
  await expect(stop).toBeVisible();
  expect(conversation(home, "s")).toEqual([...FOUR, "hold"]);
  await expect(field(main)).toHaveValue("");
  await stop.click();
  await expect(stop).toHaveCount(0);
  await expect(field(main)).toBeEnabled();
  expect(prompts(home).map((entry) => entry.own)).toEqual(["hold", "What now?"]);
  expect(conversation(home, "s")).toEqual([...FOUR, "hold"]);
  await app.quit();
});

test("Ask in side chat opens one with the selection as its unsent draft, deleted on close only while nobody wrote in it", async ({
  launch,
}) => {
  const home = newHome();
  seed(home);
  const { app, page, main, lane } = await open(launch, home);

  // The selection is the draft, and nothing is sent (CHAT-66).
  await act(await selectReply(page), "Ask in side chat").click();
  const first = await madeAfter(home);
  await expect(field(lane(first))).toHaveValue(QUOTE);
  expect(latest(home, first)).toMatchObject({ draft: QUOTE, forked_from: "s", side: true });
  expect(prompts(home)).toEqual([]);
  // Nothing of its own to add to the source yet, and the head says when there will be.
  await expect(act(lane(first).locator(HEAD), "Add to chat")).toHaveAttribute("aria-disabled", "true");
  // Closed as it opened, it is deleted: nobody wrote in it.
  await act(lane(first).locator(HEAD), "Close side chat").click();
  await expect(lane(first)).toHaveCount(0);
  await expect.poll(() => traces(home, first)).toEqual(NONE);
  expect((await relations(page, "s")).side_chats).toEqual([]);

  // A word under the quote and the pane closed at once: the word is saved before the store is asked, so it stays.
  await act(await selectReply(page), "Ask in side chat").click();
  const second = await madeAfter(home);
  const side = lane(second);
  const question = `${QUOTE}Why is it first?`;
  await expect(field(side)).toHaveValue(QUOTE);
  await field(side).fill(question);
  await act(side.locator(HEAD), "Close side chat").click();
  await expect(side).toHaveCount(0);
  await expect.poll(() => latest(home, second)?.draft).toBe(question);
  expect((await relations(page, "s")).side_chats).toMatchObject([{ id: second, used: true, prompted: false }]);
  expect(prompts(home)).toEqual([]);

  // A closed side chat is found again in its source's details, and opens beside it with what was written.
  await (await details(page)).locator(`[data-branch="${second}"]`).click();
  await expect(side).toBeVisible();
  await expect(field(side)).toHaveValue(question);
  await field(side).press("Enter");
  await expect(lastReply(side)).toContainText("Why is it first?");
  expect(prompts(home)).toHaveLength(1);
  expect(prompts(home)[0]!.own).toContain("Why is it first?");
  expect(prompts(home)[0]!.own).toContain("> first answer");

  // "Open in main view" moves it there, where there is nothing to close and nowhere else to open it.
  await act(side.locator(HEAD), "Open in main view").click();
  await expect(main).toHaveAttribute("data-thread", second);
  await expect(side).toHaveCount(0);
  const head = main.locator(HEAD);
  await expect(act(head, "Delete side chat")).toBeVisible();
  await expect(act(head, "Close side chat")).toHaveCount(0);
  await expect(act(head, "Open in main view")).toHaveCount(0);
  // "Context from" leads back to its source.
  await act(head, "Context from Source").click();
  await expect(main).toHaveAttribute("data-thread", "s");

  // Cmd or Ctrl with the click, and the middle button, open it in the other place: here the main view (CHAT-72).
  await (await details(page)).locator(`[data-branch="${second}"]`).click({ modifiers: ["ControlOrMeta"] });
  await expect(main).toHaveAttribute("data-thread", second);
  await act(head, "Context from Source").click();
  await expect(main).toHaveAttribute("data-thread", "s");
  await (await details(page)).locator(`[data-branch="${second}"]`).click({ button: "middle" });
  await expect(main).toHaveAttribute("data-thread", second);

  // "Delete side chat" asks first, and then the source shows in its place.
  await act(head, "Delete side chat").click();
  const ask = page
    .locator('[role="alertdialog"], [role="dialog"]')
    .filter({ hasText: 'Delete side chat "Side chat"?' });
  await expect(ask).toContainText("This permanently clears its conversation history.");
  await ask.getByRole("button", { name: "Cancel", exact: true }).click();
  await expect(ask).toHaveCount(0);
  expect(latest(home, second)).toBeTruthy();
  await act(head, "Delete side chat").click();
  await ask.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(main).toHaveAttribute("data-thread", "s");
  await expect.poll(() => traces(home, second)).toEqual(NONE);
  expect(conversation(home, "s")).toEqual(FOUR);
  await app.quit();
});

test("the + menu opens an empty side chat; the panel and its tab close and open again around one somebody wrote in", async ({
  launch,
}) => {
  const home = newHome();
  seed(home);
  const { app, page, main, lane } = await open(launch, home);
  const tab = (id: string) => page.locator(`[data-tab="lane:${id}"]`);
  const fromMenu = () => sideChatFromMenu(page);
  const closeTab = async (id: string) => {
    await tab(id).click({ button: "right" });
    await page.getByRole("menuitem", { name: "Close", exact: true }).click();
    await expect(tab(id)).toHaveCount(0);
  };

  // `+ → Side chat`: a side chat with nothing in its draft, a tab of the panel.
  await fromMenu();
  const empty = await madeAfter(home);
  await expect(lane(empty).locator(HEAD)).toBeVisible();
  await expect(tab(empty)).toHaveAttribute("aria-selected", "true");
  await expect(field(lane(empty))).toHaveValue("");
  expect(latest(home, empty)).toMatchObject({ forked_from: "s", side: true });
  // Its tab closed with nothing written: deleted.
  await closeTab(empty);
  await expect.poll(() => traces(home, empty)).toEqual(NONE);
  expect((await relations(page, "s")).side_chats).toEqual([]);

  // One with a draft of the user's own.
  await fromMenu();
  const id = await madeAfter(home);
  const side = lane(id);
  await field(side).fill("An unsent thought");
  // The panel closes and opens again around it: the side chat is as it was.
  const toggle = await panel(page);
  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-pressed", "false");
  await expect(side).toBeHidden();
  await expect(main).toHaveAttribute("data-thread", "s");
  await panel(page);
  await expect(side).toBeVisible();
  await expect(field(side)).toHaveValue("An unsent thought");
  await expect(tab(id)).toHaveAttribute("aria-selected", "true");

  // Its tab closed: kept, as somebody wrote in it. The closed tab comes back, and so does its row in the details.
  await closeTab(id);
  await expect.poll(() => latest(home, id)?.draft).toBe("An unsent thought");
  await page.keyboard.press("ControlOrMeta+Shift+t");
  await expect(side).toBeVisible();
  await expect(field(side)).toHaveValue("An unsent thought");
  await send(side, "A side question");
  await expect(lastReply(side)).toContainText("Answer to: A side question");
  await closeTab(id);
  await (await details(page)).locator(`[data-branch="${id}"]`).click();
  await expect(lastReply(side)).toContainText("Answer to: A side question");
  await app.quit();

  // The window opened again: the side chat is still its source's, with its conversation.
  const again = await open(launch, home);
  await expect(row(again.page, id)).toHaveCount(0);
  expect((await relations(again.page, "s")).side_chats).toMatchObject([{ id, used: true, prompted: true }]);
  await (await details(again.page)).locator(`[data-branch="${id}"]`).click();
  await expect(lastPrompt(again.lane(id))).toContainText("A side question");
  await expect(lastReply(again.lane(id))).toContainText("Answer to: A side question");
  await again.app.quit();
});

test("archiving a session from the sidebar archives its side chats with it, and Undo and Unarchive bring both back", async ({
  launch,
}) => {
  const home = newHome();
  seed(home, [
    { id: "o", title: "Other" },
    { id: "oc", title: "Other's side chat", forked_from: "o", side: true },
    { id: "f", title: "Source fork", forked_from: "s" },
    { id: "c", title: "Why twice?", forked_from: "s", side: true },
  ]);
  for (const id of ["o", "oc", "f", "c"]) seedSession(home, id, TWO_TURNS);
  const { app, page } = await open(launch, home);
  const filed = () => ["s", "c", "f", "o", "oc"].map((id) => latest(home, id)?.archived ?? false);
  const ALL_OPEN = [false, false, false, false, false];
  const SOURCE_AND_ITS_SIDE_CHAT = [true, true, false, false, false];
  const menu = async (id: string, action: string) => {
    await row(page, id).click({ button: "right" });
    await page.getByRole("menuitem", { name: action, exact: true }).click();
  };

  // A fork is a thread of its own in the sidebar; a side chat is not a row there.
  for (const id of ["s", "f", "o"]) await expect(row(page, id)).toBeVisible();
  for (const id of ["c", "oc"]) await expect(row(page, id)).toHaveCount(0);
  expect(filed()).toEqual(ALL_OPEN);

  await menu("s", "Archive");
  await expect.poll(filed).toEqual(SOURCE_AND_ITS_SIDE_CHAT);
  await expect(row(page, "s")).toHaveCount(0);
  // One Undo puts back the session and the side chat that went with it.
  await page.getByRole("button", { name: "Undo", exact: true }).click();
  await expect.poll(filed).toEqual(ALL_OPEN);
  await expect(row(page, "s")).toBeVisible();

  await menu("s", "Archive");
  await expect.poll(filed).toEqual(SOURCE_AND_ITS_SIDE_CHAT);
  // The archive lists the session, still without its side chat as a row, and Unarchive brings both back. The
  // sidebar's own switches show while its footer has the pointer or the focus.
  await page.locator("footer.sidebar-tools button").first().focus();
  await page.getByRole("button", { name: "Show archived", exact: true }).click();
  await expect(row(page, "s")).toBeVisible();
  await expect(row(page, "c")).toHaveCount(0);
  await menu("s", "Unarchive");
  await expect.poll(filed).toEqual(ALL_OPEN);
  expect((await relations(page, "s")).side_chats).toMatchObject([{ id: "c", archived: false }]);
  await app.quit();
});

test("Fork from this response opens a fork up to that reply in a worktree of its own, and is not offered during a turn", async ({
  launch,
}) => {
  const home = newHome();
  const repo = join(home, "repo");
  const git = repository(repo);
  const base = git("rev-parse", "HEAD");
  seed(home, [], repo);
  const { app, page, main } = await open(launch, home);
  const first = main.locator('[data-row="text"]').first();

  await first.hover();
  await forkFrom(first).click();
  const id = await madeAfter(home, [], false);
  // The fork opens in the main view: the conversation up to that reply and nothing after it.
  await expect(main).toHaveAttribute("data-thread", id);
  await expect(main.locator('[data-row="user"]')).toHaveCount(1);
  await expect(lastPrompt(main)).toContainText("first question");
  await expect(lastReply(main)).toContainText("first answer");
  await expect(main).not.toContainText("second");
  await expect.poll(() => latest(home, id)?.setup_status).toBe("ready");
  const fork = latest(home, id)!;
  expect(fork).toMatchObject({ forked_from: "s", title: "Source fork", handoff: true });
  expect(fork.side ?? false).toBe(false);
  expect(conversation(home, id)).toEqual(["first question", "first answer"]);
  // A worktree of its own, from the commit its source is on.
  const cwd = String(fork.cwd);
  expect(cwd).not.toBe(repo);
  expect(git("-C", cwd, "rev-parse", "HEAD")).toBe(base);
  expect(git("worktree", "list", "--porcelain").match(/^worktree /gm)).toHaveLength(2);
  // A fork is a thread of its own in the sidebar, and its source is as it was.
  await expect(row(page, id)).toBeVisible();
  expect(conversation(home, "s")).toEqual(FOUR);
  expect(latest(home, "s")).toMatchObject({ title: "Source", cwd: repo });

  // Its first message goes to an agent in the worktree, with what was copied and nothing after the reply.
  await send(main, "Go on from here.");
  await expect(lastReply(main)).toContainText("Answer to: Go on from here.");
  const asked = prompts(home).at(-1)!;
  expect(asked.own).toBe("Go on from here.");
  expect(asked.context).toContain("User: first question");
  expect(asked.context).toContain("Agent: first answer");
  expect(asked.context).not.toContain("second");
  expect(startOf(home, asked.session)?.cwd).toBe(cwd);

  // "Forked from" in its details leads back, and the source lists it among its forks, which open in the main view.
  await (await details(page)).getByRole("button", { name: "Forked from Source", exact: true }).click();
  await expect(main).toHaveAttribute("data-thread", "s");
  await expect(main.locator('[data-row="user"]')).toHaveCount(2);
  const listed = (await details(page)).getByRole("region", { name: "Lineage", exact: true });
  await listed.locator(`[data-branch="${id}"]`).click();
  await expect(main).toHaveAttribute("data-thread", id);
  await (await details(page)).getByRole("button", { name: "Forked from Source", exact: true }).click();
  await expect(main).toHaveAttribute("data-thread", "s");

  // While a turn runs a reply offers no fork (CMD-06), and offers it again once the turn is over.
  const stop = main.getByRole("button", { name: "Stop", exact: true });
  await send(main, "hold");
  await expect(stop).toBeVisible();
  await first.hover();
  await expect(first.getByRole("button", { name: "Copy message", exact: true })).toBeVisible();
  await expect(forkFrom(first)).toHaveCount(0);
  await stop.click();
  await expect(stop).toHaveCount(0);
  await first.hover();
  await expect(forkFrom(first)).toBeVisible();
  expect(branches(home, false)).toEqual([id]);
  await app.quit();
});

test("the / menu offers /btw, /side and /fork, and /fork opens a fork of the last reply ready to type in", async ({
  launch,
}) => {
  const home = newHome();
  const repo = join(home, "repo");
  repository(repo);
  seed(home, [], repo);
  const { app, page, main } = await open(launch, home);
  const menu = page.getByRole("listbox", { name: "Commands" });
  const listed = (name: string) => menu.getByRole("option").filter({ hasText: name });

  await field(main).fill("/");
  await expect(listed("/side")).toBeVisible();
  await expect(listed("/fork")).toBeVisible();
  // An agent's own /btw is out of reach here, and the row says so.
  await expect(listed("Ask in a side chat, in place of the agent's own /btw")).toBeVisible();

  await field(main).fill("/fo");
  await expect(menu.getByRole("option", { selected: true })).toContainText("/fork");
  await field(main).press("Enter");
  await expect(field(main)).toHaveValue("/fork ");
  await field(main).press("Enter");
  const id = await madeAfter(home, [], false);
  await expect(main).toHaveAttribute("data-thread", id);
  await expect(lastReply(main)).toContainText("second answer");
  await expect(field(main)).toBeFocused();
  await expect(field(main)).toHaveValue("");
  expect(conversation(home, id)).toEqual(FOUR);

  // No agent was asked anything, and the command stays nowhere in the source.
  expect(prompts(home)).toEqual([]);
  expect(conversation(home, "s")).toEqual(FOUR);
  await expect.poll(() => latest(home, "s")?.draft ?? "").toBe("");
  await app.quit();
});

test("/fork in a thread without a reply says so, keeps the command in the field and makes nothing", async ({
  launch,
}) => {
  const home = newHome();
  seed(home, [{ id: "stopped", title: "Stopped" }]);
  seedSession(
    home,
    "stopped",
    records([
      { type: "user", text: "stopped before a reply", attachments: [] },
      { type: "turn_start" },
      { type: "turn_end", stop_reason: "cancelled" },
    ]),
  );
  const { app, page, main } = await open(launch, home);
  await row(page, "stopped").click();
  await expect(main).toHaveAttribute("data-thread", "stopped");

  await send(main, "/fork");
  await expect(main.getByRole("alert")).toContainText("There is no reply to fork from yet.");
  await expect(field(main)).toHaveValue("/fork");
  expect(branches(home, false, "stopped")).toEqual([]);
  expect(conversation(home, "stopped")).toEqual(["stopped before a reply"]);
  expect(prompts(home)).toEqual([]);
  await app.quit();
});

test("Settings → Chat chooses where the next side chat opens, and one that is open stays where it is", async ({
  launch,
}) => {
  const home = newHome();
  seed(home);
  const { app, page, main, lane } = await open(launch, home);
  const stored = () => page.evaluate(() => localStorage.getItem("agent.settings.side-chat.v1"));
  const chatSettings = async () => {
    await page.keyboard.press("ControlOrMeta+Comma");
    const settings = page.getByRole("region", { name: "Settings" });
    await settings
      .getByRole("navigation", { name: "Settings pages" })
      .getByRole("button", { name: "Chat", exact: true })
      .click();
    return settings;
  };
  const done = async (settings: Locator) => {
    await settings.getByRole("button", { name: "Done", exact: true }).click();
    await expect(settings).toHaveCount(0);
  };
  const TITLE = "Open subagents and side chats in";

  // The device's choice is the side panel until it is changed.
  await send(main, "/side One");
  const one = await madeAfter(home);
  await expect(lastReply(lane(one))).toContainText("Answer to: One");
  await expect(main).toHaveAttribute("data-thread", "s");

  const settings = await chatSettings();
  const choice = settings.getByRole("combobox", { name: TITLE });
  await expect(choice).toContainText("Side panel");
  await choice.click();
  await page.getByRole("option", { name: "Main view", exact: true }).click();
  await expect(choice).toContainText("Main view");
  await expect(settings).toContainText("opens it in the side panel instead");
  expect(JSON.parse((await stored()) ?? "{}")).toMatchObject({ sideThreadOpenTarget: "main" });
  await done(settings);

  // The change moved nothing: the side chat that was open is still beside its source.
  await expect(main).toHaveAttribute("data-thread", "s");
  await expect(lane(one).locator(HEAD)).toBeVisible();
  // The next one opens in the main view, with the link back to its source.
  await send(main, "/side Two");
  const two = await madeAfter(home, [one]);
  await expect(main).toHaveAttribute("data-thread", two);
  await expect(lastReply(main)).toContainText("Answer to: Two");
  await expect(lane(two)).toHaveCount(0);
  const head = main.locator(HEAD);
  await expect(act(head, "Close side chat")).toHaveCount(0);
  await act(head, "Context from Source").click();
  await expect(main).toHaveAttribute("data-thread", "s");

  // From the details a click now opens it in the main view, and Cmd or Ctrl with the click beside the thread.
  await (await details(page)).locator(`[data-branch="${two}"]`).click();
  await expect(main).toHaveAttribute("data-thread", two);
  await act(head, "Context from Source").click();
  await expect(main).toHaveAttribute("data-thread", "s");
  await (await details(page)).locator(`[data-branch="${two}"]`).click({ modifiers: ["ControlOrMeta"] });
  await expect(main).toHaveAttribute("data-thread", "s");
  await expect(lane(two).locator(HEAD)).toBeVisible();
  await expect(lastReply(lane(two))).toContainText("Answer to: Two");

  // The row's reset is the default again, and that moves nothing either.
  const back = await chatSettings();
  await back.getByRole("button", { name: "Reset where subagents and side chats open to default" }).click();
  await expect(back.getByRole("combobox", { name: TITLE })).toContainText("Side panel");
  expect(JSON.parse((await stored()) ?? "{}")).toMatchObject({ sideThreadOpenTarget: "panel" });
  await done(back);
  await expect(lane(two).locator(HEAD)).toBeVisible();
  await app.quit();
});

test("@ in the source's composer offers the side chat that has a message of its own, and a pick hands it over", async ({
  launch,
}) => {
  const home = newHome();
  seed(home, [
    { id: "o", title: "Other" },
    { id: "oc", title: "Other's side chat", forked_from: "o", side: true },
  ]);
  for (const id of ["o", "oc"]) seedSession(home, id, TWO_TURNS);
  const { app, page, main, lane } = await open(launch, home);
  const offered = page.locator('[role="option"][data-group="Side chats"]');
  const threads = page.locator('[role="option"][data-group="Threads"]');

  // One side chat with a question of its own, and one nobody wrote in, which has nothing to hand over.
  await send(main, "/side Why twice?");
  const asked = await madeAfter(home);
  await expect(lastReply(lane(asked))).toContainText("Answer to: Why twice?");
  await sideChatFromMenu(page);
  const empty = await madeAfter(home, [asked]);
  await expect(lane(empty).locator(HEAD)).toBeVisible();

  // `@` lists the one with something to say, by its title, and a pick writes its link where the `@` was.
  await field(main).pressSequentially("Compare with @");
  await expect(offered).toHaveCount(1);
  await expect(offered).toContainText("Side chat");
  // The threads it offers are the sidebar's. A side chat is not one of them: not the one nobody wrote in, and not
  // another session's.
  await expect(threads).toHaveCount(1);
  await expect(threads).toContainText("Other");
  await expect(threads).not.toContainText("side chat");
  await offered.click();
  const link = `ade://session/${asked}`;
  await expect(field(main)).toHaveValue(`Compare with ${link} `);
  await expect(offered).toHaveCount(0);

  // The message hands the source's agent what the side chat found, and the thread keeps the link alone.
  await field(main).pressSequentially("please");
  await field(main).press("Enter");
  const next = `Compare with ${link} please`;
  await expect(lastReply(main)).toContainText("Answer to: Compare with");
  const told = prompts(home).at(-1)!;
  expect(told.own).toBe(next);
  expect(told.context).toContain(`(session ${asked})`);
  expect(told.context).toContain("User: Why twice?");
  expect(told.context).toContain("Agent: Answer to: Why twice?");
  await expect.poll(() => conversation(home, "s").slice(-2)).toEqual([next, `Answer to: ${next}`]);
  expect(conversation(home, "s").join("\n")).not.toContain("Why twice?");
  await app.quit();
});

test("Fork from here with a summary starts the fork from the agent's report, and a summary that fails makes nothing", async ({
  launch,
}) => {
  const home = newHome();
  const repo = join(home, "repo");
  const git = repository(repo);
  seed(home, [], repo);
  const { app, page, main } = await open(launch, home);
  const first = main.locator('[data-row="text"]').first();
  const summarize = async () => {
    await first.hover();
    await first.getByRole("button", { name: "More actions", exact: true }).click();
    await page.getByRole("menuitem", { name: "Fork from here with a summary", exact: true }).click();
  };

  // The agent cannot write it: the window says why, and nothing was made of the attempt.
  writeFileSync(join(home, WITNESS, "fail"), "");
  await summarize();
  await expect(page.getByText("Could not fork the thread.", { exact: true })).toBeVisible();
  await expect(page.getByText(/No summary for the fork:/)).toBeVisible();
  await expect(main).toHaveAttribute("data-thread", "s");
  expect(branches(home, false)).toEqual([]);
  expect(worktrees(git)).toBe(1);
  expect(conversation(home, "s")).toEqual(FOUR);
  rmSync(join(home, WITNESS, "fail"));

  await summarize();
  const id = await madeAfter(home, [], false);
  // The fork opens with the report in place of the conversation.
  await expect(main).toHaveAttribute("data-thread", id);
  const report = main.locator('[data-row="report"]');
  await expect(report).toContainText("Report from summary of Source");
  await expect(report).toContainText(SUMMARY);
  await expect(main.locator('[data-row="user"]')).toHaveCount(0);
  await expect(main).not.toContainText("first answer");
  // It was asked of a process of its own, about the kept part only: the source got no turn for it.
  const summary = prompts(home).findLast((entry) => entry.own?.startsWith("Summarize this conversation"))!;
  expect(summary.own).toContain("User: first question");
  expect(summary.own).toContain("Agent: first answer");
  expect(summary.own).not.toContain("second question");
  expect(conversation(home, "s")).toEqual(FOUR);
  await expect(row(page, "s")).toBeVisible();

  // The fork's agent starts from the report, in a worktree of its own, without the conversation itself.
  await expect.poll(() => latest(home, id)?.setup_status).toBe("ready");
  const cwd = String(latest(home, id)?.cwd);
  expect(cwd).not.toBe(repo);
  expect(worktrees(git)).toBe(2);
  await send(main, "Continue.");
  await expect(lastReply(main)).toContainText("Answer to: Continue.");
  const asked = prompts(home).at(-1)!;
  expect(asked.own).toBe("Continue.");
  expect(asked.context).toContain(`Report from summary of Source: ${SUMMARY}`);
  expect(asked.context).not.toContain("first question");
  expect(startOf(home, asked.session)?.cwd).toBe(cwd);
  await app.quit();
});

test("a fork's setup script is shown before anything is made, and runs only when it is approved", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "the setup scripts are sh");
  const home = newHome();
  const repo = join(home, "repo");
  const git = repository(repo);
  const script = "echo done > note.txt";
  setupScript(repo, git, script);
  seed(home, [], repo);
  const { app, page, main } = await open(launch, home);
  const first = main.locator('[data-row="text"]').first();
  const question = setupQuestion(page);
  const forkFromFirst = async () => {
    await first.hover();
    await forkFrom(first).click();
  };
  const toSource = async () => {
    await row(page, "s").click();
    await expect(main).toHaveAttribute("data-thread", "s");
  };
  const folder = (id: string) => String(latest(home, id)?.cwd);

  // The question shows the script as it would run and the file it is from. Nothing is made while it waits, and
  // "Cancel" makes nothing either.
  await forkFromFirst();
  await expect(question).toContainText(script);
  await expect(question).toContainText("agent.json");
  expect(branches(home, false)).toEqual([]);
  expect(worktrees(git)).toBe(1);
  await answer(page, "Cancel").click();
  await expect(question).toHaveCount(0);
  await expect(main).toHaveAttribute("data-thread", "s");
  expect(branches(home, false)).toEqual([]);
  expect(worktrees(git)).toBe(1);

  // "Skip setup": the worktree without the script, which stays unapproved.
  await forkFromFirst();
  await answer(page, "Skip setup").click();
  const skipped = await madeAfter(home, [], false);
  await expect(main).toHaveAttribute("data-thread", skipped);
  await expect.poll(() => latest(home, skipped)?.setup_status).toBe("ready");
  expect(existsSync(join(folder(skipped), "tracked.txt"))).toBe(true);
  expect(existsSync(join(folder(skipped), "note.txt"))).toBe(false);

  // "Run setup": the text that was shown, and nobody is asked about that text again.
  await toSource();
  await forkFromFirst();
  await expect(question).toContainText(script);
  await answer(page, "Run setup").click();
  const ran = await madeAfter(home, [skipped], false);
  await expect(main).toHaveAttribute("data-thread", ran);
  await expect.poll(() => latest(home, ran)?.setup_status).toBe("ready");
  expect(readFileSync(join(folder(ran), "note.txt"), "utf8").trim()).toBe("done");
  await toSource();
  await forkFromFirst();
  const third = await madeAfter(home, [skipped, ran], false);
  await expect(question).toHaveCount(0);
  await expect.poll(() => latest(home, third)?.setup_status).toBe("ready");
  expect(readFileSync(join(folder(third), "note.txt"), "utf8").trim()).toBe("done");
  expect(worktrees(git)).toBe(4);
  expect(conversation(home, "s")).toEqual(FOUR);
  await app.quit();
});

test("CHAT-63: a held prompt starts once the worktree is ready", async ({ launch }) => {
  test.skip(process.platform === "win32", "the setup scripts are sh");
  const home = newHome();
  const repo = join(home, "repo");
  const git = repository(repo);
  setupScript(repo, git, "sleep 7; echo done > note.txt");
  seed(home, [], repo);
  const { app, page, main } = await open(launch, home);
  const first = main.locator('[data-row="text"]').first();
  await first.hover();
  await forkFrom(first).click();
  await answer(page, "Run setup").click();
  const id = await madeAfter(home, [], false);
  await expect(main).toHaveAttribute("data-thread", id);
  await field(main).fill("Check this worktree");
  await field(main).press("Enter");
  await expect(main.getByText("Your message will send when the worktree is ready.")).toBeVisible();
  expect(prompts(home)).toEqual([]);
  await expect.poll(() => latest(home, id)?.setup_status, { timeout: 20000 }).toBe("ready");
  await expect.poll(() => prompts(home).map((item) => item.own)).toEqual(["Check this worktree"]);
  await expect(lastReply(main)).toContainText("Answer to: Check this worktree");
  await app.quit();
});

test("a fork offers its own fork and side chat once its worktree is set up, without a turn in between", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "the setup scripts are sh");
  const home = newHome();
  const repo = join(home, "repo");
  const git = repository(repo);
  // Long enough that the fork's thread is open while its worktree is still being set up.
  setupScript(repo, git, "sleep 6; echo done > note.txt");
  seed(home, [], repo);
  const { app, page, main, lane } = await open(launch, home);
  const first = main.locator('[data-row="text"]').first();

  await first.hover();
  await forkFrom(first).click();
  await answer(page, "Run setup").click();
  const id = await madeAfter(home, [], false);
  await expect(main).toHaveAttribute("data-thread", id);
  await expect(lastReply(main)).toContainText("first answer");
  // Being set up, it offers neither (CHAT-66).
  await expect(act(await selectReply(page), "Ask in side chat")).toHaveCount(0);
  await first.hover();
  await expect(first.getByRole("button", { name: "Copy message", exact: true })).toBeVisible();
  await expect(forkFrom(first)).toHaveCount(0);
  expect(latest(home, id)?.setup_status).toBe("preparing");

  // Set up: both are offered, and nothing was sent or opened again to make them so.
  await expect.poll(() => latest(home, id)?.setup_status, { timeout: 20_000 }).toBe("ready");
  await expect(act(await selectReply(page), "Ask in side chat")).toBeVisible();
  await first.hover();
  await expect(forkFrom(first)).toBeVisible();
  expect(prompts(home)).toEqual([]);

  // Its side chat works where it does: in the fork's worktree, from the fork's conversation.
  await act(await selectReply(page), "Ask in side chat").click();
  const side = await madeAfter(home, [], true, id);
  await expect(field(lane(side))).toHaveValue(QUOTE);
  const cwd = String(latest(home, id)?.cwd);
  expect(cwd).not.toBe(repo);
  expect(latest(home, side)).toMatchObject({ forked_from: id, side: true, cwd });
  expect(conversation(home, side)).toEqual(["first question", "first answer"]);
  expect(branches(home)).toEqual([]);
  await app.quit();
});

test("a fork whose setup failed keeps its history, and offers a side chat once the user continues without it", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "the setup scripts are sh");
  const home = newHome();
  const repo = join(home, "repo");
  const git = repository(repo);
  setupScript(repo, git, "echo about to fail; exit 3");
  seed(home, [], repo);
  const { app, page, main } = await open(launch, home);
  const first = main.locator('[data-row="text"]').first();

  await first.hover();
  await forkFrom(first).click();
  await answer(page, "Run setup").click();
  const id = await madeAfter(home, [], false);
  await expect(main).toHaveAttribute("data-thread", id);
  await expect.poll(() => latest(home, id)?.setup_status).toBe("failed");
  const log = main.locator("details").filter({ hasText: "Worktree setup failed" });
  await expect(log.locator("pre")).toContainText("about to fail");
  await expect(log.locator("pre")).toContainText("exit code 3");
  // The fork is there with its conversation and its worktree, and waits for the user's word on the script.
  await expect(lastReply(main)).toContainText("first answer");
  expect(conversation(home, id)).toEqual(["first question", "first answer"]);
  expect(existsSync(join(String(latest(home, id)?.cwd), "tracked.txt"))).toBe(true);
  expect(worktrees(git)).toBe(2);
  const go = page.getByRole("button", { name: "Continue without setup", exact: true });
  await expect(go).toBeVisible();
  // Not set up: no side chat is offered from it (CHAT-66).
  await expect(act(await selectReply(page), "Ask in side chat")).toHaveCount(0);

  await go.click();
  await expect(go).toHaveCount(0);
  await expect(act(await selectReply(page), "Ask in side chat")).toBeVisible();
  expect(conversation(home, "s")).toEqual(FOUR);
  await app.quit();
});

test("the side chat shortcut opens an empty side chat beside the thread", async ({ launch }) => {
  const home = newHome();
  seed(home);
  const { app, page, main, lane } = await open(launch, home);

  await field(main).click();
  await page.keyboard.press("ControlOrMeta+Alt+Shift+KeyS");
  const id = await madeAfter(home);
  await expect(lane(id).locator(HEAD)).toBeVisible();
  await expect(field(lane(id))).toHaveValue("");
  await expect(main).toHaveAttribute("data-thread", "s");
  expect(latest(home, id)).toMatchObject({ forked_from: "s", side: true, cwd: home });
  expect(prompts(home)).toEqual([]);
  expect(conversation(home, "s")).toEqual(FOUR);
  await app.quit();
});

test("an archived session opens read-only in Settings without a fork or side chat, and offers both again once restored", async ({
  launch,
}) => {
  const home = newHome();
  seed(home);
  const { app, page, main } = await open(launch, home);
  const first = main.locator('[data-row="text"]').first();
  const menu = async (action: string) => {
    await row(page, "s").click({ button: "right" });
    await page.getByRole("menuitem", { name: action, exact: true }).click();
  };

  await first.hover();
  await expect(forkFrom(first)).toBeVisible();
  await menu("Archive");
  await expect.poll(() => latest(home, "s")?.archived ?? false).toBe(true);
  // Its row opens the archive in Settings: it is read there, and nothing is made from it.
  await page.locator("footer.sidebar-tools button").first().focus();
  await page.getByRole("button", { name: "Show archived", exact: true }).click();
  await row(page, "s").click();
  const archive = page.getByRole("list", { name: "Archived sessions" });
  await archive.getByRole("button", { name: "Preview", exact: true }).click();
  const preview = archive.getByRole("region", { name: "Archived conversation" });
  await expect(lastReply(preview)).toContainText("second answer");
  const kept = preview.locator('[data-row="text"]').first();
  await kept.hover();
  await expect(kept.getByRole("button", { name: "Copy message", exact: true })).toBeVisible();
  await expect(forkFrom(kept)).toHaveCount(0);
  await expect(preview.getByRole("button", { name: "Ask in side chat", exact: true })).toHaveCount(0);

  // Out of the archive: both are offered, without a turn in between.
  await archive.getByRole("button", { name: "Unarchive", exact: true }).click();
  await expect.poll(() => latest(home, "s")?.archived ?? false).toBe(false);
  await page.keyboard.press("Escape");
  await row(page, "s").click();
  await expect(main).toHaveAttribute("data-thread", "s");
  await first.hover();
  await expect(forkFrom(first)).toBeVisible();
  await expect(act(await selectReply(page), "Ask in side chat")).toBeVisible();
  expect(conversation(home, "s")).toEqual(FOUR);
  await app.quit();
});

test("deleting a session from the sidebar deletes its side chats with it, and its forks stay", async ({ launch }) => {
  const home = newHome();
  seed(home, [
    { id: "o", title: "Other" },
    { id: "oc", title: "Other's side chat", forked_from: "o", side: true },
    { id: "f", title: "Source fork", forked_from: "s" },
    { id: "c", title: "Why twice?", forked_from: "s", side: true },
  ]);
  for (const id of ["o", "oc", "f", "c"]) seedSession(home, id, TWO_TURNS);
  const { app, page } = await open(launch, home);
  const kept = () => ["s", "c", "f", "o", "oc"].map((id) => traces(home, id).log);
  const ALL = [true, true, true, true, true];
  const ask = page.locator('[role="alertdialog"], [role="dialog"]').filter({ hasText: 'Delete thread "Source"?' });
  const fromMenu = async () => {
    await row(page, "s").click({ button: "right" });
    await page.getByRole("menuitem", { name: "Delete…", exact: true }).click();
    await expect(ask).toBeVisible();
  };

  // "Cancel" deletes nothing.
  await fromMenu();
  await ask.getByRole("button", { name: "Cancel", exact: true }).click();
  await expect(ask).toHaveCount(0);
  expect(kept()).toEqual(ALL);

  // "Delete": the session and the side chat made from it are gone, index record and log. Its fork is a thread of
  // its own and stays, and so does the side chat of another session.
  await fromMenu();
  await ask.getByRole("button", { name: "Delete", exact: true }).click();
  await expect.poll(kept).toEqual([false, false, true, true, true]);
  expect([traces(home, "s"), traces(home, "c")]).toEqual([NONE, NONE]);
  await expect(row(page, "s")).toHaveCount(0);
  await expect(row(page, "f")).toBeVisible();
  await expect(row(page, "o")).toBeVisible();
  // The fork says that its source is gone, and the other session still has its side chat.
  expect((await relations(page, "f")).context).toMatchObject({ id: "s", missing: true });
  expect((await relations(page, "o")).side_chats).toMatchObject([{ id: "oc" }]);
  await app.quit();
});

test("WIN-48: the side chat tab can open in main view, a Diff tab cannot", async ({ launch }) => {
  const home = newHome();
  seed(home);
  const { app, page, main, lane } = await open(launch, home);
  await act(await selectReply(page), "Ask in side chat").click();
  const id = await madeAfter(home);
  await expect(field(lane(id))).toHaveValue(QUOTE);
  const promote = page.getByRole("menuitem", { name: "Open in main view", exact: true });
  await page.locator('[data-tab="diff"]').click({ button: "right" });
  await expect(page.getByRole("menuitem", { name: "Close others" })).toBeVisible();
  await expect(promote).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("menuitem")).toHaveCount(0);
  await page.locator('[data-tab="lane:' + id + '"]').click({ button: "right" });
  await promote.click();
  await expect(main).toHaveAttribute("data-thread", id);
  await expect(lane(id)).toHaveCount(0);
  await expect(field(main)).toHaveValue(QUOTE);
  await app.quit();
});

test("WIN-44: toggling details preserves a running turn, draft and transcript position", async ({ launch }) => {
  const home = newHome();
  seed(home);
  seedSession(
    home,
    "s",
    records([
      ...Array.from({ length: 60 }, (_, i) => turn("q" + i, "a" + i)).flat(),
      ...turn("second question", "second answer"),
    ]),
  );
  const { app, page, main } = await open(launch, home);
  await send(main, "hold");
  const stop = main.getByRole("button", { name: "Stop", exact: true });
  await expect(stop).toBeVisible();
  await field(main).fill("message for later");
  const log = main.getByRole("log");
  const pos = () => log.evaluate((el) => el.scrollTop);
  // The sent prompt takes the top once its row arrives, so the user's scroll is repeated until it holds.
  await log.hover();
  await expect(async () => {
    await page.mouse.wheel(0, -20_000);
    await page.waitForTimeout(300);
    expect(await pos()).toBe(0);
  }).toPass({ timeout: 5000 });
  await page.mouse.wheel(0, 150);
  await expect.poll(pos).toBe(150);
  const details = page.getByRole("region", { name: "Thread details", exact: true });
  const visible = await details.isVisible();
  for (const shown of [!visible, visible]) {
    await page.keyboard.press("ControlOrMeta+Shift+b");
    await expect(details).toBeVisible({ visible: shown });
    await expect(field(main)).toHaveValue("message for later");
    await expect(stop).toBeVisible();
    await expect.poll(pos).toBe(150);
  }
  expect(prompts(home).map((entry) => entry.own)).toEqual(["hold"]);
  await stop.click();
  await app.quit();
});
