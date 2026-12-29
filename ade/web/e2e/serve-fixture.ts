// Real CLI, real workspace and real permission checks. Only the HTTP model is scripted.
import { execFileSync, spawn, spawnSync, type ChildProcess } from "node:child_process";
import { once } from "node:events";
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  renameSync,
  unlinkSync,
  writeFileSync,
} from "node:fs";
import { createServer, type ServerResponse } from "node:http";
import { createServer as tcpServer } from "node:net";
import { delimiter, join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { stripVTControlCharacters } from "node:util";
import type { Page } from "@playwright/test";
import type { Transcript_Serialize } from "../src/bindings";
import { expect, invoke, newHome, removeHome, test as base, type Launch } from "./app";

const windows = process.platform === "win32";
const exe = windows ? ".exe" : "";
const cli = resolve(process.env.ADE_AGENT_CLI || `../../cli/target/debug/agent${exe}`);

// A detached CLI must outlive the window without inheriting CEF's listening socket.
function released(port: number) {
  // On Windows a server the window left running can keep the inherited socket. The next start then takes another port.
  if (process.platform === "win32") return Promise.resolve(true);
  return new Promise<boolean>((resolve, reject) => {
    const probe = tcpServer();
    probe.once("error", (error: NodeJS.ErrnoException) => {
      if (error.code === "EADDRINUSE") resolve(false);
      else reject(error);
    });
    probe.listen(port, "127.0.0.1", () => probe.close(() => resolve(true)));
  });
}

type Tool = { id: string; name: string; input: object };
type Reply = {
  onClose?: () => void;
  refusal?: boolean;
  maxTokens?: boolean;
  thought?: string;
  text?: string;
  afterWait?: string;
  tool?: Tool;
  wait?: Promise<void>;
  error?: string;
  inputTokens?: number;
  cacheRead?: number;
  cacheWrite?: number;
};
type Message = {
  role: string;
  content: { type: string; text?: string; tool_use_id?: string; content?: unknown; is_error?: boolean }[] | string;
};
type ModelRequest = { model: string; messages: Message[]; system?: unknown; tools?: unknown[] };

/** A separate response body chunk before a gate lets the test observe the stream *before* the tool runs. */
async function stream(response: ServerResponse, reply: Reply) {
  if (reply.onClose) response.once("close", reply.onClose);
  if (reply.error) {
    response.writeHead(400, { "content-type": "application/json" });
    response.end(JSON.stringify({ error: { type: "invalid_request_error", message: reply.error } }));
    return;
  }
  response.writeHead(200, { "content-type": "text/event-stream" });
  const send = (event: object) => response.write(`data: ${JSON.stringify(event)}\n\n`);
  const usage = {
    input_tokens: reply.inputTokens ?? 100,
    cache_read_input_tokens: reply.cacheRead,
    cache_creation_input_tokens: reply.cacheWrite,
  };
  send({ type: "message_start", message: { id: "local", usage } });
  let index = 0;
  if (reply.thought) {
    send({ type: "content_block_start", index, content_block: { type: "thinking", thinking: "" } });
    send({ type: "content_block_delta", index, delta: { type: "thinking_delta", thinking: reply.thought } });
    send({ type: "content_block_stop", index: index++ });
  }
  if (reply.text) {
    send({ type: "content_block_start", index, content_block: { type: "text", text: "" } });
    send({ type: "content_block_delta", index, delta: { type: "text_delta", text: reply.text } });
    if (reply.afterWait) {
      await reply.wait;
      send({ type: "content_block_delta", index, delta: { type: "text_delta", text: reply.afterWait } });
    }
    send({ type: "content_block_stop", index: index++ });
  }
  await reply.wait;
  if (reply.tool) {
    send({ type: "content_block_start", index, content_block: { type: "tool_use", ...reply.tool } });
    send({ type: "content_block_stop", index });
  }
  send({
    type: "message_delta",
    delta: {
      stop_reason: reply.tool ? "tool_use" : reply.refusal ? "refusal" : reply.maxTokens ? "max_tokens" : "end_turn",
    },
    usage: { output_tokens: 10 },
  });
  send({ type: "message_stop" });
  response.end();
}

/** A model of the test on loopback: it answers with the scripted `replies`, in order. */
export async function provider() {
  const replies: Reply[] = [];
  const requests: ModelRequest[] = [];
  const titleReplies: Reply[] = [];
  const reviewReplies: Reply[] = [];
  const titleRequests: ModelRequest[] = [];
  const summaryReplies: Reply[] = [];
  const summaryRequests: ModelRequest[] = [];
  const sideReplies: Reply[] = [];
  const sideRequests: ModelRequest[] = [];
  const suggestionReplies: Reply[] = [];
  const suggestionRequests: ModelRequest[] = [];
  // A background agent and its caller may reach the local HTTP server in either order.
  const children = new Map<string, Reply[]>();
  // Check all fields sent to the model, including background title requests. Never retain HTTP headers.
  const inputs: string[] = [];
  let listing = 0;
  const http = createServer(async (req, res) => {
    if (req.method !== "POST" || req.url !== "/v1/messages") {
      // The CLI asks here for a list of models as it starts, and takes no prompt before the answer.
      if (listing) await new Promise((ready) => setTimeout(ready, listing));
      res.writeHead(404).end("{}");
      return;
    }
    const chunks: Buffer[] = [];
    try {
      for await (const chunk of req) chunks.push(chunk);
    } catch {
      // The CLI stopped the turn while its request was still on the way.
      return;
    }
    const body = Buffer.concat(chunks).toString();
    inputs.push(body);
    const request = JSON.parse(body) as ModelRequest;
    if (!request.tools?.length && JSON.stringify(request.system ?? "").includes("You answer quick side questions")) {
      sideRequests.push(request);
      return stream(res, sideReplies.shift() ?? { error: "Unexpected side question." });
    }
    if (
      !request.tools?.length &&
      JSON.stringify(request.system ?? "").includes("You are a context summarization assistant.")
    ) {
      summaryRequests.push(request);
      return stream(res, summaryReplies.shift() ?? { error: "Unexpected summary request." });
    }
    if (!request.tools?.length && JSON.stringify(request.system ?? "").includes("You review tool calls")) {
      return stream(res, reviewReplies.shift() ?? { error: "Unexpected review request." });
    }
    if (!request.tools?.length && JSON.stringify(request.system ?? "").includes("Suggest one short")) {
      suggestionRequests.push(request);
      return stream(res, suggestionReplies.shift() ?? { error: "No suggestion scripted." });
    }
    // The title generator does not consume any of the user's scripted turns.
    if (!request.tools?.length) {
      titleRequests.push(request);
      return stream(res, titleReplies.shift() ?? { text: "Shared window" });
    }
    requests.push(request);
    const first = request.messages[0]?.content;
    const child = [...children.keys()].find((prompt) =>
      typeof first === "string"
        ? first.includes(prompt)
        : first?.some((part) => part.type === "text" && part.text?.includes(prompt)),
    );
    const reply = child ? children.get(child)?.shift() : replies.shift();
    if (reply) return stream(res, reply);
    res
      .writeHead(400)
      .end(JSON.stringify({ error: { type: "invalid_request_error", message: "No further turns expected" } }));
  });
  http.listen(0, "127.0.0.1");
  await once(http, "listening");
  const address = http.address();
  if (!address || typeof address === "string") throw new Error("Missing HTTP port");
  return {
    url: `http://127.0.0.1:${address.port}`,
    received: (text: string) => inputs.some((body) => body.includes(text)),
    requests,
    replies,
    /** Keeps the list of models back for `ms`. */
    slowModels: (ms: number) => void (listing = ms),
    scriptChild(prompt: string, ...answers: Reply[]) {
      children.set(prompt, answers);
    },
    titleRequests,
    titleReplies,
    reviewReplies,
    summaryRequests,
    summaryReplies,
    sideRequests,
    sideReplies,
    suggestionRequests,
    suggestionReplies,
    pause(reply: Reply) {
      let release!: () => void;
      const wait = new Promise<void>((ready) => (release = ready));
      replies.push({ ...reply, wait });
      return release;
    },
    close() {
      http.close();
      http.closeAllConnections();
    },
  };
}

type Line = {
  capabilities?: string[];
  seq?: number;
  session?: string;
  server?: number;
  generation?: number;
  reloading?: boolean;
  client?: number;
  live?: boolean;
  replay?: boolean;
  private?: boolean;
  output?: string;
  copy?: string;
  steered?: string;
  error?: string;
  turn?: "start" | "end";
  stopReason?: string;
  request?: { id: string; method: string };
  resolved?: string;
  update?: {
    sessionUpdate: string;
    title?: string;
    content?: { text?: string };
    availableCommands?: { name: string }[];
    configOptions?: { id: string; currentValue: string; options?: { value: string }[] }[];
    used?: number;
    size?: number;
  };
  control?: { id: number; result?: { text?: string }; error?: string };
};
type Cursor = { server: number; seq: number; generation?: number };

function socketClient(bridge: string, socket: string, hello: object, env: NodeJS.ProcessEnv) {
  const child = spawn(bridge, [socket], { env, stdio: ["pipe", "pipe", "inherit"] });
  const lines: Line[] = [];
  let screen = "";
  const notifications: string[] = [];
  const progress: string[] = [];
  let title = "";
  const send = (value: object) => child.stdin.write(`${JSON.stringify(value)}\n`);
  const key = (code: string) => send({ input: { type: "key", mods: 0, state: 0, kind: "press", code } });
  // A bridge stopped in the middle of a line leaves its first part, which the reader hands over after the end.
  let ended = false;
  child.stdout.once("end", () => (ended = true));
  const source = createInterface({ input: child.stdout });
  source.on("line", (text) => {
    if (ended) return;
    const line: Line = JSON.parse(text);
    if (line.output !== undefined) {
      // oxlint-disable-next-line no-control-regex -- OSC progress frames use ESC and BEL delimiters.
      for (const frame of line.output.matchAll(/\x1b\]9;4;([03])\x07/g)) progress.push(frame[1]!);
      for (const suffix of line.output.split("\x1b]777;notify;agent;").slice(1)) {
        const end = suffix.indexOf("\x07");
        if (end >= 0) notifications.push(suffix.slice(0, end));
      }
      // The title is an OSC 0 sequence, so stripping control characters removes it from the visible text.
      for (const suffix of line.output.split("\x1b]0;").slice(1)) {
        const end = suffix.indexOf("\x07");
        if (end >= 0) title = suffix.slice(0, end);
      }
      screen = (screen + stripVTControlCharacters(line.output)).slice(-32_768);
    } else lines.push(line);
  });
  const closed = once(child, "close");
  send({ protocol: 5, version: "ade-e2e", ...hello });
  return {
    lines,
    send,
    key,
    screen: () => screen,
    notifications,
    progress,
    title: () => title,
    prompt(text: string) {
      send({ input: { type: "paste", text } });
      key("Enter");
    },
    async disconnect() {
      child.stdin.end();
      await closed;
    },
  };
}

