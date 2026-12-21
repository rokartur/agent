#!/usr/bin/env node
// Syntetyczny agent ACP dla wzorca T3 Code Nightly 6517. Bez zależności, bez sieci.
// Uruchamia go T3 jako "Local command" (sterownik acpRegistry). Wszystkie dane są sztuczne.
// Scenariusz wybiera pierwsze zdanie wiadomości użytkownika (patrz `scenarioFor`).
//
// Zmienne środowiska (ustawia wrapper bin/synthetic-acp z setup.sh):
//   REF_AGENT_LOG   plik JSONL z każdą wiadomością wejściową i wyjściową
//   REF_AGENT_GATE  plik, którego istnienie wstrzymuje scenariusz "stream slowly"
import fs from "node:fs";
import path from "node:path";
import readline from "node:readline";

const logPath = process.env.REF_AGENT_LOG;
const gatePath = process.env.REF_AGENT_GATE;
const flavor = process.env.REF_FLAVOR ?? "acp";
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const record = (direction, message) => {
  if (!logPath) return;
  // Token mostu MCP (Bearer ...) nie trafia do logu, nawet jeśli to lokalny, krótkotrwały sekret.
  const line = JSON.stringify({ at: Date.now(), direction, message }).replace(/Bearer [A-Za-z0-9._~+/=-]+/g, "Bearer [redacted]");
  fs.appendFileSync(logPath, `${line}\n`);
};
const send = (message) => {
  record("out", message);
  process.stdout.write(`${JSON.stringify({ jsonrpc: "2.0", ...message })}\n`);
};

const sessions = new Map();
let nextSession = 1;
let nextOutbound = 1;
const waiting = new Map();

const ask = (method, params) =>
  new Promise((resolve, reject) => {
    const id = `agent-${nextOutbound++}`;
    waiting.set(id, { resolve, reject });
    send({ id, method, params });
  });

const update = (sessionId, body) =>
  send({ method: "session/update", params: { sessionId, update: body } });
const say = (sessionId, messageId, text) =>
  update(sessionId, { sessionUpdate: "agent_message_chunk", messageId, content: { type: "text", text } });
const think = (sessionId, text) =>
  update(sessionId, { sessionUpdate: "agent_thought_chunk", messageId: "thought", content: { type: "text", text } });
const idle = (sessionId, stopReason) =>
  update(sessionId, { sessionUpdate: "state_update", state: "idle", stopReason });

const colours = [
  { const: "Red", title: "Red", description: "warm" },
  { const: "Blue", title: "Blue", description: "cold" },
  { const: "Green", title: "Green", description: "neutral" },
];

const LOREM = [
  "The workspace is a small TypeScript package with one entry point, a palette module and a test file.",
  "Every function is pure, so the tests need no fixtures and run in a few milliseconds.",
  "The only side effect is the CLI wrapper, which prints the palette as JSON.",
];

function longAnswer(turn) {
  return [
    `### Turn ${turn}: notes on the palette module`,
    "",
    ...LOREM.map((line, index) => `${index + 1}. ${line}`),
    "",
    "The function below is representative. It sorts by hue and keeps the first `count` entries:",
    "",
    "```ts",
    "export function pick(palette: Colour[], count: number): Colour[] {",
    "  return [...palette].sort((a, b) => a.hue - b.hue).slice(0, count);",
    "}",
    "```",
    "",
    "- **Complexity:** `O(n log n)` for the sort.",
    "- **Edge case:** `count` larger than the palette returns every colour.",
    `- **Reference:** synthetic turn ${turn}, no real model involved.`,
  ].join("\n");
}

const streamText = (index) =>
  `Paragraph ${index + 1}. The synthetic provider is streaming this sentence so a capture can show a turn that has not finished yet.\n\n`;

function scenarioFor(text) {
  const lower = text.toLowerCase();
  if (lower.startsWith("pick two colours")) return "colours";
  if (lower.startsWith("stream slowly")) return "stream";
  if (lower.startsWith("run the tests")) return "deny";
  if (lower.startsWith("edit the file")) return "edit";
  if (lower.startsWith("fail now")) return "fail";
  return "long";
}

