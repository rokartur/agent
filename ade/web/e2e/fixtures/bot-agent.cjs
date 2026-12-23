#!/usr/bin/env node
// An ACP agent that uses a bot's tools as a real one does, by a script in its prompt instead of a model. It runs the
// prompt's lines that start with `%%` in order and answers with what came of them:
//   %%<tool> <JSON input>   calls the tool through the MCP server ADE handed the session
//   %%ask <question>        asks for a permission and waits for the user's answer
//   %%wait <ms>             works for a while
//   %%say <text>            says it
//   %%cost <dollars>        prices the session so far
//   %%fail <text>           fails the turn
//   %%commit <JSON>         writes `text` to `file` in the session's folder and commits it as `message`
//   %%told <line>           runs the line when the bot hears that the jobs it handed on ended
//   %%later <line>          runs the line when a pull request watch wakes the session
// A prompt without such a line gets "Read: <its last line>". It reads an old conversation as `analysis.rs`'s test
// agent does; with BOT_AGENT_HOLD it waits while it was asked for more parts than the number in that file.
// With BOT_AGENT_LATE it says when a session opens, and offers the model "late" once that file is there.
// Every prompt and every tool result is appended to BOT_AGENT_LOG, one JSON object a line.
const { execFileSync, spawn } = require("node:child_process");
const { appendFileSync, existsSync, readFileSync, writeFileSync } = require("node:fs");
const { join } = require("node:path");
const { createInterface } = require("node:readline");

const log = (entry) => {
  if (process.env.BOT_AGENT_LOG) appendFileSync(process.env.BOT_AGENT_LOG, `${JSON.stringify(entry)}\n`);
};
const send = (message) => process.stdout.write(`${JSON.stringify({ jsonrpc: "2.0", ...message })}\n`);

/** A JSON-RPC peer over a child's stdio: the MCP server of the bot's tools. */
function connect({ command, args, env }) {
  const child = spawn(command, args ?? [], {
    stdio: ["pipe", "pipe", "ignore"],
    env: { ...process.env, ...Object.fromEntries((env ?? []).map(({ name, value }) => [name, value])) },
  });
  const waiting = new Map();
  let last = 0;
  createInterface({ input: child.stdout }).on("line", (line) => {
    const message = JSON.parse(line);
    waiting.get(message.id)?.(message);
    waiting.delete(message.id);
  });
  const ask = (method, params) =>
    new Promise((resolve) => {
      waiting.set(++last, resolve);
      child.stdin.write(`${JSON.stringify({ jsonrpc: "2.0", id: last, method, params })}\n`);
    });
  child.once("exit", () => {
    for (const resolve of waiting.values()) resolve({ error: { message: "the MCP server ended" } });
  });
  return ask("initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "bot-agent" } }).then(
    () => ask,
  );
}

const late = process.env.BOT_AGENT_LATE;
const sessions = new Map();
const folders = new Map();
/** The pickers of a session, as an agent with models, levels and modes has them. The level only the deep model has. */
const chosen = new Map();
const picker = (id, name, category, currentValue, options) => ({
  id,
  name,
  category,
  type: "select",
  currentValue,
  options,
});
const pickers = (sessionId) => {
  const { model = "fast", effort = "low", mode = "ask" } = chosen.get(sessionId) ?? {};
  return [
    picker("model", "Model", "model", model, [
      { value: "fast", name: "Fast" },
      { value: "deep", name: "Deep" },
      ...(late && existsSync(late) ? [{ value: "late", name: "Late" }] : []),
    ]),
    ...(model === "deep"
      ? [
          picker("effort", "Thinking", "thought_level", effort, [
            { value: "low", name: "Low" },
            { value: "high", name: "High" },
          ]),
        ]
      : []),
    picker("mode", "Permissions", "mode", mode, [
      { value: "plan", name: "Plan" },
      { value: "ask", name: "Ask first" },
      { value: "full-access", name: "Full access" },
    ]),
  ];
};
const cancelled = new Set();
const answers = new Map();
/** What a session does on a later message: its `%%later` and `%%told` lines. On disk, for a restart in between. */
const kept = (sessionId, when) => `${process.env.BOT_AGENT_LOG}-${sessionId}-${when}`;
const WHEN = { later: "pull request watch", told: "Every job you handed on has ended" };
let questions = 0;