function sandbox(home: string, providerUrl: string) {
  const bin = join(home, "bin");
  const agent = join(bin, `agent${exe}`);
  mkdirSync(bin);
  copyFileSync(cli, agent);
  const cwd = join(home, "project");
  mkdirSync(cwd);
  const tmp = join(home, "tmp");
  mkdirSync(tmp);
  // Neither provider discovery (agy, muse) nor a shell snapshot may reach the user's installed accounts.
  const paths = windows
    ? [join(process.env.SystemRoot!, "System32"), join(process.env.ProgramFiles!, "Git", "bin")]
    : ["/usr/bin", "/bin"];
  // Glob and Grep run rg. Elsewhere it is in /usr/bin or Homebrew's folder, which the agent adds. Its folder
  // on Windows may hold agents too, so only the program comes along.
  const rg = windows && spawnSync("where.exe", ["rg.exe"], { encoding: "utf8" }).stdout?.split(/\r?\n/)[0];
  if (rg) copyFileSync(rg, join(bin, "rg.exe"));
  const env: Record<string, string> = {
    HOME: home,
    USERPROFILE: home,
    APPDATA: join(home, "AppData", "Roaming"),
    LOCALAPPDATA: join(home, "AppData", "Local"),
    TMPDIR: tmp,
    TEMP: tmp,
    TMP: tmp,
    PATH: [bin, ...paths].join(delimiter),
    XDG_CONFIG_HOME: join(home, ".config"),
    XDG_CACHE_HOME: join(home, ".cache"),
    GIT_CONFIG_NOSYSTEM: "1",
    GIT_CONFIG_GLOBAL: join(home, ".gitconfig"),
    AGENT_ACP_MCP_SERVERS: "[]",
    OPENROUTER_API_KEY: "",
    OPENROUTER_BASE_URL: providerUrl,
    OLLAMA_BASE_URL: providerUrl,
    NO_PROXY: "127.0.0.1",
    no_proxy: "127.0.0.1",
  };
  // Only OS / display variables are inherited. In particular CI credentials must never reach the shell tool.
  for (const key of [
    "DISPLAY",
    "XAUTHORITY",
    "WAYLAND_DISPLAY",
    "XDG_RUNTIME_DIR",
    "LANG",
    "SystemRoot",
    "WINDIR",
    "ComSpec",
    "ProgramFiles",
    "PATHEXT",
  ]) {
    if (process.env[key]) env[key] = process.env[key];
  }
  execFileSync("git", ["init", "-q", "-b", "main"], { cwd, env });
  const settings = {
    model: "fixture/first",
    small_model: "fixture/first",
    custom_providers: [
      {
        name: "fixture",
        base_url: providerUrl,
        api: "anthropic",
        models: ["first", "second"].map((id) => ({ id, context_window: 200000, max_tokens: 8192 })),
      },
    ],
    permission_mode: "ask",
    ponytail: "off",
    shell_snapshot: false,
    update_channel: "off",
    notifications: false,
  };
  mkdirSync(join(home, ".agents"));
  writeFileSync(join(home, ".agents", "settings.json"), JSON.stringify(settings));
  return { agent, cwd, env };
}