async function prompt(session, params) {
  const sessionId = params.sessionId;
  const raw = params.prompt
    .filter((block) => block.type === "text")
    .map((block) => block.text)
    .join("\n")
    .trim();
  // T3 owija wiadomość w instrukcje; użytkownik jest w <user_request>.
  const text = /<user_request>\s*([\s\S]*?)\s*<\/user_request>/.exec(raw)?.[1] ?? raw;
  const scenario = scenarioFor(text);
  session.cancelled = false;
  session.turn += 1;
  const messageId = `message-${session.turn}`;
  update(sessionId, { sessionUpdate: "state_update", state: "running" });

  if (scenario === "fail") {
    update(sessionId, { sessionUpdate: "state_update", state: "idle", stopReason: "error" });
    throw Object.assign(new Error("Synthetic provider failure: the model gateway answered 529 (overloaded). Nothing was changed."), {
      code: -32603,
    });
  }

  if (scenario === "colours") {
    think(sessionId, "The user asked for two colours. I need to know which ones before I suggest a third.");
    // Wariant Antigravity (agy ask_question): pole wyboru qN plus tekst "Other" qN_other.
    // Tylko on pozwala w T3 6517 połączyć wielokrotny wybór z własnym tekstem.
    const field = flavor === "antigravity" ? "q1" : "colours";
    const properties = {
      [field]: { type: "array", title: "Colours", description: "Which colours?", items: { anyOf: colours } },
      ...(flavor === "antigravity" ? { q1_other: { type: "string", title: "Other" } } : {}),
    };
    const response = await ask("elicitation/create", {
      sessionId,
      message: "1 question",
      mode: "form",
      requestedSchema: { type: "object", properties },
    });
    if (logPath) fs.appendFileSync(`${logPath}.elicitation`, `${JSON.stringify(response)}\n`);
    const chosen = response?.content?.[field];
    const other = response?.content?.[`${field}_other`];
    say(sessionId, messageId, `Three colours recorded.${chosen ? ` You picked ${chosen.join(", ")}.` : " No colour was picked."}${other ? ` You added ${other}.` : ""}`);
    idle(sessionId, "end_turn");
    return {};
  }

  if (scenario === "deny") {
    update(sessionId, {
      sessionUpdate: "tool_call_update",
      toolCallId: "run-tests",
      title: "Run `bun test`",
      kind: "execute",
      status: "pending",
      rawInput: { command: ["bun", "test"] },
    });
    const response = await ask("session/request_permission", {
      sessionId,
      title: "Run `bun test`",
      subject: {
        type: "tool_call",
        toolCall: { toolCallId: "run-tests", title: "Run `bun test`", kind: "execute", rawInput: { command: ["bun", "test"] } },
      },
      options: [
        { optionId: "allow-once", name: "Allow once", kind: "allow_once" },
        { optionId: "reject-once", name: "Reject", kind: "reject_once" },
      ],
    });
    const allowed = response?.outcome?.outcome === "selected" && response.outcome.optionId === "allow-once";
    update(sessionId, {
      sessionUpdate: "tool_call_update",
      toolCallId: "run-tests",
      status: allowed ? "completed" : "failed",
      rawOutput: allowed ? { stdout: "3 pass\n0 fail\n" } : { error: "permission denied by the user" },
    });
    say(sessionId, messageId, allowed ? "The tests passed: 3 pass, 0 fail." : "I did not run the tests because permission was denied. Tell me if I should try another way.");
    idle(sessionId, "end_turn");
    return {};
  }

  if (scenario === "edit") {
    const cwd = session.cwd;
    const target = path.join(cwd, "src", "palette.ts");
    const before = fs.readFileSync(target, "utf8");
    update(sessionId, {
      sessionUpdate: "tool_call_update",
      toolCallId: "read-palette",
      title: "Read `src/palette.ts`",
      kind: "read",
      status: "completed",
      rawInput: { path: "src/palette.ts" },
      locations: [{ path: "src/palette.ts" }],
    });
    await sleep(150);
    const after = before.replace(
      "export const palette: Colour[] = [",
      "// Violet added in the synthetic edit scenario.\nexport const palette: Colour[] = [\n  { name: \"Violet\", hue: 270 },",
    );
    fs.writeFileSync(target, after);
    fs.writeFileSync(path.join(cwd, "src", "violet.ts"), 'export const violet = { name: "Violet", hue: 270 };\n');
    update(sessionId, {
      sessionUpdate: "tool_call_update",
      toolCallId: "edit-palette",
      title: "Edit `src/palette.ts`",
      kind: "edit",
      status: "completed",
      rawInput: { path: "src/palette.ts" },
      locations: [{ path: "src/palette.ts" }],
    });
    say(sessionId, messageId, "I added Violet to `src/palette.ts` and created `src/violet.ts`. Open the diff to review both files.");
    idle(sessionId, "end_turn");
    return {};
  }

  if (scenario === "stream") {
    for (let index = 0; index < 1500 && !session.cancelled; index += 1) {
      if (index >= 6 && gatePath && !fs.existsSync(gatePath)) break;
      say(sessionId, messageId, streamText(index));
      await sleep(150);
    }
    if (session.cancelled) {
      idle(sessionId, "cancelled");
      return {};
    }
    say(sessionId, messageId, "\n\nStream finished.");
    idle(sessionId, "end_turn");
    return {};
  }

  update(sessionId, {
    sessionUpdate: "tool_call_update",
    toolCallId: `read-${session.turn}`,
    title: "Read `src/palette.ts`",
    kind: "read",
    status: "completed",
    rawInput: { path: "src/palette.ts" },
    locations: [{ path: "src/palette.ts" }],
  });
  say(sessionId, messageId, longAnswer(session.turn));
  idle(sessionId, "end_turn");
  return {};
}

