// CMD-06, CHAT-66 and CHAT-69 to CHAT-71: forks and side chats on the packaged app, through the commands the page
// calls (`ade/web/src/side-chat-ipc.ts`). What each must do, and at which edges, is in
// `plans/ade-t3-evidence/side-chat.md`.
// - Every session's agent is the witness below, a scripted ACP agent. It writes down the folder it was started in,
//   each prompt it was sent, the user's own words apart from what the window handed over with them, and each picker
//   it was set to. So a test reads what a fork or a side chat really started from.
// - Repositories are real ones under the test's home, and so are the worktrees and their setup scripts.
// - A session server's copies are in `side-chat-serve.e2e.ts`.
import { byAttention, seedPrefs, sidebarOf, rowMenu } from "./sidebar-helpers";
import type { Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type {
  Branch,
  BranchOptions,
  ForkArguments,
  ForkPlan,
  Inherited,
  Mention,
  Relations,
} from "../src/side-chat-bindings";
import { expect, invoke, newHome, readIndex, readSession, seedIndex, seedSession, test } from "./app";

/** The folder under a test's home with the witness's script, its models and what it was sent. It is not the app's. */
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
  if (own === "mode and tool") {
    const emit = (update) => send({ method: "session/update", params: { sessionId, update } });
    emit({ sessionUpdate: "tool_call", toolCallId: "late", title: "Inspect", kind: "execute", status: "pending" });
    emit({ sessionUpdate: "tool_call_update", toolCallId: "late", rawInput: { command: "echo late-input" }, status: "completed" });
    emit({ sessionUpdate: "current_mode_update", currentModeId: "ask" });
  }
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
    const modes = fs.existsSync(file("modes")) ? { currentModeId: "plan", availableModes: ["plan","ask"].map(id => ({ id, name: id })) } : undefined;
    return send({ id: message.id, result: { sessionId, configOptions: pickers(), modes } });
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

/** Session `s`, "Source", with two whole turns, in `cwd` on the witness. */
function seed(home: string, cwd: string, more: Record<string, unknown>[] = [], extra: Record<string, unknown> = {}) {
  const command = witness(home);
  seedIndex(home, [
    ...more.map((session) => ({ cwd, updated: 1, command, ...session })),
    { id: "s", title: "Source", cwd, updated: 2, command, ...extra },
  ]);
  seedSession(
    home,
    "s",
    records([...turn("first question", "first answer"), ...turn("second question", "second answer")]),
  );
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
const worktrees = (git: (...args: string[]) => string) =>
  git("worktree", "list", "--porcelain").match(/^worktree /gm)?.length ?? 0;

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

/** The model session `id`'s agent is on, as its last pickers in the log say. */
const modelOf = (home: string, id: string) =>
  readSession(home, id)
    .map((record) => record.event as { type: string; options?: { id: string; current: string }[] })
    .findLast((event) => event.type === "config")
    ?.options?.find((option) => option.id === "model")?.current;

const call = <T>(page: Page, command: string, args: Record<string, unknown> = {}) =>
  invoke(page, command, args) as Promise<T>;
/** `u32::MAX`: the whole conversation, with no position to check. */
const WHOLE = 4_294_967_295;
/** Forks session `s` whole, unless `request` says otherwise. */
const fork = (page: Page, request: Partial<ForkArguments> & { id: string }) =>
  call<Branch>(page, "branch_fork", {
    request: { source: "s", turns: WHOLE, expected: null, summary: false, quote: null, consent: null, ...request },
  });
const sideChat = (page: Page, id: string, quote: string | null = null, source = "s") =>
  call<Branch>(page, "branch_side_chat", { source, id, quote });
const options = (page: Page, id: string, started = true) =>
  call<BranchOptions>(page, "branch_options", { id, started });
const ask = (page: Page, id: string, text: string) => call<string>(page, "send_prompt", { id, text, attachments: [] });
const opened = (page: Page) => expect(page.getByTestId("chat")).toHaveAttribute("data-thread", /.+/);
const ready = (home: string, id: string) => expect.poll(() => latest(home, id)?.setup_status).toBe("ready");

const RUNNING = "Wait for the current turn to finish, then fork again. Nothing was created.";
const UNCOMMITTED = "The fork starts from the last commit. Uncommitted changes stay in the original folder.";

test("a fork from a reply holds the conversation up to it, in a worktree from its source's commit", async ({
  launch,
}) => {
  const home = newHome();
  const dir = join(home, "repo");
  const git = repository(dir);
  const base = git("rev-parse", "HEAD");
  seed(home, dir, [], { draft: "an unsent thought" });
  const app = await launch(home);
  const { page } = app;
  await opened(page);

  expect(await call<ForkPlan>(page, "branch_fork_plan", { id: "s" })).toMatchObject({
    worktree: true,
    base,
    setup: null,
  });
  // The page chose a reply in rows older than the log: nothing is made.
  await expect(fork(page, { id: "f0", turns: 1, expected: "second question" })).rejects.toThrow(
    "The conversation changed. Select the reply again.",
  );
  expect(traces(home, "f0")).toEqual(NONE);
  expect(worktrees(git)).toBe(1);

  const made = await fork(page, { id: "f1", turns: 1, expected: "first question" });
  expect(made).toMatchObject({
    id: "f1",
    kind: "fork",
    source: "s",
    title: "Source fork",
    worktree: true,
    turns: 1,
    served: false,
  });
  await ready(home, "f1");
  expect(latest(home, "f1")).toMatchObject({
    cwd: made.cwd,
    forked_from: "s",
    handoff: true,
    title: "Source fork",
    branch: { records: 4, turns: 1, draft: "" },
  });
  // A fork opens empty: its source's draft stays its source's.
  expect(latest(home, "f1")?.draft ?? "").toBe("");
  expect(made.cwd).not.toBe(dir);
  expect(git("-C", made.cwd, "rev-parse", "HEAD")).toBe(base);
  expect(worktrees(git)).toBe(2);
  expect(conversation(home, "f1")).toEqual(["first question", "first answer"]);
  // A second click with the same id cannot make a second fork.
  await expect(fork(page, { id: "f1", turns: 1, expected: "first question" })).rejects.toThrow(
    "That session already exists.",
  );

  // Its first prompt hands what was copied to a new agent in the worktree, and nothing after the reply.
  expect(await ask(page, "f1", "Go on from here.")).toBe("end_turn");
  const first = prompts(home).at(-1)!;
  expect(first.own).toBe("Go on from here.");
  expect(first.context).toContain("User: first question");
  expect(first.context).toContain("Agent: first answer");
  expect(first.context).not.toContain("second");
  expect(startOf(home, first.session)?.cwd).toBe(made.cwd);
  await expect.poll(() => latest(home, "f1")?.handoff ?? false).toBe(false);
  expect(await ask(page, "f1", "And again.")).toBe("end_turn");
  expect(prompts(home).at(-1)).toMatchObject({ own: "And again.", context: "" });

  // Uncommitted work stays where it is, and the fork says so.
  writeFileSync(join(dir, "tracked.txt"), "edited, not committed");
  expect((await call<ForkPlan>(page, "branch_fork_plan", { id: "s" })).note).toBe(UNCOMMITTED);
  const whole = await fork(page, { id: "f2", quote: "> first answer\n\n" });
  expect(whole).toMatchObject({ worktree: true, turns: 2, note: UNCOMMITTED });
  await ready(home, "f2");
  expect(readFileSync(join(whole.cwd, "tracked.txt"), "utf8")).toBe("base");
  expect(readFileSync(join(dir, "tracked.txt"), "utf8")).toBe("edited, not committed");
  expect(conversation(home, "f2")).toEqual(FOUR);
  expect(latest(home, "f2")?.draft).toBe("> first answer\n\n");

  // The source is as it was, and knows its forks.
  expect(conversation(home, "s")).toEqual(FOUR);
  expect(latest(home, "s")).toMatchObject({ title: "Source", cwd: dir, draft: "an unsent thought" });
  expect(latest(home, "s")?.forked_from ?? "").toBe("");
  const relations = await call<Relations>(page, "branch_relations", { id: "s" });
  expect(relations.context).toBeNull();
  expect(relations.side_chats).toEqual([]);
  expect(relations.forks.map((related) => related.id).sort()).toEqual(["f1", "f2"]);
  expect((await call<Relations>(page, "branch_relations", { id: "f1" })).context).toEqual({
    id: "s",
    title: "Source",
    kind: "fork",
    archived: false,
    used: true,
    prompted: true,
    missing: false,
  });
  await app.quit();
});

test("a fork's setup script runs only in the text that was approved, and a failed one leaves the fork its history", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "the setup scripts are sh");
  const home = newHome();
  const dir = join(home, "repo");
  const git = repository(dir);
  const project = (setup: string) => {
    writeFileSync(join(dir, "agent.json"), JSON.stringify({ scripts: { setup } }));
    git("add", "agent.json");
    git("commit", "-qm", "setup script");
  };
  const script = "echo done > note.txt";
  project(script);
  seed(home, dir);
  const app = await launch(home);
  const { page } = app;
  await opened(page);
  const asked = async () => (await call<ForkPlan>(page, "branch_fork_plan", { id: "s" })).setup;
  expect(await asked()).toEqual({ script, file: "agent.json" });

  // The text changed between the question and the answer: nothing is made.
  await expect(fork(page, { id: "f1", consent: "echo other > note.txt" })).rejects.toThrow("The setup script changed.");
  expect(traces(home, "f1")).toEqual(NONE);
  expect(worktrees(git)).toBe(1);

  // "Skip setup": the worktree without the script, which stays unapproved.
  const skipped = await fork(page, { id: "f2" });
  await ready(home, "f2");
  expect(existsSync(join(skipped.cwd, "tracked.txt"))).toBe(true);
  expect(existsSync(join(skipped.cwd, "note.txt"))).toBe(false);
  expect(await asked()).toEqual({ script, file: "agent.json" });

  // "Run setup": exactly the approved text, and no question about that text again.
  const ran = await fork(page, { id: "f3", consent: script });
  await ready(home, "f3");
  expect(readFileSync(join(ran.cwd, "note.txt"), "utf8").trim()).toBe("done");
  expect(await asked()).toBeNull();

  // A script that fails: the fork keeps its conversation and its worktree, and waits for the user's decision.
  const broken = "echo about to fail; exit 3";
  project(broken);
  expect(await asked()).toEqual({ script: broken, file: "agent.json" });
  const failed = await fork(page, { id: "f4", turns: 1, expected: "first question", consent: broken });
  await expect.poll(() => latest(home, "f4")?.setup_status).toBe("failed");
  expect(latest(home, "f4")).toMatchObject({ forked_from: "s", title: "Source fork", cwd: failed.cwd });
  expect(conversation(home, "f4")).toEqual(["first question", "first answer"]);
  expect(existsSync(join(failed.cwd, "tracked.txt"))).toBe(true);
  await expect(ask(page, "f4", "Go on.")).rejects.toThrow("Setup failed.");
  // CHAT-66: a side chat is offered once the worktree is set up.
  expect((await options(page, "f4")).side_chat).toBe("Side chats are not ready yet. Try again in a moment.");
  await expect(sideChat(page, "c1", null, "f4")).rejects.toThrow("Side chats are not ready yet.");
  expect(traces(home, "c1")).toEqual(NONE);
  expect(conversation(home, "s")).toEqual(FOUR);
  await app.quit();
});

