// Adapt Muse's newline-delimited MSP to ACP. The host owns session state and Auto review.
import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { createInterface } from "node:readline";
const [binary, purpose, ...custom] = process.argv.slice(2);
const probe = purpose === "models";
const profiles = new Map([
  ["ask", ":ask-me"],
  ["auto", ":auto-review"],
  ["full-access", ":unrestricted"],
]);
const modes = new Map([
  ["ask", "Supervised"],
  ["auto", "Auto · Muse reviewer"],
  ["full-access", "Full access"],
]);
const models = new Map();
const send = (stream, msg) => stream.write(JSON.stringify({ jsonrpc: "2.0", ...msg }) + "\n");
const reply = (msg) => send(process.stdout, msg);
const failure = () =>
  Error(
    "Muse Code could not complete the request. Run muse login or check META_API_KEY and the selected model.",
  );
let host,
  sessionId,
  model,
  active,
  servers,
  changing = false,
  mode = "ask";
const jobs = new Map(),
  approvals = new Map();
function done(error, stopReason = "end_turn") {
  const pending = active;
  active = null;
  approvals.clear();
  if (error) pending?.reject(error);
  else pending?.resolve({ stopReason });
}
function close(child) {
  if (!child || host !== child) return;
  host = null;
  child.stdin.end();
  child.kill();
  for (const job of jobs.values()) job.reject(failure());
  jobs.clear();
  done(failure());
}
function request(method, params = {}, command = true) {
  const child = host;
  if (!child) return Promise.reject(failure());
  const id = randomUUID();
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => close(child), 30000);
    jobs.set(id, {
      resolve: (value) => {
        clearTimeout(timer);
        resolve(value);
      },
      reject: (e) => {
        clearTimeout(timer);
        reject(e);
      },
    });
    send(child.stdin, {
      method,
      id,
      params: command ? { sessionId, commandId: randomUUID(), ...params } : params,
    });
  });
}
function emit(text, kind = "agent_message_chunk") {
  if (text)
    reply({
      method: "session/update",
      params: { sessionId, update: { sessionUpdate: kind, content: { type: "text", text } } },
    });
}
function approve(p) {
  const key = p.currentRequirementId;
  if (!key || key.approvalId !== p.approvalId || !Array.isArray(p.availableChoices))
    throw failure();
  for (const [id, item] of approvals)
    if (item.key.approvalId === p.approvalId) approvals.delete(id);
  const choices = p.availableChoices;
  const allow = choices.find((c) => c.decision === "approved" && c.scope === "once");
  const deny =
    choices.find((c) => c.decision === "denied") ?? choices.find((c) => c.decision === "abort");
  if (!deny) throw failure();
  const id = randomUUID();
  approvals.set(id, { key, allow, deny });
  reply({
    id,
    method: "session/request_permission",
    params: {
      sessionId,
      toolCall: {
        toolCallId: p.itemId || p.approvalId,
        title: p.toolName || "Muse Code action",
        kind: "other",
        rawInput: { arguments: p.rawArgs || "" },
      },
      options: [
        ...(allow ? [{ optionId: "yes", kind: "allow_once", name: "Allow once" }] : []),
        { optionId: "no", kind: "reject_once", name: "Deny" },
      ],
    },
  });
}
function onHost(child, msg) {
  if (host !== child) return;
  const { method, id, params: p = {} } = msg;
  if (!method) {
    const job = jobs.get(id);
    jobs.delete(id);
    if (msg.error) job?.reject(failure());
    else job?.resolve(msg.result);
    return;
  }
  if (id !== undefined) {
    send(child.stdin, {
      id,
      ...(method === "approval/request"
        ? { result: {} }
        : { error: { code: -32601, message: "Unsupported request" } }),
    });
    return;
  }
  if (!active || p.sessionId !== sessionId) return;
  if (p.turnId && p.turnId !== active.id && !p.subagentOrigin) return;
  if (p.item?.turnId && p.item.turnId !== active.id) return;
  if (method === "userInput/requested") {
    // Do not leave an interactive turn waiting for an unsupported answer.
    close(child);
    return;
  }
  if (method === "approval/requested" || method === "approval/updated") approve(p);
  if (method === "approval/resolved")
    for (const [id, item] of approvals)
      if (item.key.approvalId === p.approvalId) approvals.delete(id);
  if (method === "item/started" && p.item?.kind === "agentMessage")
    active.items.set(p.item.itemId, "");
  if (method === "item/delta" && active.items.has(p.itemId) && (!p.field || p.field === "text")) {
    emit(p.delta);
    active.items.set(p.itemId, active.items.get(p.itemId) + p.delta);
  }
  if (method === "item/completed" && p.item?.kind === "agentMessage") {
    const sent = active.items.get(p.item.itemId) || "";
    if (p.item.text?.startsWith(sent)) emit(p.item.text.slice(sent.length));
    active.items.delete(p.item.itemId);
  }
  if (method === "turn/completed" && p.turnId === active.id) {
    if (p.terminal === "completed") done();
    else if (p.terminal === "cancelled") done(null, "cancelled");
    else done(failure());
  }
}
function mcpConfig(list) {
  const env = (values) =>
    Object.fromEntries((values || []).map(({ name, value }) => [name, value]));
  const mcpServers = Object.create(null);
  for (const server of list) {
    if (server.command)
      mcpServers[server.name] = {
        transport: "stdio",
        mode: "optional",
        command: server.command,
        args: server.args || [],
        env: env(server.env),
      };
    else if (server.type === "http")
      mcpServers[server.name] = {
        transport: "streamableHttp",
        mode: "optional",
        url: server.url,
        headers: env(server.headers),
      };
  }
  return { mcpServers };
}
async function connect(selected, resume) {
  // Avoid concurrent writers on the same native session when changing profiles.
  const previous = host;
  if (previous) {
    await new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        previous.kill("SIGKILL");
        reject(failure());
      }, 4000);
      previous.once("close", () => {
        clearTimeout(timer);
        resolve();
      });
      close(previous);
    });
  }
  const args = probe
    ? ["serve", "--disable-shell", "--disable-write", "--no-session-log"]
    : ["serve", "--trust-workspace", ...(selected === "full-access" ? ["--disable-sandbox"] : [])];
  const child = spawn(binary, args, { stdio: ["pipe", "pipe", "ignore"], windowsHide: true });
  host = child;
  child.stdin.on("error", () => close(child));
  child.on("error", () => close(child));
  child.on("exit", () => close(child));
  createInterface({ input: child.stdout }).on("line", (line) => {
    try {
      onHost(child, JSON.parse(line));
    } catch {
      close(child);
    }
  });
  const info = await request(
    "initialize",
    {
      clientInfo: { name: "ade", title: "Agent", version: "1" },
      capabilities: { requestedCapabilities: probe ? [] : ["sessionMcp"] },
    },
    false,
  );
  send(child.stdin, { method: "initialized" });
  const catalog = await request("model/list", {}, false).catch(() => null);
  if (catalog?.providerId === "meta") {
    for (const entry of catalog.models) {
      if (entry.providerId !== "meta" || !entry.modelId) continue;
      models.set(entry.modelId, entry.displayLabel || entry.modelId);
      if (entry.isDefault && !model) model = entry.modelId;
    }
  }
  for (const id of custom) if (!models.has(id)) models.set(id, id);
  if (probe) {
    model ??= models.keys().next().value;
    return;
  }
  const approvalMode = selected === "full-access" ? "allowAll" : "promptUnmatched";
  const config = info.grantedCapabilities?.includes("sessionMcp") ? mcpConfig(servers) : undefined;
  const result = await request(resume ? "session/resume" : "session/start", {
    permissionProfile: profiles.get(selected),
    config,
    ...(resume
      ? { excludeItems: true }
      : { workspaceRoot: process.cwd(), providerId: "meta", modelId: model, approvalMode }),
  });
  if (result.session?.sessionId !== sessionId || result.session.activeTurnId) throw failure();
  if (resume) await request("session/setApprovalMode", { mode: approvalMode });
  model = result.session.modelId || model;
  if (model && !models.has(model)) models.set(model, model);
  mode = selected;
}
function options() {
  const select = (id, currentValue, items) => ({
    id,
    category: id,
    name: id === "model" ? "Model" : "Mode",
    type: "select",
    currentValue,
    options: [...items].map(([value, name]) => ({ name, value })),
  });
  return {
    configOptions: [
      select("mode", mode, modes),
      ...(models.size ? [select("model", model, models)] : []),
    ],
  };
}
async function dispatch(method, p) {
  if (method === "initialize")
    return {
      protocolVersion: 1,
      agentInfo: { name: "Muse Code", version: "1" },
      agentCapabilities: {
        mcpCapabilities: { http: true },
        promptCapabilities: { image: true },
        sessionCapabilities: { resume: {}, close: {} },
      },
    };
  if (method === "session/new" || method === "session/resume") {
    if (sessionId) throw failure();
    sessionId = p.sessionId || randomUUID();
    servers = p.mcpServers || [];
    await connect("ask", method === "session/resume");
    return { sessionId, ...options() };
  }
  if (!host || p.sessionId !== sessionId || probe) throw failure();
  if (method === "session/close") {
    close(host);
    return {};
  }
  if (method === "session/cancel") {
    if (active) await request("turn/interrupt", { turnId: active.id });
    return {};
  }
  if (changing || active) throw failure();
  if (method === "session/set_config_option") {
    changing = true;
    try {
      if (p.configId === "mode" && profiles.has(p.value)) {
        if (p.value !== mode)
          await connect(p.value, true).catch((e) => {
            close(host);
            throw e;
          });
      } else if (p.configId === "model" && models.has(p.value)) {
        await request("session/setModel", { model: { modelId: p.value, providerId: "meta" } });
        model = p.value;
      } else throw failure();
      return options();
    } finally {
      changing = false;
    }
  }
  if (method !== "session/prompt") throw failure();
  const input = p.prompt.map((part) => {
    if (part.type === "text") return { type: "text", text: part.text };
    if (part.type === "image")
      return { type: "image", base64Data: part.data, mediaType: part.mimeType };
    throw failure();
  });
  return new Promise((resolve, reject) => {
    const turn = { id: randomUUID(), items: new Map(), resolve, reject };
    active = turn;
    request("turn/start", {
      commandId: turn.id,
      input,
      workspaceRoots: [process.cwd()],
      ifBusy: "queue",
    })
      .then((result) => {
        if (active === turn) {
          if (!result?.turnId) close(host);
          else turn.id = result.turnId;
        }
      })
      .catch(() => {
        if (active === turn) done(failure());
      });
  });
}
createInterface({ input: process.stdin })
  .on("line", async (line) => {
    let msg;
    try {
      msg = JSON.parse(line);
      if (!msg.method) {
        const approval = approvals.get(msg.id);
        if (!approval) return;
        approvals.delete(msg.id);
        const answer = msg.result?.outcome;
        const choice =
          answer?.outcome === "selected" && answer.optionId === "yes" && approval.allow
            ? approval.allow
            : approval.deny;
        await request("approval/decide", {
          approvalId: approval.key.approvalId,
          requirementId: approval.key,
          choiceId: choice.choiceId,
        }).catch(() => close(host));
        return;
      }
      const result = await dispatch(msg.method, msg.params || {});
      if (msg.id !== undefined) reply({ id: msg.id, result });
    } catch {
      if (msg?.id !== undefined)
        reply({ id: msg.id, error: { code: -32000, message: failure().message } });
    }
  })
  .on("close", () => close(host));
