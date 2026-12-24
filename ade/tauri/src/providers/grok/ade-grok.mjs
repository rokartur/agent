// Device-local ACP transport for @cursor/sdk. Protocol output must not contain
// SDK diagnostics, credentials or arbitrary tool arguments.
import { createInterface } from "node:readline";
import { join } from "node:path";
import { readFileSync } from "node:fs";

const [action, profile, restoreRun] = process.argv.slice(2);
const [major, minor] = process.versions.node.split(".").map(Number);
if (major < 22 || (major === 22 && minor < 13)) {
  process.stderr.write("Grok Build requires Node.js 22.13 or later.\n");
  process.exit(1);
}
const key = action === "acp" ? process.env.CURSOR_API_KEY : undefined;
for (const name of Object.keys(process.env)) if (name.toUpperCase().startsWith("CURSOR_")) delete process.env[name];
const error = () => {
  process.stderr.write(
    "Grok Build could not complete this operation. Check Node.js, the SDK and the selected account.\n",
  );
  process.exit(1);
};
process.on("uncaughtException", error);
process.on("unhandledRejection", error);
const pkg = JSON.parse(readFileSync(join(import.meta.dirname, "node_modules/@cursor/sdk/package.json"), "utf8"));
if (pkg.name !== "@cursor/sdk" || pkg.version !== "1.5.5") error();
const { Agent, Cursor, FileCredentialStore, JsonlLocalAgentStore } = await import("@cursor/sdk");
const credentials = new FileCredentialStore(join(profile, "login.json"));
if (action === "login") {
  await Cursor.auth.login({
    store: credentials,
    apiKeyName: "Agent – Grok Build",
    openBrowser: true,
    onLoginUrl: (url) => process.stdout.write("Open this link to sign in:\n" + url + "\n"),
  });
  process.stdout.write("Signed in to Grok Build.\n");
  process.exit(0);
}
if (action === "logout") {
  await credentials.clear();
  process.stdout.write("Signed out on this device.\n");
  process.exit(0);
}
if (action !== "acp") error();

const write = (body) => process.stdout.write(JSON.stringify({ jsonrpc: "2.0", ...body }) + "\n");
let agent,
  run,
  store,
  apiKey,
  models = [],
  model,
  mode = "ask",
  cwd,
  servers;
const update = (payload) => write({ method: "session/update", params: { sessionId: agent.agentId, update: payload } });
const modes = [
  ["ask", "Supervised (read-only)"],
  ["auto", "Auto"],
  ["plan", "Plan"],
  ...(process.platform === "win32" ? [] : [["accept-edits", "Auto-accept edits"]]),
  ["full-access", "Full access"],
];
const select = (id, currentValue, items) => ({
  id,
  name: id === "mode" ? "Mode" : "Model",
  type: "select",
  category: id,
  currentValue,
  options: items.map(([value, name]) => ({ value, name })),
});
const options = () => [select("mode", mode, modes), ...(model ? [select("model", model, models)] : [])];