test("a fork from a summary starts from the agent's report, and a summary that fails makes nothing", async ({
  launch,
}) => {
  const home = newHome();
  const dir = join(home, "repo");
  const git = repository(dir);
  seed(home, dir);
  const app = await launch(home);
  const { page } = app;
  await opened(page);
  expect((await options(page, "s")).summary).toBe("");

  writeFileSync(join(home, WITNESS, "fail"), "");
  await expect(fork(page, { id: "f1", turns: 1, expected: "first question", summary: true })).rejects.toThrow(
    "No summary for the fork:",
  );
  expect(traces(home, "f1")).toEqual(NONE);
  expect(worktrees(git)).toBe(1);
  expect(conversation(home, "s")).toEqual(FOUR);
  rmSync(join(home, WITNESS, "fail"));

  const made = await fork(page, { id: "f2", turns: 1, expected: "first question", summary: true });
  expect(made).toMatchObject({ kind: "fork", source: "s", worktree: true, turns: 1 });
  await ready(home, "f2");
  // The summary was asked of a process of its own, about the kept part only: the source got no turn for it.
  const summary = prompts(home).findLast((entry) => entry.own?.startsWith("Summarize this conversation"))!;
  expect(summary.own).toContain("User: first question");
  expect(summary.own).toContain("Agent: first answer");
  expect(summary.own).not.toContain("second question");
  expect(conversation(home, "s")).toEqual(FOUR);
  expect(readSession(home, "f2")[0]?.event).toMatchObject({
    type: "report",
    session: "s",
    title: "summary of Source",
    text: SUMMARY,
  });
  expect(conversation(home, "f2")).toEqual([]);

  // The fork's agent starts from the report, in the worktree, without the conversation itself.
  expect(await ask(page, "f2", "Continue.")).toBe("end_turn");
  const first = prompts(home).at(-1)!;
  expect(first.own).toBe("Continue.");
  expect(first.context).toContain(`Report from summary of Source: ${SUMMARY}`);
  expect(first.context).not.toContain("first question");
  expect(startOf(home, first.session)?.cwd).toBe(made.cwd);
  await app.quit();
});

