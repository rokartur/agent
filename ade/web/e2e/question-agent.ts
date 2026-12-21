import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

/** One question of the scripted agent: the `message` and `requestedSchema` of its `elicitation/create`. */
export type Asks = { message: string; schema: unknown };

/** The folder under a test's home with the agent's script, its forms and the answers it got. It is not the app's. */
export const AGENT_DIR = "question-agent";

// Plain CommonJS, run by the Node that runs Playwright: the Node of a CI runner may not run TypeScript. It speaks ACP
// on stdio as far as `ade-core` asks: initialize, session/new, session/prompt, and its own elicitation/create.
const AGENT = String.raw`
const fs = require("node:fs");
const [formsPath, answersPath] = process.argv.slice(2);
const forms = JSON.parse(fs.readFileSync(formsPath, "utf8"));
const send = (message) => process.stdout.write(JSON.stringify({ jsonrpc: "2.0", ...message }) + "\n");
const waiting = new Map();
let asked = 0;

const ask = (sessionId, name) =>
  new Promise((resolve) => {
    const id = "ask-" + ++asked;
    waiting.set(id, resolve);
    const { message, schema } = forms[name];
    send({ id, method: "elicitation/create", params: { sessionId, mode: "form", message, requestedSchema: schema } });
  });

// A prompt names forms by their words; each is asked once the one before it has its answer.
async function prompt(id, { sessionId, prompt }) {
  const text = prompt.map((block) => (block.type === "text" ? block.text : "")).join(" ");
  for (const name of text.split(/\s+/).filter((word) => Object.hasOwn(forms, word))) {
    const result = await ask(sessionId, name);
    fs.appendFileSync(answersPath, JSON.stringify({ form: name, result }) + "\n");
  }
  const update = { sessionUpdate: "agent_message_chunk", content: { type: "text", text: "All answers received." } };
  send({ method: "session/update", params: { sessionId, update } });
  send({ id, result: { stopReason: "end_turn" } });
}

function handle(message) {
  if (message.method === undefined) {
    const resolve = waiting.get(message.id);
    waiting.delete(message.id);
    if (resolve) resolve(message.error ? { error: message.error } : message.result);
    return;
  }
  // A notification, such as session/cancel, takes no answer.
  if (message.id === undefined) return;
  if (message.method === "initialize") {
    const agentInfo = { name: "question-agent", version: "1" };
    return send({ id: message.id, result: { protocolVersion: 1, agentCapabilities: {}, agentInfo } });
  }
  if (message.method === "session/new") return send({ id: message.id, result: { sessionId: "questions" } });
  if (message.method === "session/prompt") return void prompt(message.id, message.params);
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

/** The command of an ACP agent on `home` that asks, for each word of a prompt that names one of `forms`, that form
 * as a question, and writes down ACP's answer to it. */
export function questionAgent(home: string, forms: Record<string, Asks>) {
  const dir = join(home, AGENT_DIR);
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, "agent.cjs"), AGENT);
  writeFileSync(join(dir, "forms.json"), JSON.stringify(forms));
  return [process.execPath, join(dir, "agent.cjs"), join(dir, "forms.json"), join(dir, "answers.jsonl")];
}

/** What the agent on `home` got back for each question it asked, in order. */
export function answers(home: string): { form: string; result: unknown }[] {
  const path = join(home, AGENT_DIR, "answers.jsonl");
  if (!existsSync(path)) return [];
  return readFileSync(path, "utf8")
    .split("\n")
    .filter(Boolean)
    .map((line) => JSON.parse(line));
}