const models = [{ modelId: "synthetic-1", name: "Synthetic 1" }];
const modes = [
  { id: "default", name: "Default" },
  { id: "auto_edit", name: "Auto edit" },
  { id: "yolo", name: "YOLO" },
];
const configOptions = () => [
  { configId: "model", name: "Model", category: "model", type: "select", currentValue: models[0].modelId, options: models.map((m) => ({ value: m.modelId, name: m.name })) },
  { configId: "mode", name: "Mode", category: "mode", type: "select", currentValue: modes[0].id, options: modes.map((m) => ({ value: m.id, name: m.name })) },
];

const handlers = {
  initialize: () => ({
    protocolVersion: 2,
    info: { name: "synthetic-reference-agent", version: "1.5.12" },
    capabilities: {},
    _meta: {
      modelState: {
        currentModelId: "synthetic-1",
        availableModels: models,
      },
    },
  }),
  authenticate: () => ({}),
  "auth/login": () => ({}),
  logout: () => ({}),
  "auth/logout": () => ({}),
  "session/new": (params) => {
    const sessionId = `synthetic-${nextSession++}`;
    sessions.set(sessionId, { cwd: params.cwd ?? process.cwd(), turn: 0, cancelled: false });
    return { sessionId, configOptions: flavor === "antigravity" ? configOptions() : undefined };
  },
  "session/prompt": (params) => {
    const session = sessions.get(params.sessionId);
    if (!session) throw Object.assign(new Error(`Unknown session ${params.sessionId}`), { code: -32002 });
    return prompt(session, params);
  },
  "session/cancel": (params) => {
    const session = sessions.get(params.sessionId);
    if (session) session.cancelled = true;
    return {};
  },
  "session/close": () => ({}),
  "session/set_config_option": () => ({}),
};

const lines = readline.createInterface({ input: process.stdin });
lines.on("line", (line) => {
  if (!line.trim()) return;
  let message;
  try {
    message = JSON.parse(line);
  } catch {
    return;
  }
  record("in", message);
  if (message.method === undefined && message.id !== undefined) {
    const pending = waiting.get(message.id);
    if (!pending) return;
    waiting.delete(message.id);
    if (message.error) pending.reject(Object.assign(new Error(message.error.message), { code: message.error.code }));
    else pending.resolve(message.result);
    return;
  }
  const handler = handlers[message.method];
  if (message.id === undefined) {
    if (handler) Promise.resolve().then(() => handler(message.params ?? {})).catch(() => undefined);
    return;
  }
  if (!handler) {
    send({ id: message.id, error: { code: -32601, message: `Method not found: ${message.method}` } });
    return;
  }
  Promise.resolve()
    .then(() => handler(message.params ?? {}))
    .then((result) => send({ id: message.id, result }))
    .catch((error) => send({ id: message.id, error: { code: error.code ?? -32603, message: String(error.message ?? error) } }));
});
lines.on("close", () => process.exit(0));