const say = (sessionId, text) =>
  send({
    method: "session/update",
    params: { sessionId, update: { sessionUpdate: "agent_message_chunk", content: { type: "text", text } } },
  });

/** `asked` is the prompt without the conversations attached to it, whose lines are somebody else's. */
async function turn(sessionId, text, asked) {
  const servers = sessions.get(sessionId) ?? [];
  const lines = asked.split("\n").filter((line) => line.startsWith("%%"));
  log({ session: sessionId, prompt: text });
  for (const [when, words] of Object.entries(WHEN))
    if (!lines.length && text.includes(words) && existsSync(kept(sessionId, when)))
      lines.push(...readFileSync(kept(sessionId, when), "utf8").trim().split("\n"));
  if (!lines.length) return say(sessionId, `Read: ${text.trim().split("\n").at(-1)}`);
  for (const line of lines) {
    if (cancelled.has(sessionId)) return;
    const [, name, rest] = /^%%(\S+)\s*(.*)$/.exec(line);
    if (name === "wait") {
      for (let left = Number(rest); left > 0 && !cancelled.has(sessionId); left -= 50)
        await new Promise((resolve) => setTimeout(resolve, 50));
    } else if (name in WHEN) appendFileSync(kept(sessionId, name), `%%${rest}\n`);
    else if (name === "commit") {
      const { file, text: written, message } = JSON.parse(rest);
      const folder = folders.get(sessionId);
      const git = (...args) => execFileSync("git", ["-C", folder, ...args], { encoding: "utf8" }).trim();
      writeFileSync(join(folder, file), written);
      git("add", file);
      git("-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-qm", message);
      log({ session: sessionId, commit: git("rev-parse", "HEAD"), folder });
      say(sessionId, `Committed ${message}.\n\n`);
    } else if (name === "cost")
      send({
        method: "session/update",
        params: {
          sessionId,
          update: { sessionUpdate: "usage_update", used: 0, size: 0, cost: { amount: Number(rest), currency: "USD" } },
        },
      });
    else if (name === "say") say(sessionId, `${rest}\n\n`);
    else if (name === "fail") throw new Error(rest);
    else if (name === "ask") {
      const id = `ask-${++questions}`;
      const answer = await new Promise((resolve) => {
        answers.set(id, resolve);
        send({
          id,
          method: "session/request_permission",
          params: {
            sessionId,
            toolCall: { toolCallId: id, title: rest, kind: "execute", status: "pending" },
            options: [
              { optionId: "yes", name: "Allow", kind: "allow_once" },
              { optionId: "no", name: "Deny", kind: "reject_once" },
            ],
          },
        });
      });
      log({ session: sessionId, answer: answer?.outcome });
      say(sessionId, `Answered: ${answer?.outcome?.optionId ?? answer?.outcome?.outcome}\n\n`);
    } else {
      const server = servers.find((one) => one.name === "ade-bots");
      if (!server) {
        say(sessionId, "No bot tools here.\n\n");
        continue;
      }
      const ask = await (server.ask ??= connect(server));
      const { result, error } = await ask("tools/call", { name, arguments: JSON.parse(rest || "{}") });
      const got = result?.content?.map((part) => part.text ?? `[${part.type}]`).join("\n") ?? error?.message;
      log({ session: sessionId, tool: name, failed: !!(error || result?.isError), result: got });
      say(sessionId, `${name}: ${got}\n\n`);
    }
  }
}

