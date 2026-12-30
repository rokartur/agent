// CMD-06, CHAT-66 and CHAT-69 to CHAT-71: forks and side chats on the packaged app, through the commands the page
// calls (`ade/web/src/side-chat-ipc.ts`). What each must do, and at which edges, is in
// `plans/ade-t3-evidence/side-chat.md`.
// - Every session's agent is the witness below, a scripted ACP agent. It writes down the folder it was started in,
//   each prompt it was sent, the user's own words apart from what the window handed over with them, and each picker
//   it was set to. So a test reads what a fork or a side chat really started from.
// - Repositories are real ones under the test's home, and so are the worktrees and their setup scripts.
// - A session server's copies are in `side-chat-serve.e2e.ts`.
import type { Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Branch, BranchOptions, ForkArguments, ForkPlan } from "../src/side-chat-bindings";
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

/** The witness as a session's command under `home`, offering `models` in its picker when there are any. */
function witness(home: string, models = "") {
  const dir = join(home, WITNESS);
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, "agent.cjs"), AGENT);
  if (models) writeFileSync(join(dir, "models"), models);
  return [process.execPath, join(dir, "agent.cjs"), dir];
}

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
