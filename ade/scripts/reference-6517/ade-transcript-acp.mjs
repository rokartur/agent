#!/usr/bin/env node
// ADE's side of the transcript comparison (plans/ade-t3-evidence/transcript-comparison.md). Only for Studio runs of
// ade-transcript.sh. The synthetic agent of the T3 Code 6517 reference, acp-agent.mjs, runs unchanged behind this
// file, so ADE gets the very scenarios, words, tool calls and pace T3 got. Only the dialect changes:
//  - initialize: ADE speaks ACP 1 and reads agentInfo and agentCapabilities; the agent answers T3's 2, info, capabilities;
//  - the agent reports a new tool call as tool_call_update; ADE ties updates to a call it saw as tool_call;
//  - a permission request names its call in toolCall, as ACP 1 does, not in subject.toolCall;
//  - T3's state_update notices are dropped: ADE takes the end of a turn from the answer to session/prompt.
// Usage, as a session's command: node ade-transcript-acp.mjs <acp-agent.mjs> <agent log.jsonl> <stream gate file>
import { spawn } from "node:child_process";
import readline from "node:readline";

const [agent, log, gate] = process.argv.slice(2);
if (!agent || !log || !gate) {
  console.error("usage: ade-transcript-acp.mjs <acp-agent.mjs> <agent log.jsonl> <stream gate file>");
  process.exit(2);
}
const child = spawn(process.execPath, [agent], {
  stdio: ["pipe", "pipe", "inherit"],
  // The flavor of the reference run: the scenarios this comparison uses behave the same in both.
  env: { ...process.env, REF_AGENT_LOG: log, REF_AGENT_GATE: gate, REF_FLAVOR: "antigravity" },
});
const initializing = new Set();
const calls = new Set();

readline.createInterface({ input: process.stdin }).on("line", (line) => {
  if (!line.trim()) return;
  const message = JSON.parse(line);
  if (message.method === "initialize") initializing.add(message.id);
  child.stdin.write(`${JSON.stringify(message)}\n`);
});

readline.createInterface({ input: child.stdout }).on("line", (line) => {
  if (!line.trim()) return;
  const message = JSON.parse(line);
  if (message.method === undefined && initializing.delete(message.id) && message.result) {
    const { info, capabilities, ...rest } = message.result;
    message.result = { ...rest, protocolVersion: 1, agentInfo: info, agentCapabilities: capabilities ?? {} };
  }
  const update = message.method === "session/update" ? message.params?.update : undefined;
  if (update?.sessionUpdate === "state_update") return;
  if (update?.sessionUpdate === "tool_call_update" && !calls.has(update.toolCallId)) {
    calls.add(update.toolCallId);
    update.sessionUpdate = "tool_call";
  }
  if (message.method === "session/request_permission") {
    const { sessionId, subject, title, options } = message.params;
    const toolCall = { ...subject?.toolCall, title: subject?.toolCall?.title ?? title };
    message.params = { sessionId, toolCall, options };
  }
  process.stdout.write(`${JSON.stringify(message)}\n`);
});

process.stdin.on("end", () => child.stdin.end());
child.on("exit", (code, signal) => process.exit(signal ? 1 : (code ?? 0)));