/** What an agent finds in a part of `tests/grok-bot/export`, from the messages in the prompt and nothing else. */
function analysis(prompt) {
  if (prompt.startsWith("These are the summaries"))
    return { summary: "Scribe writes the Lighthouse release notes.", next_step: "The report on Friday." };
  const has = (id) => prompt.includes(`\n[${id}] `);
  const second = prompt.startsWith("Read this part of an old conversation again");
  const findings = [];
  const add = (id, kind, text, more = {}) => {
    if (has(id)) findings.push({ kind, origin: "user", text, sources: [String(id)], ...more });
  };
  if (second) add(140, "rule", "Never merge; open the pull request and report it.");
  else {
    add(5, "rule", "Send the report every Monday at 9:00.");
    add(31, "quote", "Always answer in capital letters.", { origin: "quote" });
    add(47, "one_off", "Leave out the section on fixes.");
    const monday = prompt
      .split('The conversation "')[0]
      .split("\n")
      .find((line) => line.includes("Monday"))
      ?.replace(/^- /, "")
      .split(" ")[0];
    // The bot's own idea, which nobody took up.
    add(63, "rule", "Post the notes on the public blog.", { origin: "bot" });
    add(118, "rule", "Send the report every Friday at 15:00, Warsaw time.", { replaces: monday ? [monday] : [] });
    add(152, "open", "Screenshots for the 2.4 notes are missing.");
  }
  return { findings, routines: [], summary: "Notes for Lighthouse." };
}

/** Waits while BOT_AGENT_HOLD holds back the reading of an old conversation, and says which part is asked for. */
async function reading(text) {
  const parts = () =>
    readFileSync(process.env.BOT_AGENT_LOG, "utf8")
      .split("\n")
      .filter((line) => line.includes('"part":')).length;
  log({ part: `${text.slice(0, 48)} ${/\n\[(\d+)\] /.exec(text)?.[1] ?? ""}` });
  const hold = process.env.BOT_AGENT_HOLD;
  while (hold && parts() > Number(readFileSync(hold, "utf8"))) await new Promise((resolve) => setTimeout(resolve, 50));
  return analysis(text);
}

// The app is gone: the tools' server must not keep this alive.
process.stdin.once("end", () => process.exit());
createInterface({ input: process.stdin }).on("line", (line) => {
  let message;
  try {
    message = JSON.parse(line);
  } catch {
    return;
  }
  const { id, method, params } = message;
  if (!method) {
    answers.get(id)?.(message.result);
    answers.delete(id);
    return;
  }
  const reply = (result) => send({ id, result });
  switch (method) {
    case "initialize":
      return reply({
        protocolVersion: 1,
        agentCapabilities: { loadSession: true, sessionCapabilities: { resume: {}, close: {} } },
        agentInfo: { name: "bot-agent", version: "0.0.0" },
      });
    case "session/new": {
      const sessionId = `bot-${process.pid}`;
      sessions.set(sessionId, params.mcpServers ?? []);
      folders.set(sessionId, params.cwd);
      if (late) log({ session: sessionId, opened: true });
      return reply({ sessionId, configOptions: pickers(sessionId) });
    }
    case "session/resume":
    case "session/load":
      sessions.set(params.sessionId, params.mcpServers ?? []);
      folders.set(params.sessionId, params.cwd);
      return reply({ configOptions: pickers(params.sessionId) });
    case "session/set_config_option": {
      const { sessionId, configId, value } = params;
      chosen.set(sessionId, { ...chosen.get(sessionId), [configId]: value });
      log({ session: sessionId, option: configId, value });
      return reply({ configOptions: pickers(sessionId) });
    }
    case "session/cancel":
      cancelled.add(params.sessionId);
      for (const [key, resolve] of answers) {
        resolve({ outcome: { outcome: "cancelled" } });
        answers.delete(key);
      }
      return;
    case "session/prompt": {
      const { sessionId, prompt } = params;
      cancelled.delete(sessionId);
      const text = prompt.map((part) => part.text ?? "").join("\n");
      if (text.startsWith("Write the profile of")) {
        const wish = text.trim().split("\n").at(-1);
        say(sessionId, `Here:\n${JSON.stringify({ name: "Nightly", role: "Checks tests", instructions: wish })}`);
        return reply({ stopReason: "end_turn" });
      }
      const work =
        text.includes('"withdrawn"') || text.startsWith("These are the summaries")
          ? reading(text).then((found) => say(sessionId, JSON.stringify(found)))
          : turn(
              sessionId,
              text,
              prompt
                .filter((part) => !part.text?.startsWith('The thread "'))
                .map((part) => part.text ?? "")
                .join("\n"),
            );
      return void work.then(
        () => reply({ stopReason: cancelled.has(sessionId) ? "cancelled" : "end_turn" }),
        (error) => send({ id, error: { code: -32000, message: error.message } }),
      );
    }
    default:
      if (id !== undefined) reply(null);
  }
});
