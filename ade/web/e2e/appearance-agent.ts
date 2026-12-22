// A scripted ACP agent for the appearance tests: it asks for what a theme must never hide. A prompt that says
// `ask-permission` gets a real `session/request_permission`, `ask-secret` a real `elicitation/create` with a secret
// field, and what the user answered is written down, so a test can tell an answer from a click that went nowhere.
// `hold` in a prompt makes the agent wait for `release`: the request after it then arrives while the window is in the
// state the test has put it in, as a request of a running turn arrives whatever the user is doing. The agent counts
// the holds it has come to, so a test knows its prompt arrived before it goes on, and the times it was told to stop a
// turn, so a test knows a key that was for the page did not stop what runs under it.
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

/** The folder under a test's home with the agent's script and the answers it got. It is not the app's. */
export const AGENT_DIR = "appearance-agent";

/** What the agent asks to run; the title is what the approval shows. */
export const PERMISSION = {
  title: "Run rm -rf ./release",
  options: [
    { optionId: "allow", name: "Allow", kind: "allow_once" },
    { optionId: "reject", name: "Reject", kind: "reject_once" },
  ],
} as const;

/** The question with a secret in it. */
export const SECRET = {
  message: "Paste the deploy token.",
  schema: {
    type: "object",
    properties: { token: { type: "string", title: "Token", description: "The deploy token.", format: "password" } },
    required: ["token"],
  },
} as const;

