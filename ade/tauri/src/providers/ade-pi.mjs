// Translate between the ADE ACP client and a private Pi RPC child.
import { spawn, execFile } from "node:child_process";
import { promisify } from "node:util";
import { createInterface } from "node:readline";
import { mkdtempSync, writeFileSync, rmSync, realpathSync, statSync } from "node:fs";
import { join, resolve, relative, isAbsolute } from "node:path";
import { homedir, tmpdir } from "node:os";
import { fileURLToPath } from "node:url";
const [cli, ...args] = process.argv.slice(2);
const forkSpec = process.env.ADE_PI_FORK;
delete process.env.ADE_PI_FORK;
const guard = fileURLToPath(new URL("./ade-pi-guard.ts", import.meta.url));
const dir = mkdtempSync(join(tmpdir(), "ade-pi-")),
  tierFile = join(dir, "tier");
let child,
  session,
  seq = 0,
  active,
  ready = false,
  models = [],
  model,
  level,
  tier = "default",
  version;
const pending = new Map(),
  questions = new Map(),
  notices = [];
const error = () =>
  Error(
    "Pi did not complete the request. Check /login and /trust in Pi, or use --no-approve to disable project extensions.",
  );
function exit() {
  if (child?.exitCode === null) child.kill();
  rmSync(dir, { recursive: true, force: true });
  process.exit(0);
}
process.on("SIGTERM", exit);
process.on("SIGINT", exit);
const write = (body) => process.stdout.write(JSON.stringify({ jsonrpc: "2.0", ...body }) + "\n");
const emit = (update) => write({ method: "session/update", params: { sessionId: session, update } });
const text = (value, kind = "agent_message_chunk") => {
  if (value) emit({ sessionUpdate: kind, content: { type: "text", text: value } });
};
const notice = (value) => {
  if (!session) notices.push(value);
  else text(value + "\n", "agent_thought_chunk");
};
const send = (body) => child.stdin.write(JSON.stringify(body) + "\n");
function rpc(type, params = {}) {
  return new Promise((ok, no) => {
    const id = String(++seq),
      timer = setTimeout(() => {
        pending.delete(id);
        no(error());
      }, 15000);
    pending.set(id, (m) => {
      clearTimeout(timer);
      if (m.success) ok(m.data);
      else no(error());
    });
    send({ id, type, ...params });
  });
}
function answer(id, result) {
  const event = questions.get(id);
  if (!event) return;
  questions.delete(id);
  const value = result?.action === "accept" ? result.content?.value : undefined;
  const confirm = event.method === "confirm";
  const valid = confirm
    ? typeof value === "boolean"
    : typeof value === "string" && (event.method !== "select" || event.options.includes(value));
  send({
    type: "extension_ui_response",
    id: event.id,
    ...(!valid ? { cancelled: true } : confirm ? { confirmed: value } : { value }),
  });
}
function ui(event) {
  const { method, id, message, statusKey, statusText } = event;
  if (method === "setStatus" && statusKey === "ade-guard") {
    ready = statusText === "ready";
    return;
  }
  if (method === "notify" || method === "setStatus") {
    if (message || statusText) notice(message || statusText);
    return;
  }
  if (!id) return;
  if (!session || !["confirm", "select", "input", "editor"].includes(method)) {
    send({ type: "extension_ui_response", id, cancelled: true });
    return;
  }
  const request = "pi-" + ++seq;
  const field = {
    type: method === "confirm" ? "boolean" : "string",
    title: event.title || "Pi",
    description: message || event.placeholder,
  };
  if (method === "select") field.enum = event.options;
  if (method === "editor" && typeof event.prefill === "string") field.default = event.prefill;
  questions.set(request, event);
  write({
    id: request,
    method: "elicitation/create",
    params: {
      sessionId: session,
      message: event.title || "Pi",
      requestedSchema: { type: "object", properties: { value: field }, required: ["value"] },
    },
  });
}
function onEvent(e) {
  if (e.type === "response") {
    pending.get(e.id)?.(e);
    pending.delete(e.id);
    return;
  }
  if (e.type === "extension_ui_request") {
    ui(e);
    return;
  }
  if (!active) return;
  if (e.type === "message_update") {
    const delta = e.assistantMessageEvent;
    if (delta?.type === "text_delta") text(delta.delta);
    if (delta?.type === "thinking_delta") text(delta.delta, "agent_thought_chunk");
  }
  if (e.type === "message_end" && e.message?.stopReason === "error") active.failed = true;
  if (e.type === "tool_execution_start")
    emit({
      sessionUpdate: "tool_call",
      toolCallId: e.toolCallId,
      title: e.toolName === "subagent" ? "Pi subagent" : e.toolName,
      kind: "other",
      status: "in_progress",
      rawInput: e.args,
    });
  if (e.type === "tool_execution_update" || e.type === "tool_execution_end") {
    const result = e.result ?? e.partialResult;
    emit({
      sessionUpdate: "tool_call_update",
      toolCallId: e.toolCallId,
      status: e.type === "tool_execution_update" ? "in_progress" : e.isError ? "failed" : "completed",
      content: (result?.content ?? [])
        .filter((p) => p.type === "text")
        .map((content) => ({ type: "content", content })),
    });
  }
  if ((e.type === "agent_end" && !e.willRetry) || e.type === "agent_settled") {
    const turn = active;
    active = null;
    if (turn.failed && !turn.cancelled) turn.no(error());
    else if (turn.cancelled || e.aborted) turn.ok({ stopReason: "cancelled" });
    else
      rpc("get_entries")
        .then((tree) => turn.ok({ stopReason: "end_turn", _meta: { adePiLeaf: tree?.leafId } }))
        .catch(() => turn.ok({ stopReason: "end_turn" }));
  }
}
const key = (m) => m.provider + "/" + m.id;
function choice(id, name, currentValue, items, category = id) {
  return { type: "select", id, name, category, currentValue, options: items.map(([value, name]) => ({ value, name })) };
}
function options() {
  const rows = [
    choice(
      "model",
      "Model",
      model ? key(model) : "default",
      models.length ? models.map((m) => [key(m), m.name || m.id]) : [["default", "Pi default"]],
    ),
  ];
  if (model?.reasoning) {
    const levels = ["off", "minimal", "low", "medium", "high", "xhigh", "max"].filter(
      (v) =>
        model.thinkingLevelMap?.[v] !== null &&
        (!["xhigh", "max"].includes(v) || model.thinkingLevelMap?.[v] !== undefined),
    );
    if (levels.length)
      rows.push(
        choice(
          "thinking",
          "Thinking",
          levels.includes(level) ? level : levels[0],
          levels.map((v) => [v, v]),
          "thought_level",
        ),
      );
  }
  const builtin =
    model?.api === "anthropic-messages" &&
    ["claude-fable-5-2", "claude-mythos-5-2", "claude-opus-5-5"].includes(model.id);
  const tiers = new Map([["default", "Standard"]]);
  for (const t of model?.serviceTiers ?? (builtin ? [{ id: "fast", name: "Fast" }] : []))
    if (typeof t.id === "string" && t.id.trim() && !tiers.has(t.id)) tiers.set(t.id, t.name || t.id);
  if (tiers.size > 1) rows.push(choice("serviceTier", "Service Tier", tier, [...tiers], "other"));
  return rows;
}
function sessionFile(file) {
  const root = resolve(process.env.PI_CODING_AGENT_DIR || join(homedir(), ".pi", "agent"), "sessions");
  const name = resolve(file);
  const path = relative(root, name);
  if (!path || path.startsWith("..") || isAbsolute(path) || !path.endsWith(".jsonl")) throw error();
  return name;
}
async function start(params) {
  if (child) throw error();
  const fork = !params.sessionId && forkSpec ? JSON.parse(forkSpec) : null;
  const resume = params.sessionId ?? fork?.session;
  const cmd = ["--mode", "rpc", ...args, "--extension", guard];
  if (resume) {
    if (!resume.startsWith("ade-pi:")) throw error();
    const file = sessionFile(resume.slice(7));
    const realRoot = realpathSync(
      resolve(process.env.PI_CODING_AGENT_DIR || join(homedir(), ".pi", "agent"), "sessions"),
    );
    const path = relative(realRoot, realpathSync(file));
    if (!path || path.startsWith("..") || isAbsolute(path) || !statSync(file).isFile()) throw error();
    cmd.push(fork ? "--fork" : "--session", file);
  }
  writeFileSync(tierFile, tier, { mode: 0o600 });
  child = spawn(cli, cmd, {
    cwd: params.cwd,
    env: { ...process.env, ADE_PI_TIER_FILE: tierFile },
    stdio: ["pipe", "pipe", "pipe"],
  });
  child.stderr.resume();
  child.stdin.on("error", () => {});
  child.on("error", () => {
    for (const done of pending.values()) done({});
    pending.clear();
  });
  child.on("exit", () => {
    for (const done of pending.values()) done({});
    pending.clear();
    active?.no(error());
    setImmediate(exit);
  });
  createInterface({ input: child.stdout }).on("line", (line) => {
    try {
      onEvent(JSON.parse(line));
    } catch {
      exit();
    }
  });
  if (fork) {
    const tree = await rpc("get_entries");
    const entries = new Map(tree.entries.map((row) => [row.id, row]));
    const seen = new Set();
    let head = tree.leafId,
      cut;
    while (head !== fork.run) {
      if (!head || !entries.has(head) || seen.has(head)) throw error();
      seen.add(head);
      const entry = entries.get(head);
      if (entry.type === "message" && entry.message?.role === "user") cut = entry.id;
      head = entry.parentId;
    }
    if (!head || !entries.has(head)) throw error();
    if (cut) {
      if ((await rpc("fork", { entryId: cut }))?.cancelled) throw error();
      if ((await rpc("get_entries")).leafId !== head) throw error();
    } else if (tree.leafId !== head) throw error();
  }
  const state = await rpc("get_state");
  if (!ready || !state?.sessionFile) throw error();
  const native = "ade-pi:" + sessionFile(state.sessionFile);
  if (resume && (fork ? native === resume : native !== resume)) throw error();
  try {
    models = (await rpc("get_available_models")).models.filter((m) => m.id && m.provider);
  } catch {
    models = [];
  }
  model = models.find((m) => state.model && key(m) === key(state.model)) ?? models[0];
  level = state.thinkingLevel;
  session = native;
  setImmediate(() => {
    for (const note of notices) notice(note);
    if (!models.length) notice("Using Pi default. Check /login and /trust in Pi.");
  });
  return { sessionId: session, configOptions: options() };
}
async function dispatch(method, p) {
  if (method === "initialize") {
    const [major, minor] = process.versions.node.split(".").map(Number);
    if (major < 22 || (major === 22 && minor < 19)) throw Error("Pi requires Node.js 22.19 or later.");
    const { stdout } = await promisify(execFile)(cli, ["--version"], { timeout: 8000, maxBuffer: 16384 });
    version = stdout.match(/\b(\d+)\.(\d+)\.(\d+)\b/)?.[0];
    if (!version) throw error();
    const [a, b, c] = version.split(".").map(Number);
    if (a === 0 && (b < 84 || (b === 84 && c < 3))) throw Error("Install Pi 0.84.3 or later.");
    return {
      protocolVersion: 1,
      agentInfo: { name: "Pi", version },
      agentCapabilities: { sessionCapabilities: { resume: {}, close: {} } },
    };
  }
  if (method === "session/new" || method === "session/resume") return start(p);
  if (!session || p.sessionId !== session) throw error();
  if (method === "session/close") {
    setImmediate(exit);
    return {};
  }
  if (method === "session/cancel") {
    if (active) active.cancelled = true;
    for (const id of questions.keys()) answer(id);
    await rpc("abort");
    return {};
  }
  if (active || !ready) throw error();
  if (method === "session/set_config_option") {
    const { configId: id, value } = p;
    if (
      !options()
        .find((row) => row.id === id)
        ?.options.some((o) => o.value === value)
    )
      throw error();
    if (id === "model" && value !== "default") {
      const target = models.find((m) => key(m) === value);
      await rpc("set_model", { provider: target.provider, modelId: target.id });
      model = target;
      level = (await rpc("get_state")).thinkingLevel;
      tier = "default";
      writeFileSync(tierFile, tier);
    } else if (id === "thinking") {
      await rpc("set_thinking_level", { level: value });
      level = value;
    } else if (id === "serviceTier") {
      writeFileSync(tierFile, value);
      tier = value;
    }
    return { configOptions: options() };
  }
  if (method === "session/prompt") {
    const message = p.prompt
      .map((part) => {
        if (part.type !== "text") throw error();
        return part.text;
      })
      .join("\n");
    return new Promise((ok, no) => {
      const turn = { ok, no };
      active = turn;
      rpc("prompt", { message }).catch((e) => {
        if (active === turn) {
          active = null;
          no(e);
        }
      });
    });
  }
  throw error();
}
createInterface({ input: process.stdin })
  .on("close", exit)
  .on("line", async (line) => {
    let packet;
    try {
      packet = JSON.parse(line);
    } catch {
      return;
    }
    const { method, id, params } = packet;
    if (!method) {
      answer(id, packet.result);
      return;
    }
    try {
      const result = await dispatch(method, params);
      if (id != null) write({ id, result });
    } catch (e) {
      if (id != null)
        write({
          id,
          error: {
            code: -32603,
            message:
              e.message?.startsWith("Pi requires") || e.message?.startsWith("Install Pi") ? e.message : error().message,
          },
        });
    }
  });