async function setup(home: string, launch: Launch, model: Awaited<ReturnType<typeof provider>>) {
  const { agent, cwd, env } = sandbox(home, model.url);
  const bridge = join(home, `socket${exe}`);
  execFileSync("rustc", ["--edition=2024", "e2e/fixtures/serve_socket.rs", "-o", bridge]);
  let server: ChildProcess | undefined;
  let app: Awaited<ReturnType<Launch>> | undefined;
  let removeRelay: (() => Promise<void>) | undefined;
  const clients: ReturnType<typeof socketClient>[] = [];
  const serveDir = join(home, ".agents", "serve");
  // Listed, not looked up: on Windows Node cannot stat a socket file, so `existsSync` is false and `rmSync` fails.
  const sockets = () => (existsSync(serveDir) ? readdirSync(serveDir).filter((file) => /^\d+\.sock$/.test(file)) : []);
  const connect = (path: string, hello: object) => {
    const client = socketClient(bridge, path, hello, env);
    clients.push(client);
    return client;
  };
  const stopServer = async () => {
    await removeRelay?.();
    removeRelay = undefined;
    // The window leaves the server running by design. Quit only servers on this private home's sockets.
    for (const socket of sockets()) {
      const closing = connect(join(serveDir, socket), { capabilities: ["events"] });
      closing.send({ prompt: [{ type: "text", text: "/quit" }] });
    }
    try {
      await expect.poll(sockets, { message: "the test session stopped" }).toHaveLength(0);
    } finally {
      await Promise.all(clients.splice(0).map((client) => client.disconnect()));
      if (server?.exitCode === null && server.signalCode === null) {
        const closed = once(server, "close");
        server.kill();
        await closed;
      }
    }
  };
  return {
    home,
    cwd,
    env,
    model,
    async open() {
      const current = await launch(home, env, { inheritEnv: false });
      app = {
        ...current,
        async quit() {
          const exitCode = await current.quit();
          await expect
            .poll(() => released(current.port), { message: `CEF released its test port ${current.port} after quit` })
            .toBe(true);
          return exitCode;
        },
      };
      return app;
    },
    startCLI({ trustProject = false, noSession = false, title = "", directory = cwd } = {}) {
      const options = trustProject ? ["serve", "--ask", "--trust"] : ["serve"];
      if (noSession) options.push("--no-session");
      if (title) options.push("--title", title);
      server = spawn(agent, options, { cwd: directory, env, stdio: "ignore" });
    },
    stopServer,
    /** Whether session server `pid` still has its socket. */
    serving: (pid: number) => sockets().includes(`${pid}.sock`),
    async attach(except?: number) {
      const candidates = () => sockets().filter((file) => file !== `${except}.sock`);
      await expect.poll(candidates, { message: "one matching agent serve in the test home" }).toHaveLength(1);
      const file = candidates()[0]!;
      const path = join(serveDir, file);
      let direct = path;
      const pid = parseInt(file, 10);
      const watch = async (resume?: Cursor, capabilities = ["events"]) => {
        const observer = connect(direct, { capabilities, resume });
        await expect.poll(() => observer.lines.some((line) => line.live)).toBe(true);
        expect(observer.lines[0]).toMatchObject({ server: pid, capabilities: expect.arrayContaining(capabilities) });
        return observer;
      };
      const managed = (resume?: Cursor) => watch(resume, ["events", "session_controls", "plugin_panels"]);
      const observer = await watch();
      const session = observer.lines.find((line) => line.session)?.session;
      if (!session) throw new Error("Missing CLI session id");
      const terminal = connect(path, { size: [120, 40], environment: "local", environments: ["local"] });
      await expect.poll(terminal.screen).not.toBe("");
      return {
        pid,
        session,
        observer,
        terminal,
        watch,
        managed,
        handshake: (hello: object) => connect(direct, hello),
        async requireControls() {
          const probe = connect(direct, { capabilities: ["events", "session_controls"] });
          await expect.poll(() => probe.lines.some((line) => line.live)).toBe(true);
          const supported = probe.lines[0]?.capabilities?.includes("session_controls");
          await probe.disconnect();
          test.skip(!supported, "This agent serve only advertises events. Run with a CLI supporting session_controls.");
        },
        async relayWindow(legacyAnswers: boolean | "no-controls" = false) {
          // Existing TUI and observer connections stay open. Only subsequent GUI connections pass through the relay.
          const target = path.replace(/\.sock$/, ".real");
          renameSync(path, target);
          direct = target;
          const args = [path, target];
          if (legacyAnswers) args.push(legacyAnswers === "no-controls" ? "--no-controls" : "--no-answer-files");
          const relay = spawn(bridge, args, { env, stdio: ["pipe", "pipe", "inherit"] });
          const closed = once(relay, "close");
          removeRelay = async () => {
            relay.kill();
            await closed;
            if (sockets().includes(file)) unlinkSync(path);
            renameSync(target, path);
            direct = path;
          };
          const greetings: { resume?: Cursor }[] = [];
          let gate = "";
          let answers = 0;
          let heartbeats = 0;
          createInterface({ input: relay.stdout }).on("line", (line) => {
            const event = JSON.parse(line);
            if (event.gate) gate = event.gate;
            else if (event.answerWritten) answers++;
            else if (event.heartbeat) heartbeats++;
            else greetings.push(event);
          });
          await expect.poll(sockets, { message: "window relay listening" }).toContain(file);
          return {
            greetings,
            answers: () => answers,
            heartbeats: () => heartbeats,
            async hold(mode: "hold" | "answer" | "resolution" = "hold") {
              relay.stdin.write(mode + "\n");
              await expect.poll(() => gate).toBe("armed");
            },
            held: () => expect.poll(() => gate).toBe("held"),
            async release() {
              relay.stdin.write("release\n");
              await expect.poll(() => gate).toBe("released");
            },
            drop: () => relay.stdin.write("drop\n"),
            resume: () => relay.stdin.write("resume\n"),
          };
        },
        history() {
          return readFileSync(join(home, ".agents", "sessions", session + ".jsonl"), "utf8")
            .trimEnd()
            .split("\n")
            .map((line) => JSON.parse(line) as { type: string; message: Message })
            .filter((record) => record.type === "message")
            .map((record) => record.message);
        },
      };
    },
    async stop() {
      try {
        if (app && app.process.exitCode === null && app.process.signalCode === null) await app.quit();
      } finally {
        await stopServer();
      }
    },
  };
}

