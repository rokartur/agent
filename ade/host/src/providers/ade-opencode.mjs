// Device-local ACP transport. It owns only the "serve" child it started.
// No response body, server output, local credential or URL enters diagnostics.
import { spawn, execFile } from "node:child_process";
import { promisify } from "node:util";
import { readFileSync, realpathSync } from "node:fs";
import { join } from "node:path";
import { homedir } from "node:os";
import { createHash, randomBytes } from "node:crypto";
import { createInterface } from "node:readline";
import { setTimeout as delay } from "node:timers/promises";
if (Number(process.versions.node.split(".")[0]) < 22) {
  process.stderr.write("OpenCode server connections require Node.js 22 or later.\n");
  process.exit(1);
}
const [action, external, cli, background] = process.argv.slice(2);
const execute = promisify(execFile);
const configured = process.env.ADE_OPENCODE_PASSWORD;
const password = external
  ? configured
  : configured ||
    process.env.OPENCODE_PASSWORD ||
    process.env.OPENCODE_SERVER_PASSWORD ||
    randomBytes(32).toString("base64url");
for (const name of ["OPENCODE_PASSWORD", "OPENCODE_SERVER_PASSWORD", "ADE_OPENCODE_PASSWORD"]) delete process.env[name];
const headers = {
  "content-type": "application/json",
  ...(password ? { authorization: "Basic " + Buffer.from("opencode:" + password).toString("base64") } : {}),
};
const fail = () => {
  throw Error("OpenCode request failed");
};
function release(text) {
  const numbers = text.match(/(?:^|\s)v?(\d+)\.(\d+)\.(\d+)/);
  if (!numbers) fail();
  const [major, minor, patch] = numbers.slice(1).map(Number);
  return {
    major,
    minor,
    patch,
    version: [major, minor, patch].join("."),
    supported:
      (major === 1 && (minor > 14 || (minor === 14 && patch >= 19))) || (major === 2 && (minor > 0 || patch >= 18)),
    labs: major === 2 && (minor > 3 || (minor === 3 && patch >= 1)),
  };
}
async function installed() {
  return release((await execute(cli, ["--version"], { timeout: 8000, maxBuffer: 16384 })).stdout.trim());
}
function localService() {
  const path = join(process.env.XDG_STATE_HOME || join(homedir(), ".local", "state"), "opencode", "service.json");
  const registered = new URL(JSON.parse(readFileSync(path, "utf8")).url);
  const target = new URL(external);
  return (
    ["127.0.0.1", "[::1]", "localhost"].includes(target.hostname) &&
    target.protocol === registered.protocol &&
    target.port === registered.port &&
    target.pathname === registered.pathname &&
    (target.hostname === registered.hostname ||
      (target.hostname === "127.0.0.1" && registered.hostname === "0.0.0.0") ||
      (target.hostname === "[::1]" && registered.hostname === "[::]"))
  );
}
async function update() {
  const { major } = await installed();
  if (![1, 2].includes(major) || (external && (major !== 2 || !localService()))) fail();
  const pkg = major === 2 ? "@opencode/cli" : "opencode-ai";
  const actual = realpathSync(cli).replaceAll("\\", "/");
  if (!actual.includes("/node_modules/" + pkg + "/")) fail();
  await execute("npm", ["install", "-g", pkg + "@" + major, "--no-audit", "--no-fund"], { timeout: 240000 });
  const current = await installed();
  if (current.major !== major || !current.supported) fail();
  if (external) {
    if (!localService()) fail();
    await execute(cli, ["service", "restart"], { timeout: 30000 });
  }
  process.stdout.write(
    "OpenCode " +
      current.version +
      " installed. " +
      (external ? "The local service was restarted." : "The managed server starts on the next connection.") +
      "\n",
  );
}
if (action === "update") {
  try {
    await update();
    process.exit(0);
  } catch {
    process.stderr.write(
      "Update unavailable. Check npm, the installed OpenCode package and the exact local service address. External services must be updated separately.\n",
    );
    process.exit(1);
  }
}
if (action !== "acp") process.exit(1);
let server,
  base = external,
  version,
  v2 = false,
  session,
  remote,
  cwd,
  model,
  models = [],
  mode = "ask",
  running = false,
  cancelled = false;