test("a fork waits for its source's turn, and a side chat answers beside it without ending it", async ({ launch }) => {
  const home = newHome();
  seed(home, home);
  const app = await launch(home);
  const { page } = app;
  await opened(page);

  // The source's turn, held until it is cancelled. A failed step below is the error the run reports, not this one.
  const held = ask(page, "s", "hold");
  held.catch(() => {});
  await expect.poll(() => prompts(home).some((entry) => entry.own === "hold")).toBe(true);
  // The held turn is in the log before anything is copied from it.
  await expect
    .poll(() => (readSession(home, "s").at(-1)?.event as { type: string } | undefined)?.type)
    .toBe("turn_start");
  expect(await options(page, "s")).toMatchObject({ fork: RUNNING, summary: RUNNING, side_chat: "" });
  await expect(fork(page, { id: "f1" })).rejects.toThrow(RUNNING);
  expect(traces(home, "f1")).toEqual(NONE);

  const side = await sideChat(page, "c1");
  expect(side).toMatchObject({
    id: "c1",
    kind: "side",
    source: "s",
    title: "Side chat",
    cwd: home,
    worktree: false,
    turns: 3,
    served: false,
    note: "",
  });
  expect(latest(home, "c1")).toMatchObject({ forked_from: "s", side: true, handoff: true, title: "Side chat" });
  // The copy ends the turn it was taken in: the side chat neither works nor waits on a request nobody asked it.
  expect(readSession(home, "c1").at(-1)?.event).toMatchObject({ type: "turn_end", stop_reason: "end_turn" });
  expect(await options(page, "c1")).toMatchObject({
    kind: "side",
    source: "s",
    fork: "",
    side_chat: "Side chats cannot start side chats.",
  });
  await expect(sideChat(page, "c2", null, "c1")).rejects.toThrow("Side chats cannot start side chats.");
  expect(traces(home, "c2")).toEqual(NONE);

  // `/btw` and `/side` with a question: answered by a second agent in the same folder, with the conversation so far.
  expect(await ask(page, "c1", "What is held?")).toBe("end_turn");
  const asked = prompts(home).at(-1)!;
  expect(asked.own).toBe("What is held?");
  for (const line of [
    "User: first question",
    "Agent: first answer",
    "User: second question",
    "Agent: second answer",
    "User: hold",
  ])
    expect(asked.context).toContain(line);
  expect(asked.pid).not.toBe(prompts(home).find((entry) => entry.own === "hold")!.pid);
  expect(startOf(home, asked.session)?.cwd).toBe(home);
  await expect.poll(() => conversation(home, "c1").slice(-2)).toEqual(["What is held?", "Answer to: What is held?"]);

  // The source still works, and nothing of the side chat reached it.
  expect((await options(page, "s")).fork).toBe(RUNNING);
  expect(conversation(home, "s")).toEqual([...FOUR, "hold"]);
  await call(page, "cancel_turn", { id: "s" });
  expect(await held).toBe("cancelled");
  expect(conversation(home, "s")).toEqual([...FOUR, "hold"]);
  await expect.poll(async () => (await options(page, "s")).fork).toBe("");
  await app.quit();
});