// Plain CommonJS, run by the Node that runs Playwright: the Node of a CI runner may not run TypeScript. It speaks ACP
// on stdio as far as `ade-core` asks: initialize, session/new, session/prompt, and its own two requests.
const AGENT = String.raw`
const fs = require("node:fs");
const [scriptPath, answersPath, releasePath, holdsPath, cancelsPath] = process.argv.slice(2);
const script = JSON.parse(fs.readFileSync(scriptPath, "utf8"));
const send = (message) => process.stdout.write(JSON.stringify({ jsonrpc: "2.0", ...message }) + "\n");
const waiting = new Map();
let asked = 0;

const request = (method, params) =>
  new Promise((resolve) => {
    const id = "appearance-" + ++asked;
    waiting.set(id, resolve);
    send({ id, method, params });
  });

const asks = {
  "ask-workflow": sessionId => request("elicitation/create", {
    sessionId,mode:"form",message:"Pick a shipping lane",requestedSchema:{type:"object",properties:{lane:{type:"string",enum:["Road","Rail"]}},required:["lane"]}
  }),
  "ask-permission": (sessionId) =>
    request("session/request_permission", {
      sessionId,
      toolCall: {
        toolCallId: "call-" + asked,
        title: script.permission.title,
        kind: "execute",
        status: "pending",
        rawInput: { command: "rm -rf ./release" },
      },
      options: script.permission.options,
    }),
  "ask-secret": (sessionId) =>
    request("elicitation/create", {
      sessionId,
      mode: "form",
      message: script.secret.message,
      requestedSchema: script.secret.schema,
    }),
};

// Says it is waiting, waits until the test lets go, and takes the token away so the next hold waits again.
let holds = 0;
const released = () =>
  new Promise((resolve) => {
    fs.writeFileSync(holdsPath, String(++holds));
    const look = () => {
      if (!fs.existsSync(releasePath)) return void setTimeout(look, 20);
      fs.rmSync(releasePath);
      resolve();
    };
    look();
  });

// A prompt names requests by their words; each is made once the one before it has its answer.
async function prompt(id, { sessionId, prompt }) {
  const text = prompt.map((block) => (block.type === "text" ? block.text : "")).join(" ");
  for (const name of text.split(/\s+/)) {
    if (name === "workflow-fail-once" && !fs.existsSync(holdsPath)) {
      fs.writeFileSync(holdsPath,"1");
      send({id,error:{code:-32603,message:"Workflow step interrupted"}});
      return;
    }
    if (name === "native-team") {
      const notify = update => send({method:"session/update",params:{sessionId,update}});
      for (let n=1;n<=4;n++) {
        const toolCallId="worker-"+n;
        notify({sessionUpdate:"tool_call",toolCallId,title:"Reviewer "+n,status:"in_progress",_meta:{claudeCode:{toolName:"Agent"}}});
        notify({sessionUpdate:"tool_call",toolCallId:"step-"+n,title:"Read file "+n,kind:"read",status:"completed",_meta:{claudeCode:{parentToolUseId:toolCallId}}});
      }
      await released();
      const result=await request("session/request_permission",{sessionId,toolCall:{toolCallId:"step-2",title:script.permission.title,kind:"execute",status:"pending",_meta:{claudeCode:{parentToolUseId:"worker-2"}}},options:script.permission.options});
      fs.appendFileSync(answersPath,JSON.stringify({ask:name,result})+"\n");
      for(let n=1;n<=4;n++) notify({sessionUpdate:"tool_call_update",toolCallId:"worker-"+n,status:"completed"});
    }
    if (name === "hold") await released();
    if (!Object.hasOwn(asks, name)) continue;
    const result = await asks[name](sessionId);
    fs.appendFileSync(answersPath, JSON.stringify({ ask: name, result }) + "\n");
  }
  let reply="Every answer received.";
  if(text==="workflow-typed-once"){
    reply=JSON.stringify(fs.existsSync(holdsPath)?42:"not a number");
    fs.writeFileSync(holdsPath,"1");
  }
  const update = { sessionUpdate: "agent_message_chunk", content: { type: "text", text: reply } };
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
  // A notification takes no answer. The one that stops a turn is counted, and the turn goes on: what it asks next
  // still arrives, so a test sees both the stop and what the window does with a request after it.
  if (message.id === undefined) {
    if (message.method === "session/cancel") fs.appendFileSync(cancelsPath, "cancel\n");
    return;
  }
  if (message.method === "initialize") {
    const agentInfo = { name: "appearance-agent", version: "1" };
    return send({ id: message.id, result: { protocolVersion: 1, agentCapabilities: script.resumable ? {sessionCapabilities:{resume:{}}} : {}, agentInfo } });
  }
  if (message.method === "session/new") return send({ id: message.id, result: { sessionId: "appearance",...(script.plan?{modes:{currentModeId:"plan",availableModes:[{id:"plan",name:"Plan"},{id:"ask",name:"Ask"}]}}:{}) } });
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

/** The command of the agent on `home`. */
export function appearanceAgent(home: string, plan = false, resumable = false) {
  const dir = join(home, AGENT_DIR);
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, "agent.cjs"), AGENT);
  writeFileSync(join(dir, "script.json"), JSON.stringify({ permission: PERMISSION, secret: SECRET, plan, resumable }));
  const file = (name: string) => join(dir, name);
  return [
    process.execPath,
    file("agent.cjs"),
    file("script.json"),
    file("answers.jsonl"),
    file("release"),
    file("holds"),
    file("cancels"),
  ];
}

/** How many times the agent on `home` has come to a `hold`. */
export function holds(home: string) {
  const path = join(home, AGENT_DIR, "holds");
  return existsSync(path) ? Number(readFileSync(path, "utf8")) : 0;
}

/** How many times the agent on `home` was told to stop its turn. */
export function cancels(home: string) {
  const path = join(home, AGENT_DIR, "cancels");
  return existsSync(path) ? readFileSync(path, "utf8").split("\n").filter(Boolean).length : 0;
}

/** Lets the agent on `home` go on past the `hold` it is waiting at, or the next one it comes to. */
export function release(home: string) {
  writeFileSync(join(home, AGENT_DIR, "release"), "");
}

/** What the agent on `home` got back for each request it made, in order. */
export function answers(home: string): { ask: string; result: unknown }[] {
  const path = join(home, AGENT_DIR, "answers.jsonl");
  if (!existsSync(path)) return [];
  return readFileSync(path, "utf8")
    .split("\n")
    .filter(Boolean)
    .map((line) => JSON.parse(line));
}