const notices = [];
const scope =
  "ade-oc:" +
  createHash("sha256")
    .update(external || "local")
    .digest("hex")
    .slice(0, 20) +
  ":";
const write = (body) => process.stdout.write(JSON.stringify({ jsonrpc: "2.0", ...body }) + "\n");
const emit = (update) => write({ method: "session/update", params: { sessionId: session, update } });
const text = (value, kind = "agent_message_chunk") => {
  if (value) emit({ sessionUpdate: kind, content: { type: "text", text: value } });
};
function shutdown() {
  if (server && server.exitCode === null) server.kill();
  process.exit(0);
}
process.on("SIGTERM", shutdown);
process.on("SIGINT", shutdown);
process.on("uncaughtException", shutdown);
process.on("unhandledRejection", shutdown);
async function start() {
  const found = await installed();
  if (!found.supported) fail();
  const env = {
    ...process.env,
    ...(found.major === 2 ? { OPENCODE_PASSWORD: password } : { OPENCODE_SERVER_PASSWORD: password }),
  };
  if (env.OPENCODE_CONFIG_CONTENT !== undefined || (background !== "default" && found.labs)) {
    try {
      const config = JSON.parse(env.OPENCODE_CONFIG_CONTENT ?? "{}");
      const object = (value) => value !== null && typeof value === "object" && !Array.isArray(value);
      if (!object(config) || (config.compaction !== undefined && !object(config.compaction))) fail();
      if (found.labs && background !== "default")
        env.OPENCODE_CONFIG_CONTENT = JSON.stringify({
          ...config,
          compaction: { ...config.compaction, background: background === "on" },
        });
    } catch {
      notices.push("OpenCode could not merge OPENCODE_CONFIG_CONTENT. The original setting was preserved.");
    }
  }
  if (!found.labs && background !== "default") notices.push("Background compaction requires OpenCode 2.3.1 or later.");
  server = spawn(cli, ["serve", "--hostname=127.0.0.1", "--port=0"], { env, stdio: ["ignore", "pipe", "pipe"] });
  server.stderr.resume();
  server.once("exit", () => {
    if (base) shutdown();
  });
  base = await new Promise((resolve, reject) => {
    const timer = setTimeout(() => {
      server.kill();
      reject(Error());
    }, 15000);
    const close = () => {
      clearTimeout(timer);
      reject(Error());
    };
    server.once("error", close);
    server.once("exit", close);
    const lines = createInterface({ input: server.stdout });
    lines.on("line", (line) => {
      const match = line.match(/listening on (http:\/\/127\.0\.0\.1:\d+)\/?\s*$/i);
      if (match) {
        clearTimeout(timer);
        resolve(match[1]);
      }
    });
  });
}
async function request(path, body, method = body === undefined ? "GET" : "POST") {
  const response = await fetch(base + path, {
    method,
    headers,
    body: body === undefined ? undefined : JSON.stringify(body),
    redirect: "error",
    signal: AbortSignal.timeout(15000),
  });
  if (!response.ok) {
    await response.body?.cancel();
    throw Object.assign(Error(), { status: response.status });
  }
  const raw = await response.text();
  // The 1.x web frontend can serve its HTML shell for unknown routes.
  if (path === "/api/info" && /^\s*<(?:!doctype html|html)\b/i.test(raw)) return null;
  return raw ? JSON.parse(raw) : null;
}
async function connect() {
  if (!base) await start();
  let info;
  try {
    info = await request("/api/info");
  } catch (e) {
    if (![404, 405].includes(e.status)) throw e;
  }
  if (info?.version) {
    version = release(info.version);
    v2 = true;
  } else {
    version = release((await request("/global/health")).version);
  }
  if (!version.supported || v2 !== (version.major === 2)) fail();
}
const path = (endpoint) =>
  v2 ? "/api" + endpoint : endpoint + (endpoint.includes("?") ? "&" : "?") + "directory=" + encodeURIComponent(cwd);