test("a side chat opens with the quote unsent, is deleted when closed unused and kept once written in", async ({
  launch,
}) => {
  const home = newHome();
  seed(home, home);
  const app = await launch(home);
  const { page } = app;
  await opened(page);

  await sideChat(page, "c1");
  await expect(call(page, "branch_mention", { id: "c1" })).rejects.toThrow("Available after the first message.");
  expect((await call<Relations>(page, "branch_relations", { id: "s" })).side_chats).toEqual([
    { id: "c1", title: "Side chat", kind: "side", archived: false, used: false, prompted: false, missing: false },
  ]);
  expect(await call<boolean>(page, "branch_close", { id: "c1" })).toBe(true);
  expect(traces(home, "c1")).toEqual(NONE);
  // Closed meanwhile: its pickers have nothing left to set, and nobody is told of an error.
  expect(await call<Inherited>(page, "branch_inherit", { id: "c1" })).toEqual({ set: [], left: [] });

  // "Ask in side chat": the quote is the draft and nothing is sent (CHAT-66). Still nobody wrote in it.
  const quote = "> first answer\n\n";
  await sideChat(page, "c2", quote);
  expect(latest(home, "c2")).toMatchObject({ draft: quote, forked_from: "s", side: true, branch: { draft: quote } });
  expect(conversation(home, "c2")).toEqual(FOUR);
  expect(await call<boolean>(page, "branch_close", { id: "c2" })).toBe(true);
  expect(traces(home, "c2")).toEqual(NONE);

  // A word under the quote makes it the user's: closing its tab keeps it.
  await sideChat(page, "c3", quote);
  await call(page, "save_draft", { id: "c3", draft: `${quote}Why?` });
  expect(await call<boolean>(page, "branch_close", { id: "c3" })).toBe(false);
  expect(latest(home, "c3")?.draft).toBe(`${quote}Why?`);
  expect((await call<Relations>(page, "branch_relations", { id: "s" })).side_chats).toMatchObject([
    { id: "c3", used: true, prompted: false },
  ]);

  // Only a side chat is closed away or deleted here.
  expect(await call<boolean>(page, "branch_close", { id: "s" })).toBe(false);
  await expect(call(page, "branch_delete", { id: "s" })).rejects.toThrow("Only a side chat can be changed here.");
  expect(conversation(home, "s")).toEqual(FOUR);
  await call(page, "branch_delete", { id: "c3" });
  expect(traces(home, "c3")).toEqual(NONE);
  await expect(call(page, "branch_delete", { id: "c3" })).rejects.toThrow("This side chat was already deleted.");
  // Nothing above was sent to any agent.
  expect(prompts(home)).toEqual([]);
  await app.quit();
});