export type Shared = Awaited<ReturnType<typeof setup>>;

export const test = base.extend<{ shared: Shared }>({
  shared: async ({ launch }, use) => {
    if (!existsSync(cli))
      throw new Error(`Missing CLI at ${cli}. Run cargo build --locked in cli/ or set ADE_AGENT_CLI.`);
    const home = newHome("ade-t3-serve-");
    const model = await provider();
    try {
      const session = await setup(home, launch, model);
      try {
        await use(session);
      } finally {
        await session.stop();
      }
    } finally {
      model.close();
      removeHome(home);
    }
  },
});

export async function findExisting(page: Page, session: string, state: "Running" | "Saved") {
  await page.keyboard.press("ControlOrMeta+k");
  const palette = page.getByRole("dialog", { name: "Command palette" });
  await expect(palette.getByPlaceholder("Search commands, projects, and threads...")).toBeFocused();
  await page.keyboard.type("Open Agent CLI session");
  await expect(palette.getByRole("option", { name: "Open Agent CLI session" })).toBeVisible();
  await page.keyboard.press("Enter");
  const dialog = page.getByRole("dialog", { name: "Agent CLI sessions" });
  const search = dialog.getByRole("searchbox", { name: "Search CLI sessions" });
  await expect(search).toBeVisible();
  await search.fill(session);
  const row = dialog.getByRole("button", { name: new RegExp(session) });
  // The list comes from a CLI started for it, which a busy Windows computer takes seconds to start.
  await expect(dialog.getByText("Reading sessions…")).toHaveCount(0, { timeout: 20_000 });
  // Surface a native error in Playwright's failure output instead of just reporting a missing row.
  await expect(row.or(dialog.getByRole("alert"))).toContainText(state);
  return { dialog, row };
}

export async function openExisting(page: Page, session: string, state: "Running" | "Saved") {
  const { dialog, row } = await findExisting(page, session, state);
  await row.click();
  await expect(dialog).toHaveCount(0);
  // The empty workspace may still stand there for a frame.
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", /./);
}

export async function transcriptOf(page: Page, id: string) {
  return (await invoke(page, "session_records", { id })) as Transcript_Serialize;
}

export { expect };