const native = () => "/session/" + encodeURIComponent(remote);
const endpoint = (suffix = "") => path(native() + suffix);
const modes = [
  ["ask", "Supervised"],
  ["auto", "Auto"],
  ["accept-edits", "Auto-accept edits"],
  ["full-access", "Full access"],
];
function permissions(value) {
  const rules =
    value === "full-access"
      ? [["*", "*", "allow"]]
      : [
          [v2 ? "shell" : "bash", "*", "ask"],
          ["edit", "*", value === "accept-edits" ? "allow" : "ask"],
          ["external_directory", "*", "ask"],
          ["read", "*.env", "ask"],
          ["read", "*.env.*", "ask"],
          ["read", "*.env.example", "allow"],
        ];
  return rules.map(([action, resource, effect]) =>
    v2 ? { action, resource, effect } : { permission: action, pattern: resource, action: effect },
  );
}
const choice = (id, currentValue, items) => ({
  id,
  name: id === "mode" ? "Mode" : "Model",
  type: "select",
  category: id,
  currentValue,
  options: items.map(([value, name]) => ({ value, name })),
});
const options = () => [
  choice("mode", mode, v2 ? modes : modes.slice(0, 1)),
  ...(model
    ? [
        choice(
          "model",
          model.key,
          models.map((m) => [m.key, m.name]),
        ),
      ]
    : []),
];
async function catalog() {
  const entries = await request(
    v2 ? "/api/model?location[directory]=" + encodeURIComponent(cwd) : path("/config/providers"),
  );
  const all = v2
    ? entries.data
    : (entries.providers ?? []).flatMap((p) =>
        Object.entries(p.models ?? {}).map(([id, m]) => ({ ...m, id, providerID: p.id })),
      );
  models = all
    .filter((m) => m.id && m.providerID)
    .map((m) => ({ providerID: m.providerID, id: m.id, key: m.providerID + "/" + m.id, name: m.name || m.id }));
}
let serial = 0;
const waiting = new Map();
async function authorize(item) {
  const id = "approval-" + ++serial;
  const pending = new Promise((resolve) => waiting.set(id, resolve));
  const resource = (item.resources ?? item.patterns ?? []).join(", ");
  write({
    id,
    method: "session/request_permission",
    params: {
      sessionId: session,
      toolCall: { toolCallId: item.id, title: [item.action ?? item.permission, resource].join(" ").slice(0, 1800) },
      options: [
        { optionId: "once", kind: "allow_once", name: "Allow once" },
        { optionId: "reject", kind: "reject_once", name: "Reject" },
      ],
    },
  });
  const outcome = await pending;
  if (cancelled) return;
  const decision = outcome?.outcome === "selected" && outcome.optionId === "once" ? "once" : "reject";
  const suffix = "/permission/" + encodeURIComponent(item.id) + "/reply";
  await request(v2 ? endpoint(suffix) : path(suffix), v2 ? { decision } : { reply: decision });
}
async function messages() {
  const list = await request(endpoint(v2 ? "/message?limit=80&order=desc" : "/message?limit=80"));
  return v2 ? list.data.toReversed() : list;
}
async function prompt(message) {
  if (running) fail();
  running = true;
  cancelled = false;
  try {
    const before = new Set((await messages()).map((entry) => (entry.info ?? entry).id));
    const compact = message.trim() === "/compact";
    const selected = model && { providerID: model.providerID, modelID: model.id };
    if (compact && !v2 && !selected) fail();
    if (v2) await request(endpoint(compact ? "/compact" : "/prompt"), compact ? {} : { text: message });
    else
      await request(
        endpoint(compact ? "/summarize" : "/prompt_async"),
        compact ? { ...selected, auto: false } : { parts: [{ type: "text", text: message }], model: selected },
      );
    const seen = new Map();
    let active = false,
      completed = false,
      empty = 0;
    while (!cancelled) {
      await delay(240);
      const permissions = await request(v2 ? endpoint("/permission") : path("/permission"));
      for (const item of permissions?.data ?? permissions ?? []) if (item.sessionID === remote) await authorize(item);
      if (cancelled) break;
      const state = await request(path(v2 ? "/session/active" : "/session/status"));
      const busy = (state?.data ?? state)?.[remote];
      active ||= !!busy && busy.type !== "idle";
      for (const entry of await messages()) {
        const info = entry.info ?? entry;
        if (before.has(info.id)) continue;
        if (info.error) fail();
        if (info.type === "compaction") completed = true;
        if ((info.type ?? info.role) !== "assistant") continue;
        if (info.time?.completed || info.finish) completed = true;
        for (const [index, part] of (entry.parts ?? info.content ?? []).entries()) {
          if (!["text", "reasoning"].includes(part.type) || typeof part.text !== "string") continue;
          const key = info.id + ":" + index;
          const old = seen.get(key) ?? "";
          if (part.text.startsWith(old))
            text(part.text.slice(old.length), part.type === "text" ? "agent_message_chunk" : "agent_thought_chunk");
          seen.set(key, part.text);
        }
      }
      if (!busy || busy.type === "idle") {
        if (completed || active || (compact && !v2)) break;
        if (++empty > 100) fail();
      }
    }
    if (compact && !cancelled) text("Conversation compacted.");
    return { stopReason: cancelled ? "cancelled" : "end_turn" };
  } finally {
    running = false;
  }
}
async function dispatch(method, params) {
  if (method === "initialize") {
    await connect();
    return {
      protocolVersion: 1,
      agentInfo: { name: "OpenCode", version: version.version },
      agentCapabilities: { sessionCapabilities: { resume: {}, close: {} } },
    };
  }
  if (method === "session/new" || method === "session/resume") {
    if (session) fail();
    cwd = params.cwd;
    if (params.sessionId) {
      if (!params.sessionId.startsWith(scope)) fail();
      remote = params.sessionId.slice(scope.length);
      if (!remote) fail();
    }
    const created = remote
      ? await request(endpoint())
      : await request(
          path("/session"),
          v2 ? { location: { directory: cwd }, permissions: permissions(mode) } : { permission: permissions(mode) },
        );
    const info = created.data ?? created;
    if (!info.id || (remote && info.id !== remote)) fail();
    if (remote && v2) await request(endpoint(), { permissions: permissions(mode) }, "PATCH");
    remote = info.id;
    session = scope + remote;
    await catalog();
    model = models.find((m) => m.id === info.model?.id && m.providerID === info.model?.providerID) ?? models[0];
    setImmediate(() => {
      emit({
        sessionUpdate: "available_commands_update",
        availableCommands: [{ name: "compact", description: "Compact this OpenCode conversation" }],
      });
      for (const notice of notices) text(notice, "agent_thought_chunk");
    });
    return { sessionId: session, configOptions: options() };
  }
  if (!session || params.sessionId !== session) fail();
  if (method === "session/prompt")
    return prompt(params.prompt.map((block) => (block.type === "text" ? block.text : fail())).join("\n"));
  if (method === "_session/steering") {
    if (!running || !v2 || cancelled) return { outcome: "promptRequired" };
    await request(endpoint("/background"), {});
    await request(endpoint("/prompt"), { text: params.prompt[0].text, delivery: "steer" });
    return { outcome: "injected" };
  }
  if (method === "session/cancel") {
    cancelled = true;
    for (const resolve of waiting.values()) resolve(null);
    waiting.clear();
    await request(endpoint(v2 ? "/interrupt" : "/abort"), {});
    return {};
  }
  if (method === "session/set_config_option") {
    if (running) fail();
    if (params.configId === "mode" && modes.some(([value]) => value === params.value)) {
      if (!v2) fail();
      await request(endpoint(), { permissions: permissions(params.value) }, "PATCH");
      mode = params.value;
    } else if (params.configId === "model") {
      const selected = models.find((m) => m.key === params.value);
      if (!selected) fail();
      if (v2) await request(endpoint("/model"), { model: { providerID: selected.providerID, id: selected.id } });
      model = selected;
    } else fail();
    return { configOptions: options() };
  }
  if (method === "session/close") {
    setImmediate(shutdown);
    return {};
  }
  fail();
}
const input = createInterface({ input: process.stdin });
input.on("line", (line) => {
  let packet;
  try {
    packet = JSON.parse(line);
  } catch {
    return;
  }
  const { method, id, params } = packet;
  if (!method) {
    waiting.get(id)?.(packet.result?.outcome);
    waiting.delete(id);
    return;
  }
  dispatch(method, params).then(
    (result) => {
      if (id !== undefined) write({ id, result });
    },
    (error) => {
      if (id !== undefined)
        write({
          id,
          error: {
            code: -32000,
            message:
              error.status === 401
                ? "The OpenCode server rejected the selected password."
                : "OpenCode could not complete the request. Check the connection, version and selected session.",
          },
        });
    },
  );
});
input.on("close", shutdown);