test("CHAT-43: a late tool input and mode update reach the call and picker", async ({ launch }) => {
  const home = newHome();
  seed(home, home);
  writeFileSync(join(home, WITNESS, "modes"), "");
  const { page } = await launch(home);
  await opened(page);
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Emulation.setDeviceMetricsOverride", {
    width: 1640,
    height: 920,
    deviceScaleFactor: 1,
    mobile: false,
    dontSetVisibleSize: true,
  });
  const thread = page.getByTestId("chat");
  expect(await ask(page, "s", "mode and tool")).toBe("end_turn");
  await expect(thread.getByRole("button", { name: /^Mode: ask$/i })).toBeVisible();
  const footer = thread
    .locator('[data-row="footer"]')
    .getByRole("button", { name: /^Worked for/ })
    .last();
  if (await footer.isVisible()) await footer.click();
  await thread.getByRole("button", { name: /1 tool call: Inspect/ }).click();
  await thread.getByRole("button", { name: "Inspect", exact: true }).click();
  await expect(thread.locator('[data-row="tools"]')).toContainText("echo late-input");
});

test("CHAT-26: selecting and dropping the same thread sends its context once", async ({ launch }) => {
  const home = newHome();
  seed(home, home, [{ id: "helper", title: "Helper thread" }]);
  seedSession(home, "helper", records(turn("Original input", "Original reply")));
  const { page } = await launch(home);
  await opened(page);
  const field = page.getByTestId("chat").getByRole("textbox", { name: "Message" });
  await field.pressSequentially("@Help");
  await page.getByRole("option", { name: /Helper thread/ }).click();
  await expect(field).toHaveValue("@thread:helper ");
  const [row, onto] = [(await page.locator('[data-session="helper"]').boundingBox())!, (await field.boundingBox())!];
  await page.mouse.move(row.x + 40, row.y + row.height / 2);
  await page.mouse.down();
  await page.mouse.move(onto.x + 20, onto.y + onto.height / 2, { steps: 8 });
  await page.mouse.up();
  await expect(field).toHaveValue("@thread:helper @thread:helper ");
  await field.press("Enter");
  await expect.poll(() => prompts(home).at(-1)?.context).toContain("User: Original input");
  const sentPrompt = prompts(home).at(-1)!;
  expect(sentPrompt.context?.match(/Agent: Original reply/g)).toHaveLength(1);
  expect(sentPrompt.own?.trim()).toBe("@thread:helper @thread:helper");
});