function mcp(entries) {
  const pairs = (items) => Object.fromEntries((items ?? []).map(({ name, value }) => [name, value]));
  return Object.fromEntries(
    (entries ?? []).map((server) => [
      server.name,
      server.url
        ? { type: server.type ?? "http", url: server.url, headers: pairs(server.headers) }
        : { type: "stdio", command: server.command, args: server.args ?? [], env: pairs(server.env) },
    ]),
  );
}
async function open(id, selected) {
  const full = selected === "full-access";
  const autoReview = !full && selected !== "accept-edits";
  const config = {
    apiKey,
    // The SDK exposes classifier review, not per-action approval. Never let a
    // supervised run execute or delegate writes, including after a resume.
    ...(selected === "ask" ? { tools: ["read", "grep", "glob", "ls", "readLints", "readTodos"] } : {}),
    mode: selected === "plan" ? "plan" : "agent",
    ...(model ? { model: { id: model } } : {}),
    mcpServers: servers,
    local: {
      cwd,
      store,
      autoReview,
      settingSources: [...(full && !process.env.ADE_PULL_REQUEST ? ["project"] : []), "user", "team", "mdm", "plugins"],
      sandboxOptions: { enabled: !full && process.platform !== "win32" },
      enableAgentRetries: true,
    },
  };
  return id ? Agent.resume(id, config) : Agent.create(config);
}
const chunk = (text, type = "agent_message_chunk") => {
  if (typeof text === "string" && text) update({ sessionUpdate: type, content: { type: "text", text } });
};
// Render only the child's visible assistant messages. Keep raw tool calls,
// traces and nested tool results inside the SDK.
function taskResult(result) {
  const value = result?.success ?? (result?.status === "success" ? result.value : undefined);
  if (!value) return undefined;
  const steps = Array.isArray(value.conversationSteps) ? value.conversationSteps : [];
  const parts = steps.map((step) =>
    step?.type === "assistantMessage" ? step.message?.text : step?.assistantMessage?.text,
  );
  parts.push(value.resultSuffix);
  const messages = parts
    .filter((item) => typeof item === "string" && item.trim())
    .map((text) => text.slice(0, 16000))
    .slice(-32);
  return messages.length ? { grokTaskMessages: messages } : undefined;
}
function emit(event) {
  if (event.type === "assistant") for (const item of event.message.content) if (item.type === "text") chunk(item.text);
  if (event.type === "thinking") chunk(event.text, "agent_thought_chunk");
  if (event.type === "tool_call") {
    const status = event.status === "running" ? "in_progress" : event.status === "completed" ? "completed" : "failed";
    update({
      sessionUpdate: status === "in_progress" ? "tool_call" : "tool_call_update",
      toolCallId: event.call_id,
      title:
        event.name !== "task"
          ? event.name
          : typeof event.args?.description === "string" && event.args.description.trim()
            ? event.args.description.slice(0, 240)
            : status === "in_progress"
              ? "Task"
              : undefined,
      rawOutput: event.name === "task" ? taskResult(event.result) : undefined,
      kind: event.name === "task" ? "subagent" : "other",
      status,
    });
  }
  if (event.type === "task" && event.text) chunk(event.text, "agent_thought_chunk");
}
function input(blocks) {
  const text = [],
    images = [];
  for (const block of blocks) {
    if (block.type === "image") images.push({ data: block.data, mimeType: block.mimeType });
    else if (block.type === "text") text.push(block.text);
    else if (block.type === "resource") text.push(block.resource.uri + "\n" + block.resource.text);
    else if (block.type === "resource_link") text.push(block.uri);
    else throw Error();
  }
  return { text: text.join("\n"), images };
}
async function dispatch(method, params) {
  if (method === "initialize")
    return {
      protocolVersion: 1,
      agentInfo: { name: "Grok Build", version: pkg.version },
      agentCapabilities: {
        promptCapabilities: { image: true, embeddedContext: true },
        mcpCapabilities: { http: true, sse: true },
        sessionCapabilities: { resume: {}, close: {} },
      },
    };
  if (method === "session/new" || method === "session/resume") {
    if (agent) throw Error();
    const saved = key ? undefined : await credentials.load();
    apiKey = key || (!saved?.apiKeyExpiresAtMs || saved.apiKeyExpiresAtMs > Date.now() ? saved?.apiKey : undefined);
    if (!apiKey) throw Error();
    store = new JsonlLocalAgentStore(join(profile, "sessions"));
    cwd = params.cwd;
    servers = mcp(params.mcpServers);
    const list = await Cursor.models.list({ apiKey });
    models = list.map((m) => [m.id, m.displayName || m.id]).filter(([id]) => typeof id === "string" && id);
    if (restoreRun) {
      // Only move the anchor after checking ownership, idleness and blob availability.
      const agentId = params.sessionId;
      if (!agentId) throw Error();
      const savedAgent = await store.agents.get({ agentId });
      const kept = await store.runs.get({ agentId, runId: restoreRun });
      const latestCheckpoint = kept?.latestCheckpointRef;
      if (
        savedAgent?.agentId !== agentId ||
        savedAgent.activeRunId ||
        savedAgent.status !== "idle" ||
        kept?.agentId !== agentId ||
        kept.runId !== restoreRun ||
        kept.status !== "finished" ||
        !latestCheckpoint?.rootBlobId ||
        !(await store.checkpoints.get({ agentId, blobId: latestCheckpoint.rootBlobId }))
      )
        throw Error();
      await store.agents.update({ agent: { ...savedAgent, latestCheckpoint, updatedAt: Date.now() } });
    }
    agent = await open(params.sessionId, mode);
    model = agent.model?.id;
    if (!models.some(([id]) => id === model)) model = models.find(([id]) => id === "auto")?.[0] ?? models[0]?.[0];
    return { sessionId: agent.agentId, configOptions: options() };
  }
  if (!agent || params.sessionId !== agent.agentId) throw Error();
  if (method === "session/prompt") {
    if (run) throw Error();
    const message = input(params.prompt);
    run = await agent.send(message, {
      mode: mode === "plan" ? "plan" : "agent",
      ...(model ? { model: { id: model } } : {}),
    });
    try {
      for await (const event of run.stream()) emit(event);
      const result = await run.wait();
      if (result.status === "error") throw Error();
      if (result.status === "cancelled") return { stopReason: "cancelled" };
      // A runner can finish without ever committing a checkpoint. Preserve portable rewind then.
      const saved = run.id ? await store.runs.get({ agentId: agent.agentId, runId: run.id }).catch(() => null) : null;
      return {
        stopReason: "end_turn",
        ...(saved?.status === "finished" && saved.latestCheckpointRef?.rootBlobId
          ? { _meta: { adeGrokRun: run.id } }
          : {}),
      };
    } finally {
      run = undefined;
    }
  }
  if (method === "_session/steering") {
    if (!run?.steer) return { outcome: "promptRequired" };
    const outcome = await run.steer(input(params.prompt).text);
    if (outcome === "complete_delivered") return { outcome: "injected" };
    if (outcome === "revert_to_followup") return { outcome: "promptRequired" };
    throw Error();
  }
  if (method === "session/cancel") {
    await run?.cancel();
    return {};
  }
  if (method === "session/set_config_option") {
    if (run) throw Error();
    const { configId, value } = params;
    if (configId === "model" && models.some(([id]) => id === value)) model = value;
    else if (configId === "mode" && modes.some(([id]) => id === value)) {
      const replacement = await open(agent.agentId, value);
      agent.close();
      agent = replacement;
      mode = value;
    } else throw Error();
    return { configOptions: options() };
  }
  if (method === "session/close") {
    agent.close();
    agent = undefined;
    return {};
  }
  throw Error();
}
const lines = createInterface({ input: process.stdin });
lines.on("line", (line) => {
  let request;
  try {
    request = JSON.parse(line);
  } catch {
    return;
  }
  const { id, method, params } = request;
  dispatch(method, params).then(
    (result) => {
      if (id !== undefined) write({ id, result });
    },
    () => {
      if (id !== undefined)
        write({
          id,
          error: {
            code: -32000,
            message: "Grok Build could not complete the request. Check the selected account, installation and session.",
          },
        });
    },
  );
});
lines.on("close", () => {
  agent?.close();
  process.exit(0);
});
