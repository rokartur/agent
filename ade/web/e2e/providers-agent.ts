import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { seedIndex } from "./app";

/** The folder under a test's home with the scripted agents and what each was sent. It is not the app's. */
export const LIMIT_DIR = "limit-agents";

/** The agent a session starts on: its turn does one tool call of a kind that acts or that only looks, then a limit. */
export type Limited = "acts" | "looks";
/** The agent the failover hands the session to: one that answers, or one that exits as it starts. */
export type Fallback = "spare" | "broken";

// Plain CommonJS, run by the Node that runs Playwright, speaking ACP on stdio as far as `ade-core` asks. `acts` and
// `looks` make one tool call, wait for the test to let them go on, then report a used-up limit as Claude Code's bridge
// does and fail the prompt. `spare` answers. `broken` exits as it starts. Each writes down what it was sent, one line
// per prompt without the conversation the window hands over, and `broken` each start.
const AGENT = String.raw`
const fs = require("node:fs");
const path = require("node:path");
const [mode, dir] = process.argv.slice(2);
const retry = fs.existsSync(path.join(dir, "retry"));
const note = (line) => fs.appendFileSync(path.join(dir, mode + ".log"), line + "\n");
if (mode === "broken") {
  note("started");
  process.exit(1);
}
const send = (message) => process.stdout.write(JSON.stringify({ jsonrpc: "2.0", ...message }) + "\n");
const update = (sessionId, update) => send({ method: "session/update", params: { sessionId, update } });
const released = () =>
  new Promise((resolve) => {
    const check = () => (fs.existsSync(path.join(dir, "go")) ? resolve() : setTimeout(check, 50));
    check();
  });

async function prompt(id, { sessionId, prompt }) {
  const own = prompt.filter((block) => block.type === "text" && !(block._meta && block._meta.adeContext));
  note(own.map((block) => block.text).join(" "));
  if (retry && fs.existsSync(path.join(dir,"answered"))) {
    update(sessionId,{sessionUpdate:"usage_update",used:1,size:200000,_meta:{"_claude/rateLimit":{status:"allowed",unifiedWindows:{five_hour:{utilization:0.1}}}}});
    update(sessionId,{sessionUpdate:"agent_message_chunk",content:{type:"text",text:"Recovered."}});
    return send({id,result:{stopReason:"end_turn"}});
  }
  if(retry) fs.writeFileSync(path.join(dir,"answered"),"");
  if (mode === "spare") {
    const content = { type: "text", text: "Done on the spare agent." };
    update(sessionId, { sessionUpdate: "agent_message_chunk", content });
    return send({ id, result: { stopReason: "end_turn" } });
  }
  const call = mode === "acts" ? { kind: "execute", title: "Run make" } : { kind: "read", title: "Read README.md" };
  update(sessionId, { sessionUpdate: "tool_call", toolCallId: "call-1", status: "completed", ...call });
  await released();
  const seconds=retry?Number(fs.readFileSync(path.join(dir,"retry"),"utf8")):3600;
  const resetsAt = seconds ? Math.floor(Date.now() / 1000) + seconds : 0;
  const rateLimit = { status: "rejected", unifiedWindows: { five_hour: { utilization: 1, resetsAt } } };
  const _meta = { "_claude/rateLimit": rateLimit };
  update(sessionId, { sessionUpdate: "usage_update", used: 1000, size: 200000, _meta });
  send({ id, error: { code: -32000, message: "You've hit your usage limit." } });
}

function handle(message) {
  // An answer, or a notification such as session/cancel: nothing to say back.
  if (message.method === undefined || message.id === undefined) return;
  if (message.method === "initialize") {
    const agentInfo = { name: "limit-agent", version: "1" };
    return send({ id: message.id, result: { protocolVersion: 1, agentCapabilities: retry?{sessionCapabilities:{resume:{}}}:{}, agentInfo } });
  }
  if (message.method === "session/new" || (retry && message.method==="session/resume")) return send({ id: message.id, result: { sessionId: mode } });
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

/** The command line of the scripted agent in `mode` under `home`. */
function agent(home: string, mode: Limited | Fallback) {
  const dir = join(home, LIMIT_DIR);
  return [process.execPath, join(dir, "agent.cjs"), mode, dir];
}

/** The id of the one session of a home made by `homeWithLimits`. */
export const SESSION = "limited";

/** `home` with one session on the `limited` agent and a failover that, once every account is limited, moves it by
 * itself to the `fallback` agent, a local ACP command, and sends the stopped prompt again as far as it may. The
 * device's own `settings.json` says so, as the providers page writes it. */
export function homeWithLimits(home: string, limited: Limited, fallback: Fallback) {
  mkdirSync(join(home, LIMIT_DIR), { recursive: true });
  writeFileSync(join(home, LIMIT_DIR, "agent.cjs"), AGENT);
  seedIndex(home, [{ id: SESSION, title: "Limited", cwd: home, updated: 1, command: agent(home, limited) }]);
  const providers = {
    custom: [{ name: "Fallback", command: agent(home, fallback) }],
    failover: { mode: "auto", when_all_limited: "fallback", resume: true, fallback: "custom:Fallback" },
  };
  writeFileSync(join(home, ".agents", "app", "settings.json"), JSON.stringify({ providers }));
  return home;
}

/** Lets the limited agent's turn go on to its limit. */
export function release(home: string) {
  writeFileSync(join(home, LIMIT_DIR, "go"), "");
}

/** What the `mode` agent was sent, one prompt a line, or its starts for `broken`. */
export function sentTo(home: string, mode: Limited | Fallback): string[] {
  const path = join(home, LIMIT_DIR, `${mode}.log`);
  return existsSync(path) ? readFileSync(path, "utf8").split("\n").filter(Boolean) : [];
}