test("a side chat is added to its source's next message, and the sidebar files and deletes it with its source", async ({
  launch,
}) => {
  const home = newHome();
  seed(home, home);
  const app = await launch(home);
  const { page } = app;
  await opened(page);

  await sideChat(page, "c1");
  expect(await ask(page, "c1", "A side question")).toBe("end_turn");
  await expect.poll(() => conversation(home, "c1").at(-1)).toBe("Answer to: A side question");
  const mention = await call<Mention>(page, "branch_mention", { id: "c1" });
  expect(mention).toEqual({ parent: "s", link: "ade://session/c1", title: "Side chat" });
  // Written in: closing its tab keeps it.
  expect(await call<boolean>(page, "branch_close", { id: "c1" })).toBe(false);

  // "Add to chat": the source's next message names the side chat, and only its agent gets the conversation.
  expect(await ask(page, "s", `Use what we found ${mention.link}`)).toBe("end_turn");
  const told = prompts(home).at(-1)!;
  expect(told.own).toBe("Use what we found ade://session/c1");
  expect(told.context).toContain("(session c1)");
  expect(told.context).toContain("User: A side question");
  expect(told.context).toContain("Agent: Answer to: A side question");
  await expect
    .poll(() => conversation(home, "s").slice(-2))
    .toEqual(["Use what we found ade://session/c1", "Answer to: Use what we found ade://session/c1"]);
  // A session cannot attach itself, and a link to nothing attaches nothing.
  expect(await ask(page, "s", "See ade://session/s and ade://session/gone")).toBe("end_turn");
  expect(prompts(home).at(-1)?.context).toBe("");

  // The sidebar's Archive, Undo, Unarchive and Delete take a session's side chats with it, and never its forks.
  await sideChat(page, "c2");
  const forked = await fork(page, { id: "f1" });
  expect(forked).toMatchObject({
    worktree: false,
    cwd: home,
    note: "This folder is not a Git repository, so the fork works in the same folder.",
  });
  const archived = () => ["s", "c1", "c2", "f1"].map((id) => latest(home, id)?.archived ?? false);
  const file = (to: boolean) =>
    call<{ id: string }[]>(page, "file_sessions", { ids: ["s"], section: null, archived: to });
  const before = await file(true);
  expect(before.map((filed) => filed.id).sort()).toEqual(["c1", "c2", "s"]);
  expect(archived()).toEqual([true, true, true, false]);
  await call(page, "restore_sessions", { filed: before });
  expect(archived()).toEqual([false, false, false, false]);
  await file(true);
  await file(false);
  expect(archived()).toEqual([false, false, false, false]);
  const deleted = await call<string[]>(page, "sidebar_views_delete", { ids: ["s"] });
  expect(deleted.sort()).toEqual(["c1", "c2", "s"]);
  expect([traces(home, "s"), traces(home, "c1"), traces(home, "c2")]).toEqual([NONE, NONE, NONE]);
  // The fork is a session of its own: it outlives its source, and says that the source is gone.
  expect(latest(home, "f1")).toMatchObject({ forked_from: "s", title: "Source fork" });
  expect(conversation(home, "f1").slice(0, 4)).toEqual(FOUR);
  const left = await call<Relations>(page, "branch_relations", { id: "f1" });
  expect(left.context).toMatchObject({ id: "s", missing: true });
  await app.quit();
});

test("a side chat starts on its source's model, and says which picker it could not take", async ({ launch }) => {
  const home = newHome();
  seed(home, home);
  witness(home, "alpha,beta");
  const app = await launch(home);
  const { page } = app;
  await opened(page);

  // The source's agent offers two models, and the user chose the second.
  await call(page, "warm_session", { id: "s" });
  await expect(async () => {
    await call(page, "set_option", { id: "s", option: { id: "model" }, value: "beta" });
  }).toPass();
  const chosen = () => sent(home).filter((entry) => entry.method === "session/set_config_option");
  expect(chosen().map((entry) => entry.value)).toEqual(["beta"]);
  await expect.poll(() => modelOf(home, "s")).toBe("beta");

  await sideChat(page, "c1");
  expect(await call<Inherited>(page, "branch_inherit", { id: "c1" })).toEqual({ set: ["Model"], left: [] });
  // A second agent, set to the same model before its first prompt.
  expect(chosen().map((entry) => entry.value)).toEqual(["beta", "beta"]);
  expect(new Set(chosen().map((entry) => entry.pid)).size).toBe(2);
  await expect.poll(() => modelOf(home, "c1")).toBe("beta");
  expect(await call<Inherited>(page, "branch_inherit", { id: "c1" })).toEqual({ set: [], left: [] });

  // An agent that no longer offers the source's model keeps its own, and the side chat is told which picker.
  writeFileSync(join(home, WITNESS, "models"), "alpha,gamma");
  await sideChat(page, "c2");
  expect(await call<Inherited>(page, "branch_inherit", { id: "c2" })).toEqual({ set: [], left: ["Model"] });
  expect(chosen()).toHaveLength(2);
  await app.quit();
});

test("a session says why it cannot branch, and the commands refuse the same", async ({ launch }) => {
  const home = newHome();
  seed(home, home, [
    { id: "empty", title: "Empty" },
    { id: "filed", title: "Filed", archived: true },
  ]);
  seedSession(home, "filed", records(turn("an old question", "an old answer")));
  const app = await launch(home);
  const { page } = app;
  await opened(page);

  expect(await options(page, "s")).toEqual({
    kind: null,
    source: "",
    fork: "",
    side_chat: "",
    summary: "",
    served: false,
  });
  // Before the first message there is nothing to copy. The page's word for it is a hint: the log is read again.
  expect(await options(page, "empty", false)).toMatchObject({
    fork: "Nothing to fork yet. Send a message first.",
    side_chat: "Side chats start after the first message.",
  });
  await expect(fork(page, { source: "empty", id: "f1" })).rejects.toThrow("Nothing to fork yet.");
  await expect(sideChat(page, "c1", null, "empty")).rejects.toThrow("Side chats start after the first message.");
  expect(await options(page, "filed")).toMatchObject({
    fork: "Unarchive the session before forking it.",
    side_chat: "Unarchive the session before starting a side chat.",
  });
  await expect(fork(page, { source: "filed", id: "f2" })).rejects.toThrow("Unarchive the session before forking it.");
  await expect(sideChat(page, "c2", null, "filed")).rejects.toThrow(
    "Unarchive the session before starting a side chat.",
  );
  // An id names a branch, a folder and a log file.
  await expect(sideChat(page, "../c3")).rejects.toThrow("is not a valid session id");
  await expect(fork(page, { id: "f 3" })).rejects.toThrow("is not a valid session id");
  await expect(sideChat(page, "c4", "x".repeat(100_001))).rejects.toThrow("The selection is too long to quote.");
  await expect(options(page, "gone")).rejects.toThrow("The source session was closed.");
  await expect(fork(page, { source: "gone", id: "f5" })).rejects.toThrow("The source session was closed.");

  const sessions = readIndex(home)
    .filter((entry) => entry.kind === undefined)
    .map((entry) => String(entry.id));
  expect([...new Set(sessions)].sort()).toEqual(["empty", "filed", "s"]);
  for (const id of ["f1", "c1", "f2", "c2", "c3", "c4", "f5"]) expect(traces(home, id)).toEqual(NONE);
  expect(existsSync(join(home, ".agents", "app", "c3.log"))).toBe(false);
  await app.quit();
});

test("BAR-61 the first fork groups its source, side chats stay separate and removal survives another fork", async ({
  launch,
}) => {
  const home = newHome();
  seed(home, home);
  seedPrefs(home, { threadGroupsEnabled: true });
  const app = await launch(home);
  await opened(app.page);
  await sideChat(app.page, "side1");
  expect(sidebarOf(home, "s").group).toBeUndefined();
  await fork(app.page, { id: "fork1" });
  const group = sidebarOf(home, "s").group;
  expect(group).toBeTruthy();
  expect(sidebarOf(home, "fork1").group).toBe(group);
  await sideChat(app.page, "side2");
  expect(sidebarOf(home, "side2").group).toBeUndefined();
  await app.quit();
  const next = await launch(home);
  await byAttention(next.page);
  await expect(next.page.locator(".sb-group")).toContainText("Source");
  await rowMenu(next.page, "fork1", "Organize", "Remove from group");
  await expect.poll(() => sidebarOf(home, "fork1").groupRemoved).toBe(true);
  await fork(next.page, { id: "fork2" });
  expect(sidebarOf(home, "fork2").group).toBe(group);
  await next.quit();
  const reopened = await launch(home);
  await opened(reopened.page);
  expect(sidebarOf(home, "fork1").group).toBeUndefined();
  expect(sidebarOf(home, "fork2").group).toBe(group);
  await reopened.quit();
});

test("BAR-61 a fork in a new Git worktree joins the existing source group after setup", async ({ launch }) => {
  const home = newHome();
  const dir = join(home, "repo");
  repository(dir);
  seed(home, dir, [], { sidebar: { group: "work" } });
  seedPrefs(home, {
    threadGroupsEnabled: true,
    threadGroups: [{ id: "work", name: "Work", icon: "W", color: "teal" }],
  });
  const app = await launch(home);
  await opened(app.page);
  const made = await fork(app.page, { id: "workfork" });
  expect(made.worktree).toBe(true);
  await ready(home, "workfork");
  expect(sidebarOf(home, "workfork").group).toBe("work");
  expect(sidebarOf(home, "s").group).toBe("work");
  await app.quit();
});
