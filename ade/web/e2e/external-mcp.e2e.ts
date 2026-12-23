// Use Agent in another app (MCP) end to end (plans/ade-t3-evidence/external-mcp.md; EXT-01, EXT-02, EXT-03, EXT-05,
// EXT-06), on a home the test owns. The app is the built one and its listener is client access's real one, on
// 127.0.0.1 and a port the system picks. The "app" that connects is this test: plain HTTP from Node to that port, as
// a client that is no browser sends it. Its redirect address is one nothing listens on and nothing ever opens, the
// webhook receiver is a server of this test on 127.0.0.1, sessions are seeded records, and the only agent that runs
// is the app's own stand-in (`--fake-agent`). Nothing outside the test's home is read or written, and nothing is
// sent beyond this computer.
import { QUIET } from "./diagnostics-env";
import { spawnSync } from "node:child_process";
import { createHash, createHmac } from "node:crypto";
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { createServer, request as httpRequest, type IncomingHttpHeaders, type Server } from "node:http";
import { connect, type AddressInfo } from "node:net";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import type { ClientAccessView, PairingTicket_Serialize } from "../src/client-access-bindings";
import type { ExternalMcpView } from "../src/external-mcp-bindings";
import { expect, invoke, newHome, readIndex, seedIndex, seedSession, test } from "./app";

/** The page's entry in the settings navigation (`settings-sections.ts`, id `access`). */
const PAGE = "Sharing & access";
const LOCAL = "127.0.0.1";
const READ = "orchestration:read";
const OPERATE = "orchestration:operate";
/** Where the test's app says it is sent back to. Nothing listens there and the test never opens it. */
const REDIRECT = `http://${LOCAL}:53111/callback`;
/** A PKCE verifier of the test's own, and the challenge an authorization server is given for it. */
const VERIFIER = "e2e-verifier-0123456789-abcdefghijklmnopqrstuvwxyz-0123456789";
const CHALLENGE = createHash("sha256").update(VERIFIER).digest("base64url");
const CODE = /[2-9A-HJ-NP-Z]{4}-[2-9A-HJ-NP-Z]{4}-[2-9A-HJ-NP-Z]{4}/;

const access = (app: Page) => invoke(app, "client_access_view") as Promise<ClientAccessView>;
const view = (app: Page) => invoke(app, "external_mcp_view") as Promise<ExternalMcpView>;

/** What the listener answered. `json` is the body when it is JSON: read it with `at`. */
type Answer = { status: number; headers: IncomingHttpHeaders; text: string; json: unknown };
type Fields = Record<string, unknown>;
type RpcAnswer = { result?: Fields; error?: { code: number; message: string; data?: unknown } };

/** The value at `path` of something read from JSON, or undefined where the path ends early. */
function at(value: unknown, ...path: (string | number)[]): unknown {
  let found = value;
  for (const key of path) {
    if (found === null || typeof found !== "object") return undefined;
    found = (found as Record<string | number, unknown>)[key];
  }
  return found;
}

/** One request to the listener, as a client that is no browser sends it. */
function send(
  port: number,
  method: string,
  path: string,
  options: { token?: string; json?: unknown; form?: Record<string, string>; headers?: Record<string, string> } = {},
): Promise<Answer> {
  const body =
    options.json !== undefined
      ? JSON.stringify(options.json)
      : options.form
        ? new URLSearchParams(options.form).toString()
        : undefined;
  const type = options.json !== undefined ? "application/json" : "application/x-www-form-urlencoded";
  return new Promise((resolve, reject) => {
    const request = httpRequest(
      {
        host: LOCAL,
        port,
        method,
        path,
        agent: false,
        headers: {
          ...(body === undefined ? {} : { "Content-Type": type, "Content-Length": Buffer.byteLength(body) }),
          ...(options.token ? { Authorization: `Bearer ${options.token}` } : {}),
          ...options.headers,
        },
      },
      (response) => {
        const chunks: Buffer[] = [];
        response.on("data", (chunk: Buffer) => chunks.push(chunk));
        response.on("end", () => {
          const text = Buffer.concat(chunks).toString("utf8");
          let json: unknown = undefined;
          try {
            json = JSON.parse(text);
          } catch {
            // Not every answer is JSON: a page, or no body at all.
          }
          resolve({ status: response.statusCode ?? 0, headers: response.headers, text, json });
        });
      },
    );
    request.on("error", reject);
    request.end(body);
  });
}

/** Whether anything accepts a connection on `host:port`. */
function listening(host: string, port: number): Promise<boolean> {
  return new Promise((resolve) => {
    const socket = connect({ host, port });
    const done = (open: boolean) => {
      socket.destroy();
      resolve(open);
    };
    socket.setTimeout(1500, () => done(false));
    socket.once("connect", () => done(true));
    socket.once("error", () => done(false));
  });
}

/** One JSON-RPC message to the endpoint: the whole answer, with its status. */
const rpcRaw = (port: number, token: string, method: string, params: unknown = {}) =>
  send(port, "POST", "/mcp", { token, json: { jsonrpc: "2.0", id: 1, method, params } });

/** One JSON-RPC message the endpoint answers: its `result`, or its `error`. */
async function rpc(port: number, token: string, method: string, params: unknown = {}) {
  const answer = await rpcRaw(port, token, method, params);
  expect(answer.status, `${method}: ${answer.text}`).toBe(200);
  return answer.json as RpcAnswer;
}

/** A tool's answer: what it returned, and whether that is a refusal. */
async function tool(port: number, token: string, name: string, args: unknown = {}) {
  const answer = await rpc(port, token, "tools/call", { name, arguments: args });
  expect(answer.error, `${name}: ${JSON.stringify(answer.error)}`).toBeUndefined();
  return { value: (answer.result?.structuredContent ?? {}) as Fields, refused: answer.result?.isError === true };
}

/** Waits for the turn `runId` started in `threadId`, as an app does: one wait after another until it is over. */
async function settled(port: number, token: string, threadId: string, runId: unknown) {
  await expect
    .poll(
      async () => (await tool(port, token, "agent_thread_wait", { threadId, runId, timeoutMs: 5000 })).value.status,
      {
        timeout: 60_000,
        message: "the turn ends",
      },
    )
    .toBe("idle");
}

async function toolNames(port: number, token: string, headers: Record<string, string> = {}) {
  const listed = await send(port, "POST", "/mcp", {
    token,
    headers,
    json: { jsonrpc: "2.0", id: 1, method: "tools/list" },
  });
  expect(listed.status).toBe(200);
  return (at(listed.json, "result", "tools") as { name: string }[]).map((found) => found.name);
}

/** The test's app registers itself and asks to sign in: its client id, and the sign-in that now waits. */
async function askToSignIn(port: number, name: string, scope = `${READ} ${OPERATE}`) {
  const registered = await send(port, "POST", "/oauth/mcp/register", {
    json: {
      client_name: name,
      redirect_uris: [REDIRECT],
      token_endpoint_auth_method: "none",
      grant_types: ["authorization_code"],
      response_types: ["code"],
    },
  });
  expect(registered.status, registered.text).toBe(201);
  const clientId = at(registered.json, "client_id") as string;
  const query = new URLSearchParams({
    response_type: "code",
    client_id: clientId,
    redirect_uri: REDIRECT,
    code_challenge_method: "S256",
    code_challenge: CHALLENGE,
    state: "e2e-state",
    scope,
  });
  const sent = await send(port, "GET", `/oauth/mcp/authorize?${query}`);
  expect(sent.status, sent.text).toBe(302);
  const location = String(sent.headers.location);
  expect(location).toMatch(/^\/connect-agent\?request=[A-Za-z0-9_-]{22}$/);
  return { clientId, request: location.slice(location.indexOf("=") + 1), page: location };
}

/** What the sign-in page sends: it alone can add the header, and a browser says where a request is from. */
const decide = (port: number, body: unknown, headers: Record<string, string> = { "X-Agent-Client": "1" }) =>
  send(port, "POST", "/oauth/mcp/decision", {
    json: body,
    headers: { ...headers, Origin: `http://${LOCAL}:${port}` },
  });

/** The test's app trades the code it was sent back with for its token. */
async function exchange(port: number, clientId: string, redirect: string) {
  const back = new URL(redirect);
  expect(`${back.origin}${back.pathname}`).toBe(REDIRECT);
  expect(back.searchParams.get("state")).toBe("e2e-state");
  expect(back.searchParams.get("iss")).toBe(`http://${LOCAL}:${port}`);
  const code = back.searchParams.get("code") ?? "";
  expect(code.length).toBeGreaterThan(20);
  const form = {
    grant_type: "authorization_code",
    code,
    code_verifier: VERIFIER,
    client_id: clientId,
    redirect_uri: REDIRECT,
  };
  const token = await send(port, "POST", "/oauth/mcp/token", { form });
  expect(token.status, token.text).toBe(200);
  expect(at(token.json, "token_type")).toBe("Bearer");
  return {
    code,
    form,
    token: at(token.json, "access_token") as string,
    scope: at(token.json, "scope") as string,
  };
}

/** Every file under `dir`, for "the secret is written nowhere". */
function filesUnder(dir: string): string[] {
  if (!existsSync(dir)) return [];
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    return entry.isDirectory() ? filesUnder(path) : entry.isFile() ? [path] : [];
  });
}

function expectNowhere(store: string, secrets: Record<string, string>) {
  for (const file of filesUnder(store)) {
    if (statSync(file).size > 8 * 1024 * 1024) continue;
    const text = readFileSync(file, "latin1");
    for (const [what, secret] of Object.entries(secrets)) {
      expect(text.includes(secret), `${what} is not in ${file}`).toBe(false);
    }
  }
}

/** Settings → Sharing & access → the section this feature adds below client access. */
async function openSection(page: Page) {
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("region", { name: "Settings" });
  await settings
    .getByRole("navigation", { name: "Settings pages" })
    .getByRole("button", { name: PAGE, exact: true })
    .click();
  return settings.getByRole("region", { name: "Use Agent in another app", exact: true });
}

/** A webhook receiver of the test's own on 127.0.0.1: it echoes a challenge and keeps what it is sent. */
async function receiver() {
  const got: { headers: IncomingHttpHeaders; body: string }[] = [];
  const server: Server = createServer((request, response) => {
    const chunks: Buffer[] = [];
    request.on("data", (chunk: Buffer) => chunks.push(chunk));
    request.on("end", () => {
      const body = Buffer.concat(chunks).toString("utf8");
      got.push({ headers: request.headers, body });
      let sent: { type?: string; challenge?: string } = {};
      try {
        sent = JSON.parse(body);
      } catch {
        // Kept as it came; the test says what is wrong with it.
      }
      response.writeHead(200, { "Content-Type": "application/json" });
      response.end(JSON.stringify(sent.type === "verification" ? { challenge: sent.challenge } : {}));
    });
  });
  await new Promise<void>((resolve) => server.listen(0, LOCAL, resolve));
  const port = (server.address() as AddressInfo).port;
  return { origin: `http://${LOCAL}:${port}`, got, close: () => new Promise((resolve) => server.close(resolve)) };
}

/** Whether a delivery is signed with `secret` as Standard Webhooks signs: an HMAC over its id, time and body. */
function signed(delivery: { headers: IncomingHttpHeaders; body: string }, secret: string) {
  const key = Buffer.from(secret.replace(/^whsec_/, ""), "base64");
  const message = `${delivery.headers["webhook-id"]}.${delivery.headers["webhook-timestamp"]}.${delivery.body}`;
  const tag = createHmac("sha256", key).update(message).digest("base64");
  return delivery.headers["webhook-signature"] === `v1,${tag}`;
}

test("the endpoint is there only while client access is on, and tells an app how to sign in", async ({ launch }) => {
  const home = newHome();
  const store = join(home, ".agents", "app");
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: [] }]);
  const app = await launch(home);

  const mcp = (...args: string[]) =>
    spawnSync(process.env.ADE_APP!, ["mcp", "url", ...args], {
      env: { HOME: home, CFFIXED_USER_HOME: home, TMPDIR: join(home, "tmp"), PATH: process.env.PATH },
      encoding: "utf8",
      timeout: 10_000,
    });
  const before = await view(app.page);
  expect(before).toMatchObject({ problem: "", pending: [], scopes: [READ, OPERATE] });
  expect(before.webhooks).toMatchObject({ enabled: false, origins: [], subscriptions: [] });
  expect(existsSync(join(store, "external-mcp.json")), "nothing is written before anything is asked").toBe(false);
  const names = before.tools.map((found) => found.name);
  expect(names).toContain("agent_thread_list");
  // Negative: no tool approves an action, sets a permission mode, reads a file, opens a terminal or runs a command.
  for (const hidden of ["approve", "permission", "mode", "file", "terminal", "shell", "exec", "command", "secret"]) {
    expect(
      names.filter((name) => name.includes(hidden)),
      hidden,
    ).toEqual([]);
  }
  // Only reading and operating are given: no tool asks for another scope.
  expect([...new Set(before.tools.map((found) => found.scope))].sort()).toEqual([OPERATE, READ]);

  const section = await openSection(app.page);
  await expect(section).toContainText("Use Agent in another app (MCP)");
  await expect(section).toContainText("Turn on client access first: no app can connect now.");
  await expect(section).toContainText("No app is connected.");
  await expect(section).not.toContainText("MCP URL");

  const on = (await invoke(app.page, "client_access_enable", { enabled: true })) as ClientAccessView;
  expect(on.running).toBe(true);
  const origin = on.local;
  if (process.platform !== "win32") {
    const plain = mcp();
    expect(plain.status, plain.stderr).toBe(0);
    expect(plain.stdout.trim()).toBe(origin + "/mcp");
    const result = mcp("--json");
    expect(result.status, result.stderr).toBe(0);
    expect(JSON.parse(result.stdout)).toEqual({ url: origin + "/mcp", connect: false });
    expect(mcp("--unknown").status).toBe(2);
  }
  await expect(section).toContainText(`${origin}/mcp`);

  // Discovery: where the endpoint is, who signs a client in, and that only a public client with S256 is taken.
  for (const path of ["/.well-known/oauth-protected-resource", "/.well-known/oauth-protected-resource/mcp"]) {
    const resource = await send(on.port, "GET", path);
    expect(resource.status).toBe(200);
    expect(resource.json).toMatchObject({
      resource: `${origin}/mcp`,
      authorization_servers: [origin],
      bearer_methods_supported: ["header"],
      scopes_supported: [READ, OPERATE],
    });
  }
  const server = (await send(on.port, "GET", "/.well-known/oauth-authorization-server")).json;
  expect(server).toMatchObject({
    issuer: origin,
    authorization_endpoint: `${origin}/oauth/mcp/authorize`,
    token_endpoint: `${origin}/oauth/mcp/token`,
    registration_endpoint: `${origin}/oauth/mcp/register`,
    revocation_endpoint: `${origin}/oauth/mcp/revoke`,
    grant_types_supported: ["authorization_code"],
    code_challenge_methods_supported: ["S256"],
    token_endpoint_auth_methods_supported: ["none"],
    scopes_supported: [READ, OPERATE],
  });

  // Without a token the endpoint says where one is given, and gives nothing else away.
  const bare = await send(on.port, "POST", "/mcp", { json: { jsonrpc: "2.0", id: 1, method: "tools/list" } });
  expect([bare.status, at(bare.json, "error", "code")]).toEqual([401, "unpaired"]);
  expect(String(bare.headers["www-authenticate"])).toBe(
    `Bearer resource_metadata="${origin}/.well-known/oauth-protected-resource/mcp"`,
  );
  expect(bare.text).not.toContain("agent_thread");
  expect((await rpcRaw(on.port, "a-guess", "tools/list")).status).toBe(401);
  // It takes one message in a POST, and keeps no session of its own.
  expect((await send(on.port, "GET", "/mcp")).status).toBe(405);
  // Under a name nobody declared it answers nothing.
  const misdirected = await send(on.port, "GET", "/.well-known/oauth-authorization-server", {
    headers: { Host: `attacker.example:${on.port}` },
  });
  expect(misdirected.status).toBe(421);
  // The sign-in page is three files of this computer's own, frames nowhere, and knows no sign-in nobody started.
  const stray = await send(on.port, "GET", "/connect-agent");
  expect(stray.status).toBe(200);
  expect(String(stray.headers["content-security-policy"])).toContain("frame-ancestors 'none'");
  expect(String(stray.headers["content-security-policy"])).toContain("default-src 'none'");
  expect((await send(on.port, "GET", "/oauth/mcp/approval?request=AAAAAAAAAAAAAAAAAAAAAA")).status).toBe(404);
  // An app that is not registered here is sent nowhere: it gets a page that says so.
  const unregistered = await send(
    on.port,
    "GET",
    `/oauth/mcp/authorize?response_type=code&client_id=nobody&redirect_uri=${encodeURIComponent(REDIRECT)}`,
  );
  expect(unregistered.status).toBe(400);
  expect(unregistered.headers.location).toBeUndefined();
  expect((await view(app.page)).pending).toEqual([]);

  // Client access off: the endpoint is gone with its port.
  await invoke(app.page, "client_access_enable", { enabled: false });
  expect(await listening(LOCAL, on.port), "the port is closed").toBe(false);
  if (process.platform !== "win32") {
    const off = mcp("--json");
    expect(off.status).toBe(1);
    expect(off.stdout).toBe("");
  }
  await expect(section).not.toContainText("MCP URL");
  await app.quit();
});

test("an app signs in with the owner's answer in the window, reads what it was given, and is gone with the revoke", async ({
  launch,
}) => {
  const home = newHome();
  const store = join(home, ".agents", "app");
  seedIndex(home, [
    { id: "open", title: "Shared work", cwd: home, updated: 2, command: [] },
    // The in-memory private flag is never serialized. A saved launch command carries the privacy choice.
    { id: "secret", title: "Private work", cwd: home, updated: 1, command: ["agent", "serve", "--no-session"] },
  ]);
  const app = await launch(home);
  const on = (await invoke(app.page, "client_access_enable", { enabled: true })) as ClientAccessView;
  const section = await openSection(app.page);
  await expect(section).not.toContainText("Waiting for your approval");

  // The app asks. Nothing is paired by asking, and the page it is sent to cannot approve by itself.
  const asked = await askToSignIn(on.port, "E2E Assistant");
  const consent = await send(on.port, "GET", asked.page);
  expect(consent.status).toBe(200);
  expect(consent.text).toContain("Connect an app to Agent");
  expect(consent.text, "nothing an app said is written into the page").not.toContain("E2E Assistant");
  expect(String(consent.headers["content-security-policy"])).toContain("frame-ancestors 'none'");
  const waiting = await send(on.port, "GET", `/oauth/mcp/approval?request=${asked.request}`);
  expect(at(waiting.json, "result")).toMatchObject({
    state: "pending",
    app: { name: "E2E Assistant", redirect: `${LOCAL}:53111`, loopback: true },
    asked: [READ, OPERATE],
  });
  const early = await decide(on.port, { request: asked.request, decision: "continue" });
  expect(early.status, "the page cannot continue a sign-in nobody approved").toBe(409);
  const noCode = await decide(on.port, { request: asked.request, decision: "approve" });
  expect(noCode.status, "and it cannot approve without a code of the owner's").toBe(400);
  const foreign = await decide(on.port, { request: asked.request, decision: "deny" }, {});
  expect([foreign.status, at(foreign.json, "error", "code")], "a form cannot answer for the owner").toEqual([
    403,
    "origin",
  ]);
  const elsewhere = await send(on.port, "POST", "/oauth/mcp/decision", {
    json: { request: asked.request, decision: "deny" },
    headers: { "X-Agent-Client": "1", Origin: "https://attacker.example" },
  });
  expect([elsewhere.status, at(elsewhere.json, "error", "code")], "nor can a page of another site").toEqual([
    403,
    "origin",
  ]);
  expect((await access(app.page)).clients).toEqual([]);

  // The owner sees it in Settings, with who asks and where the access goes, and what the app asked for is not taken.
  await expect(section).toContainText("Waiting for your approval");
  await section.getByRole("button", { name: "Review E2E Assistant" }).click();
  const dialog = app.page.getByRole("dialog", { name: "Agent sign-in" });
  await expect(dialog).toContainText("Connect E2E Assistant");
  await expect(dialog).toContainText("name set by the app");
  await expect(dialog).toContainText(`${LOCAL}:53111 on the computer whose browser opened the sign-in`);
  await expect(dialog).toContainText("Operate tasks · you decide below");
  await expect(dialog).toContainText("Only approve a sign-in you just started.");
  await expect(dialog.getByRole("button", { name: "Choose what it may do" })).toBeDisabled();
  await expect(dialog.getByRole("radio", { checked: true })).toHaveCount(0);
  // The owner gives less than was asked: reading only.
  await dialog.getByRole("radio", { name: /^Read only/ }).click();
  const approve = dialog.getByRole("button", { name: "Approve Read only" });
  await expect(approve).toBeEnabled();
  await approve.click();
  await expect(dialog).toContainText("Approved. Go back to the browser that asked");
  await dialog.getByRole("button", { name: "Done" }).click();
  await expect(section).not.toContainText("Waiting for your approval");
  expect((await access(app.page)).clients, "nothing is paired until the browser that asked comes back for it").toEqual(
    [],
  );

  // The page hears the answer, and the app is sent back with a code it trades once for its token.
  const answered = await send(on.port, "GET", `/oauth/mcp/approval?request=${asked.request}`);
  expect(at(answered.json, "result", "state")).toBe("approved");
  const continued = await decide(on.port, { request: asked.request, decision: "continue" });
  expect(continued.status, continued.text).toBe(200);
  const signedIn = await exchange(on.port, asked.clientId, at(continued.json, "result", "redirect") as string);
  expect(signedIn.scope, "what the owner chose, not what the app asked for").toBe(READ);
  const again = await send(on.port, "POST", "/oauth/mcp/token", { form: signedIn.form });
  expect([again.status, at(again.json, "error")], "an authorization code works once").toEqual([400, "invalid_grant"]);
  const { token } = signedIn;

  // It is a paired client of its own kind, with the name it gave and the one scope.
  const paired = (await access(app.page)).clients;
  expect(paired).toHaveLength(1);
  expect(paired[0]).toMatchObject({ kind: "agent", scopes: [READ] });
  expect([paired[0]!.label, paired[0]!.device]).toContain("E2E Assistant");
  await expect(section).toContainText("1 app is connected.");

  // The endpoint speaks MCP to it, and lists what reading gives.
  const hello = await rpc(on.port, token, "initialize", {
    protocolVersion: "2025-06-18",
    capabilities: {},
    clientInfo: { name: "e2e", version: "1" },
  });
  expect(hello.result).toMatchObject({ protocolVersion: "2025-06-18", serverInfo: { name: "agent" } });
  const listed = await toolNames(on.port, token);
  expect(listed).toContain("agent_thread_list");
  expect(listed).toContain("agent_thread_read");
  expect(listed, "a client that reads is offered nothing that acts").not.toContain("agent_thread_send");
  expect(listed).not.toContain("agent_thread_launch");
  // A client that defers its tools gets the two that find and call the rest, with the same permissions.
  expect(await toolNames(on.port, token, { "agent-tool-exposure": "deferred-proxy" })).toEqual([
    "tool_search",
    "tool_call",
  ]);
  const search = async (query: string) =>
    ((await tool(on.port, token, "tool_search", { query })).value.tools as { name: string }[]).map(
      (found) => found.name,
    );
  expect(await search("list threads")).toContain("agent_thread_list");
  expect(await search("agent_thread_send"), "a search finds nothing the client may not call").not.toContain(
    "agent_thread_send",
  );

  // It reads what is shared, and a private session does not exist for it, whichever way it asks.
  const threads = await tool(on.port, token, "agent_thread_list");
  expect(threads.refused).toBe(false);
  expect(JSON.stringify(threads.value)).toContain("Shared work");
  expect(JSON.stringify(threads.value)).not.toContain("Private work");
  const byTitle = await tool(on.port, token, "agent_thread_list", { titleContains: "Private" });
  expect(byTitle.value).toMatchObject({ threads: [], total: 0 });
  const proxied = await tool(on.port, token, "tool_call", { name: "agent_thread_list", arguments: {} });
  expect(JSON.stringify(proxied.value)).toContain("Shared work");
  expect(JSON.stringify(proxied.value)).not.toContain("Private work");
  const shared = await tool(on.port, token, "agent_thread_read", { threadId: "open" });
  expect(shared.refused, JSON.stringify(shared.value)).toBe(false);
  const hidden = await tool(on.port, token, "agent_thread_read", { threadId: "secret" });
  const missing = await tool(on.port, token, "agent_thread_read", { threadId: "no-such" });
  expect([hidden.refused, hidden.value.code]).toEqual([true, "thread_not_found"]);
  expect(hidden.value, "a private session answers as one that is not there").toEqual(missing.value);

  // What it was not given is refused before the app's sessions hear of it, directly and through the proxy.
  const sent = await tool(on.port, token, "agent_thread_send", { threadId: "open", message: "hi" });
  expect([sent.refused, sent.value.code]).toEqual([true, "capability_denied"]);
  const byProxy = await tool(on.port, token, "tool_call", {
    name: "agent_thread_send",
    arguments: { threadId: "open", message: "hi" },
  });
  expect([byProxy.refused, byProxy.value.code]).toEqual([true, "capability_denied"]);
  const unknown = await rpc(on.port, token, "tools/call", { name: "agent_thread_approve", arguments: {} });
  expect(unknown.error?.code, "a tool that does not exist is not called").toBe(-32602);
  // The same token opens nothing more through client access's own API.
  const identity = await send(on.port, "GET", "/client/v1/me", { token });
  expect([identity.status, at(identity.json, "error", "code")]).toEqual([403, "forbidden"]);
  const beyond: [string, Fields][] = [
    ["term_open", {}],
    ["terminal_open", {}],
    ["session_action", { id: "open", action: "command", text: "/help" }],
    ["usage_limits", {}],
    ["session_files", { id: "open" }],
  ];
  for (const [method, params] of beyond) {
    const other = await send(on.port, "POST", `/client/v1/call/${method}`, { token, json: params });
    expect([other.status, at(other.json, "error", "code")], method).toEqual([403, "forbidden"]);
  }
  const operate = await send(on.port, "POST", "/client/v1/call/send_prompt", {
    token,
    json: { id: "open", text: "hi", attachments: [], key: "e2e-direct-0001" },
  });
  expect(operate.status).toBe(403);

  // The bridge uses the test client's own OAuth grant and the same scope checks as HTTP.
  const bridge = (args: string[], input = "") => {
    const result = spawnSync(process.env.ADE_APP!, args, {
      env: {
        HOME: home,
        CFFIXED_USER_HOME: home,
        TMPDIR: join(home, "tmp"),
        PATH: process.env.PATH,
        AGENT_ACP_MCP_ENDPOINT: on.local + "/mcp",
        AGENT_ACP_MCP_AUTHORIZATION: "Bearer " + token,
        AGENT_ACP_MCP_TOOL_EXPOSURE: "deferred-proxy",
      },
      input,
      encoding: "utf8",
      timeout: 12_000,
    });
    expect((result.stdout + result.stderr).includes(token)).toBe(false);
    return result;
  };
  const requests = [
    {
      id: 1,
      method: "initialize",
      params: { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "Fixture", version: "1" } },
    },
    { method: "notifications/initialized" },
    { id: 2, method: "tools/list" },
    {
      id: 3,
      method: "tools/call",
      params: { name: "tool_call", arguments: { name: "agent_thread_list", arguments: {} } },
    },
  ];
  const output = bridge(
    ["acp-mcp-bridge"],
    requests.map((r) => JSON.stringify({ jsonrpc: "2.0", ...r })).join("\n") + "\n",
  );
  expect(output.status, output.stderr).toBe(0);
  const responses = output.stdout
    .trim()
    .split("\n")
    .map((line) => JSON.parse(line));
  expect(responses.map((r) => r.id)).toEqual([1, 2, 3]);
  expect(responses[1].result.tools.map((t: { name: string }) => t.name)).toEqual(["tool_search", "tool_call"]);
  expect(JSON.stringify(responses[2].result)).toContain("Shared work");
  expect(output.stdout).not.toContain("Private work");
  const once = ["acp-mcp-call", "agent_thread_list", "{}"];
  const listedOnce = bridge(once);
  expect(listedOnce.status, listedOnce.stderr).toBe(0);
  expect(listedOnce.stdout).toContain("Shared work");
  expect(listedOnce.stdout).not.toContain("Private work");

  // The owner revokes it where every client is listed: it stops at its next call, and says why.
  await invoke(app.page, "client_access_revoke", { id: paired[0]!.id });
  const revoked = bridge(once);
  expect(revoked.status).toBe(1);
  expect(revoked.stdout).toBe("");
  const after = await rpcRaw(on.port, token, "tools/list");
  expect([after.status, at(after.json, "error", "code")]).toEqual([401, "revoked"]);
  await expect(section).toContainText("No app is connected.");

  // Neither the token nor the authorization code was written anywhere under the app's folder.
  expect(statSync(join(store, "external-mcp.json")).mode & 0o777, "the settings file is the owner's alone").toBe(0o600);
  expectNowhere(store, { "the token": token, "the authorization code": signedIn.code });
  await app.quit();
});

test("the wizard hands an app the address and a one-time code that signs in one app, once", async ({ launch }) => {
  const home = newHome();
  const store = join(home, ".agents", "app");
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: [] }]);
  const app = await launch(home);
  const on = (await invoke(app.page, "client_access_enable", { enabled: true })) as ClientAccessView;
  const section = await openSection(app.page);

  await section.getByRole("button", { name: "Connect an app" }).click();
  const wizard = app.page.getByRole("dialog", { name: "Use Agent in another app (MCP)" });
  await expect(wizard).toContainText("Which app?");
  const next = wizard.getByRole("button", { name: "Next" });
  await expect(next, "nothing is chosen for the owner").toBeDisabled();
  for (const name of ["Claude", "ChatGPT", "OpenClaw", "Hermes Agent"]) {
    await expect(wizard.getByRole("button", { name, exact: true })).toBeVisible();
  }

  // A cloud app cannot reach 127.0.0.1, and Agent starts no tunnel: the wizard says so and offers no way to try.
  await wizard.getByRole("button", { name: "Claude", exact: true }).click();
  await next.click();
  await expect(wizard).toContainText("What can Claude do?");
  await expect(wizard.getByRole("radio", { name: /^Read only/ })).toHaveAttribute("aria-checked", "true");
  await expect(wizard).toContainText("No level lets an app approve an action");
  await next.click();
  await expect(wizard).toContainText("Claude runs in the cloud, so it cannot reach 127.0.0.1 on this computer.");
  await expect(wizard).toContainText("Agent starts no tunnel for you.");
  await expect(wizard.getByRole("button", { name: "Open in Claude" })).toHaveCount(0);
  await expect(wizard.getByRole("button", { name: "Get code" })).toHaveCount(0);

  // Any other app on this computer: the address, the general steps, and a code only when the owner asks for one.
  await wizard.getByRole("button", { name: "1. App" }).click();
  await wizard.getByRole("button", { name: "Something else…" }).click();
  await next.click();
  await expect(wizard).toContainText("What can the app do?");
  await wizard.getByRole("radio", { name: /^Operate tasks/ }).click();
  await next.click();
  await expect(wizard).toContainText(`${on.local}/mcp`);
  await expect(wizard).toContainText("Add a remote MCP server with OAuth.");
  await expect(wizard).toContainText("Apps that require their own client ID cannot connect.");
  await expect(wizard).toContainText("Code to approve Operate tasks");
  expect((await wizard.innerText()).match(CODE), "no code is made before the owner asks").toBeNull();
  expect((await access(app.page)).pairings).toEqual([]);

  await wizard.getByRole("button", { name: "Get code" }).click();
  await expect(wizard).toContainText("one use");
  const code = (await wizard.innerText()).match(CODE)?.[0] ?? "";
  expect(code).toMatch(CODE);
  const pairings = (await access(app.page)).pairings;
  expect(pairings).toHaveLength(1);
  expect(pairings[0]).toMatchObject({ label: "MCP app", scopes: [READ, OPERATE], address: on.local });
  expect(JSON.stringify(await view(app.page)), "the view of the endpoint carries no code").not.toContain(code);

  // Negative: a code for an app pairs no device, a device's code signs no app in, and a guess signs nobody in.
  const other = (await invoke(app.page, "external_mcp_pair", {
    label: "E2E other app",
    scopes: [READ],
    address: null,
  })) as PairingTicket_Serialize;
  const asDevice = await send(on.port, "POST", "/client/v1/pair", { json: { code: other.code, bearer: true } });
  expect(asDevice.status, "an app's code pairs no device").not.toBe(200);
  expect(at(asDevice.json, "result", "token")).toBeUndefined();
  const devices = (await invoke(app.page, "client_access_pair", {
    label: "E2E phone",
    scopes: [READ],
    address: null,
  })) as PairingTicket_Serialize;
  const asked = await askToSignIn(on.port, "E2E Wizard App");
  const withDeviceCode = await decide(on.port, { request: asked.request, decision: "approve", code: devices.code });
  expect(withDeviceCode.status, "a device's code signs no app in").not.toBe(200);
  expect(at(withDeviceCode.json, "result")).toBeUndefined();
  const guess = await decide(on.port, { request: asked.request, decision: "approve", code: "AAAA-AAAA-AAAA" });
  expect(guess.status).toBe(403);
  expect((await access(app.page)).clients, "nobody is paired by a refusal").toEqual([]);
  // Negative: an outside app is given reading and operating, and nothing else, whoever asks.
  await expect(
    invoke(app.page, "external_mcp_pair", { label: "E2E wide", scopes: [READ, "filesystem:read"], address: null }),
  ).rejects.toThrow(/An outside app can be given/);

  // The owner types the wizard's code on the sign-in page: the app is signed in with what the code carries.
  const approved = await decide(on.port, { request: asked.request, decision: "approve", code });
  expect(approved.status, approved.text).toBe(200);
  const signedIn = await exchange(on.port, asked.clientId, at(approved.json, "result", "redirect") as string);
  expect(signedIn.scope).toBe(`${READ} ${OPERATE}`);
  const listed = await toolNames(on.port, signedIn.token);
  expect(listed).toContain("agent_thread_send");
  const localOnly = /^(?:agent_)?(?:delegate_task$|request_secret$|html_render$|preview_|device_)/;
  expect(listed.filter((name) => localOnly.test(name))).toEqual([]);
  for (const name of ["delegate_task", "request_secret", "html_render", "preview_open", "device_list"]) {
    const search = await tool(on.port, signedIn.token, "tool_search", { query: name });
    expect(search.refused).toBe(false);
    expect((search.value.tools as { name: string }[]).filter((entry) => localOnly.test(entry.name))).toEqual([]);
    const denied = await rpc(on.port, signedIn.token, "tools/call", {
      name: "tool_call",
      arguments: { name, arguments: {} },
    });
    expect(denied.error?.code).toBe(-32602);
  }
  await expect(wizard, "the wizard stops showing a code that was used").not.toContainText(code);
  await expect(wizard).toContainText("This code no longer works");

  // One code, one app: a second sign-in with it is refused and pairs nobody.
  const second = await askToSignIn(on.port, "E2E Second App");
  const reused = await decide(on.port, { request: second.request, decision: "approve", code });
  expect(reused.status).toBe(403);
  const clients = (await access(app.page)).clients;
  expect(clients.map((client) => client.kind)).toEqual(["agent"]);
  expect(clients[0]!.scopes).toEqual([READ, OPERATE]);

  // The app gives its own token back, and it stops working.
  const revoked = await send(on.port, "POST", "/oauth/mcp/revoke", { form: { token: signedIn.token } });
  expect(revoked.status).toBe(200);
  expect((await rpcRaw(on.port, signedIn.token, "tools/list")).status).toBe(401);
  expect((await access(app.page)).clients).toEqual([]);

  await wizard.getByRole("button", { name: "Done" }).click();
  await expect(wizard).toHaveCount(0);
  expectNowhere(store, {
    "the pairing code": code,
    "the code without dashes": code.replaceAll("-", ""),
    "the token": signedIn.token,
  });
  await app.quit();
});

test("an app that may operate runs a turn through its tools and follows it by poll and by webhook, and runs nothing of its own", async ({
  launch,
}) => {
  test.setTimeout(120_000);
  const home = newHome();
  const fakeAgent = [process.env.ADE_APP!, "--fake-agent"];
  seedIndex(home, [{ id: "work", title: "Work", cwd: home, updated: 1, command: fakeAgent }]);
  const app = await launch(home, { ADE_FAKE_CHUNKS: "3", ADE_FAKE_RATE: "1000" });
  const on = (await invoke(app.page, "client_access_enable", { enabled: true })) as ClientAccessView;
  const hooks = await receiver();
  const secret = `whsec_${Buffer.alloc(32, 7).toString("base64")}`;

  // The owner makes a code for an app that may operate, and the app signs in with it.
  const made = (await invoke(app.page, "external_mcp_pair", {
    label: "E2E Operator",
    scopes: [READ, OPERATE],
    address: null,
  })) as PairingTicket_Serialize;
  const asked = await askToSignIn(on.port, "E2E Operator");
  const approved = await decide(on.port, { request: asked.request, decision: "approve", code: made.code });
  expect(approved.status, approved.text).toBe(200);
  const { token } = await exchange(on.port, asked.clientId, at(approved.json, "result", "redirect") as string);
  // The index holds revisions of a session as well as layout records. Check every session ID.
  const sessions = () => readIndex(home).filter((record) => record.kind === undefined);
  expect(new Set(sessions().map((record) => record.id))).toEqual(new Set(["work"]));

  // Events: the three kinds, each by poll and by stream, and by webhook only once the owner allows it.
  const kinds = (await rpc(on.port, token, "events/list")).result?.events as { name: string; delivery: string[] }[];
  expect(kinds.map((kind) => kind.name)).toEqual(["thread.run_settled", "thread.needs_input", "thread.input_resolved"]);
  expect(kinds[0]!.delivery).toEqual(["poll", "push"]);
  const poll = async (cursor: unknown) => {
    const polled = await rpc(on.port, token, "events/poll", { name: "thread.run_settled", cursor });
    expect(polled.error, JSON.stringify(polled.error)).toBeUndefined();
    return polled.result as { events: Fields[]; cursor: string };
  };
  const start = await poll(null);
  expect(start.events).toEqual([]);
  const subscribe = () =>
    rpc(on.port, token, "events/subscribe", {
      name: "thread.run_settled",
      delivery: { mode: "webhook", url: `${hooks.origin}/in`, secret },
    });
  const off = await subscribe();
  expect(off.error?.code, "webhook delivery is off until the owner turns it on").toBe(-32026);
  expect(hooks.got, "and nothing was called").toEqual([]);

  // The owner turns delivery on, which asks first, and names the one receiver.
  const section = await openSection(app.page);
  const delivery = section.getByRole("switch", { name: "Send events to webhooks" });
  await expect(delivery).toHaveAttribute("aria-checked", "false");
  await delivery.click();
  const asking = app.page.getByRole("dialog", { name: "Send events to webhooks?" });
  await expect(asking).toContainText("the only connection it opens outwards for an app");
  await expect(asking).toContainText("never what was said");
  await asking.getByRole("button", { name: "Turn on" }).click();
  await expect(delivery).toHaveAttribute("aria-checked", "true");
  const unlisted = await subscribe();
  expect(unlisted.error?.message, "on, with no receiver listed, there is still nowhere to call").toBe(
    "delivery.url is not allowed",
  );
  expect(hooks.got).toEqual([]);
  await section.getByLabel("Receiver", { exact: true }).fill(`${hooks.origin}/any/path`);
  await section.getByRole("button", { name: "Allow receiver" }).click();
  await expect(section.getByRole("alert")).toContainText("with no path");
  expect((await view(app.page)).webhooks.origins).toEqual([]);
  await section.getByLabel("Receiver", { exact: true }).fill(hooks.origin);
  await section.getByRole("button", { name: "Allow receiver" }).click();
  await expect(section.getByRole("list", { name: "Webhook receivers" })).toContainText(hooks.origin);
  expect((await view(app.page)).webhooks.origins, "the origin is kept, not the page").toEqual([hooks.origin]);

  // The receiver proves itself with a signed challenge before it is sent anything.
  const subscribed = await subscribe();
  expect(subscribed.error, JSON.stringify(subscribed.error)).toBeUndefined();
  expect(hooks.got).toHaveLength(1);
  expect(at(JSON.parse(hooks.got[0]!.body), "type")).toBe("verification");
  expect(signed(hooks.got[0]!, secret)).toBe(true);
  expect(signed(hooks.got[0]!, `whsec_${Buffer.alloc(32, 8).toString("base64")}`), "another key does not fit").toBe(
    false,
  );
  await expect(section.getByRole("list", { name: "Webhook subscriptions" })).toContainText("thread.run_settled");

  // Negative: the app starts no program of its choosing, and nothing it names is run.
  const ran = join(home, "ran-by-the-app");
  const shell = await rpc(on.port, token, "tools/call", {
    name: "agent_thread_launch",
    arguments: { title: "Run this", projectId: home, agent: `/bin/sh -c "touch ${ran}"`, message: "go" },
  });
  expect(shell.error !== undefined || shell.result?.isError === true, JSON.stringify(shell)).toBe(true);
  for (const more of [{ command: ["/bin/sh", "-c", `touch ${ran}`] }, { cwd: "/" }, { env: { PATH: "/tmp" } }]) {
    const wider = await tool(on.port, token, "agent_thread_send", { threadId: "work", message: "go", ...more });
    expect([wider.refused, wider.value.code], JSON.stringify(more)).toEqual([true, "invalid_request"]);
  }
  expect(existsSync(ran), "nothing the app named was run").toBe(false);
  const revisions = sessions();
  expect(new Set(revisions.map((record) => record.id)), "and no session was made").toEqual(new Set(["work"]));
  for (const record of revisions) expect(record.command).toEqual(fakeAgent);

  // Its message runs a turn of the session's own agent, and it waits for the turn's end.
  const prompt = "hello from the app";
  const message = { threadId: "work", message: prompt, clientRequestId: "e2e-request-1" };
  const first = await tool(on.port, token, "agent_thread_send", message);
  expect(first.refused, JSON.stringify(first.value)).toBe(false);
  expect(first.value).toMatchObject({ threadId: "work", delivery: "started" });
  await settled(on.port, token, "work", first.value.runId);
  /** How often the thread holds the prompt, as the app reads it. */
  const mentions = async () => {
    const read = await tool(on.port, token, "agent_thread_read", { threadId: "work" });
    expect(read.refused, JSON.stringify(read.value)).toBe(false);
    return JSON.stringify(read.value).split(prompt).length - 1;
  };
  const kept = await mentions();
  expect(kept, "the message is in the thread").toBeGreaterThanOrEqual(1);
  // The same request sent again, as after a lost answer, is the same run and not a second turn.
  const retry = await tool(on.port, token, "agent_thread_send", message);
  expect(retry.value.runId, "the same request again is the same run").toBe(first.value.runId);
  await new Promise((resolve) => setTimeout(resolve, 1500));
  expect(await mentions(), "one request id, one message in the thread").toBe(kept);

  // The app hears that the turn ended: by its next poll, and at its receiver, signed, without what was said.
  await expect
    .poll(async () => (await poll(start.cursor)).events.length, { timeout: 30_000 })
    .toBeGreaterThanOrEqual(1);
  const polled = await poll(start.cursor);
  expect(polled.events[0]).toMatchObject({ name: "thread.run_settled", data: { threadId: "work" } });
  expect(JSON.stringify(polled)).not.toContain(prompt);
  await expect.poll(() => hooks.got.length, { timeout: 30_000, message: "the delivery" }).toBeGreaterThanOrEqual(2);
  const delivered = hooks.got[1]!;
  expect(signed(delivered, secret)).toBe(true);
  expect(JSON.parse(delivered.body)).toMatchObject({ name: "thread.run_settled", data: { threadId: "work" } });
  expect(delivered.body, "an event says that a turn ended, never what was said").not.toContain(prompt);
  expect(JSON.stringify(delivered.headers), "and it carries no token of the app's").not.toContain(token);

  // Turning delivery off asks too, says what ends, and ends it.
  await delivery.click();
  const stopping = app.page.getByRole("dialog", { name: "Stop sending events to webhooks?" });
  await expect(stopping).toContainText("1 subscription ends now.");
  await stopping.getByRole("button", { name: "Turn off" }).click();
  await expect.poll(async () => (await view(app.page)).webhooks).toMatchObject({ enabled: false, subscriptions: [] });
  const sentSoFar = hooks.got.length;
  const later = await tool(on.port, token, "agent_thread_send", { threadId: "work", message: "one more" });
  expect(later.refused, JSON.stringify(later.value)).toBe(false);
  await settled(on.port, token, "work", later.value.runId);
  await new Promise((resolve) => setTimeout(resolve, 1500));
  expect(hooks.got.length, "nothing is sent to a receiver once delivery is off").toBe(sentSoFar);

  await hooks.close();
  await app.quit();
});

async function operator(page: Page, label: string) {
  const on = (await invoke(page, "client_access_enable", { enabled: true })) as ClientAccessView;
  const made = (await invoke(page, "external_mcp_pair", {
    label,
    scopes: [READ, OPERATE],
    address: null,
  })) as PairingTicket_Serialize;
  const asked = await askToSignIn(on.port, label);
  const approved = await decide(on.port, { request: asked.request, decision: "approve", code: made.code });
  expect(approved.status, approved.text).toBe(200);
  const { token } = await exchange(on.port, asked.clientId, at(approved.json, "result", "redirect") as string);
  return { on, token };
}

test("BAR-65: agent default, device edit and reload keep distinct layouts", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [{ id: "work", title: "Work", cwd: home, updated: 1, command: [] }]);
  const { page, quit } = await launch(home);
  try {
    const { on, token } = await operator(page, "E2E Layout");
    const layout = {
      top: ["title:wrap", "time"],
      middle: ["projectIcon", "projectName"],
      bottom: ["agents"],
      hidden: ["environment", "branch", "terminals", "subagents", "pullRequest", "issues"],
    };
    expect((await tool(on.port, token, "t3_theme_set", { sidebarRowLayout: { hidden: ["title"] } })).refused).toBe(
      true,
    );
    const saved = await tool(on.port, token, "t3_theme_set", { sidebarRowLayout: layout });
    expect(saved.value).toMatchObject({ sidebarRowLayout: layout });
    const row = page.locator('[data-session="work"]');
    await expect(row.locator('[data-row-line="top"] .sb-title')).toHaveText("Work");
    await page.keyboard.press("ControlOrMeta+Comma");
    await page
      .getByRole("navigation", { name: "Settings pages" })
      .getByRole("button", { name: "Appearance", exact: true })
      .click();
    const editor = page.getByTestId("sidebar-row-layout");
    await editor.locator("summary").click();
    await editor.getByLabel("Title · Line").selectOption("bottom");
    await expect(editor.locator("fieldset")).toBeEnabled();
    await expect
      .poll(
        async () =>
          ((await invoke(page, "sidebar_views_state")) as { prefs: { sidebarRowLayout: { bottom: string[] } } }).prefs
            .sidebarRowLayout.bottom,
      )
      .toContain("title:wrap");
    await page.keyboard.press("Escape");
    await page.reload();
    await expect(row.locator('[data-row-line="bottom"] .sb-title')).toHaveText("Work");
    expect((await tool(on.port, token, "t3_theme_read")).value.sidebarRowLayout).toEqual(layout);
  } finally {
    await quit();
  }
});

test("CFG-18: an outside agent publishes a theme, sets it and undoes it; reserved ids and a reader are refused", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [{ id: "work", title: "Work", cwd: home, updated: 1, command: [] }]);
  const { page, quit } = await launch(home);
  try {
    const { on, token } = await operator(page, "E2E Themes");
    const night = { name: "Night", appearance: "dark", canvas: "#101418", accent: "#7aa2f7" };
    const root = () =>
      page.evaluate(() => {
        const { documentElement } = document;
        return [
          documentElement.getAttribute("data-theme"),
          getComputedStyle(documentElement).getPropertyValue("--background").trim(),
        ];
      });
    const first = (await tool(on.port, token, "t3_theme_read")).value;
    expect(first).toMatchObject({ current: "", published: [], builtIn: ["agent", "grove", "ocean", "ember", "iris"] });
    expect(first.themesDir).toBe(join(home, ".agents", "app", "themes"));
    expect(String(first.guide)).toContain("--theme-background-image");

    for (const themeId of ["system", "light", "dark", "agent", "grove", "ocean", "ember", "iris", "Night"]) {
      const { refused, value } = await tool(on.port, token, "t3_theme_set", { themeId, theme: night });
      expect(refused, themeId).toBe(true);
      expect(JSON.stringify(value), themeId).toContain("not a valid theme id");
    }
    for (const wrong of [{}, { theme: night }, { themeId: "missing" }, { appearance: "dim" }]) {
      expect((await tool(on.port, token, "t3_theme_set", wrong)).refused, JSON.stringify(wrong)).toBe(true);
    }
    expect((await tool(on.port, token, "t3_theme_read")).value).toMatchObject({ current: "", published: [] });

    const set = await tool(on.port, token, "t3_theme_set", { themeId: "night", theme: night });
    expect(set).toMatchObject({ refused: false, value: { themeId: "night", published: true } });
    await expect.poll(root).toEqual(["dark", "#101418"]);
    expect((await tool(on.port, token, "t3_theme_read", { themeId: "night" })).value).toMatchObject({
      current: "night",
      published: [{ id: "night", name: "Night", hasCss: false, hasBackground: false }],
      theme: night,
    });
    // The same id again updates it, and the stock theme with a mode is the way back.
    await tool(on.port, token, "t3_theme_set", { themeId: "night", theme: { ...night, canvas: "#181014" } });
    await expect.poll(root).toEqual(["dark", "#181014"]);
    await tool(on.port, token, "t3_theme_set", { themeId: "agent", appearance: "light" });
    await expect.poll(async () => (await root())[0]).toBe("light");
    expect((await root())[1]).not.toBe("#181014");

    const reader = (await invoke(page, "external_mcp_pair", {
      label: "Reader",
      scopes: [READ],
      address: null,
    })) as PairingTicket_Serialize;
    const asked = await askToSignIn(on.port, "Reader", READ);
    const approved = await decide(on.port, { request: asked.request, decision: "approve", code: reader.code });
    const signed = await exchange(on.port, asked.clientId, at(approved.json, "result", "redirect") as string);
    expect((await tool(on.port, signed.token, "t3_theme_read")).refused).toBe(false);
    const denied = await tool(on.port, signed.token, "t3_theme_set", { themeId: "night" });
    expect(denied).toMatchObject({ refused: true, value: { code: "capability_denied" } });
    expect((await tool(on.port, token, "t3_theme_read")).value.current).toBe("agent");
  } finally {
    await quit();
  }
});

test("OPS-12: feedback stays local until reviewed, with optional scrubbed conversation", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [{ id: "work", title: "Work", cwd: home, updated: 1, command: [] }]);
  const fakeKey = "sk-fake-0123456789abcdefghijklmnopqrstuv";
  seedSession(home, "work", [
    { seq: 1, at: 1000, event: { type: "user", text: "Orchard request " + fakeKey, attachments: [] } },
    { seq: 2, at: 1001, event: { type: "turn_start" } },
    { seq: 3, at: 1002, event: { type: "turn_end", stop_reason: "end_turn", tokens: null } },
  ]);
  const { page, quit } = await launch(home, QUIET);
  try {
    await page.locator('[data-session="work"]').first().click();
    const { on, token } = await operator(page, "E2E Feedback");
    const report = {
      threadId: "work",
      kind: "bug",
      subject: "general",
      expected: "Orchard response",
      actual: "No answer " + fakeKey,
      turns: 1,
    };
    const path = join(home, ".agents", "app", "feedback", "reports.json");
    expect((await tool(on.port, token, "agent_feedback", report)).refused).toBe(true);
    const result = await tool(on.port, token, "agent_feedback", { ...report, userRequested: true });
    expect(result.value).toMatchObject({ status: "awaiting_approval" });
    const card = page.locator("[data-feedback-request]");
    await expect(card).toContainText("Orchard response");
    await expect(card).not.toContainText(fakeKey);
    await expect(card).not.toContainText("Orchard request");
    await card.getByRole("switch", { name: "Include the conversation" }).click();
    await expect(card).toContainText("Orchard request");
    await expect(card).not.toContainText(fakeKey);
    expect(existsSync(path)).toBe(false);
    await invoke(page, "feedback_set_mode", { mode: "auto" });
    const automatic = await tool(on.port, token, "agent_feedback", { ...report, expected: "Automatic example" });
    expect(automatic.value).toMatchObject({ status: "saved" });
    const beforeApproval = readFileSync(path, "utf8");
    expect(beforeApproval).toContain("Automatic example");
    expect(beforeApproval).not.toContain("Orchard request");
    expect(beforeApproval).not.toContain("Orchard response");
    expect(beforeApproval).not.toContain(fakeKey);
    await card.getByRole("button", { name: "Save", exact: true }).click();
    await expect(card).toHaveAttribute("data-status", "saved");
    const stored = readFileSync(path, "utf8");
    expect(stored).toContain("Orchard request");
    expect(stored).not.toContain(fakeKey);
    await card.locator(":scope > summary").click();
    await expect(card.getByRole("button", { name: "Open issue tracker" })).toBeVisible();
    await invoke(page, "feedback_set_mode", { mode: "off" });
    expect((await tool(on.port, token, "agent_feedback", { ...report, userRequested: true })).refused).toBe(true);
    expect(readFileSync(path, "utf8")).toBe(stored);
    await invoke(page, "feedback_set_mode", { mode: "on-request" });
  } finally {
    await quit();
  }
  const list = spawnSync(process.env.ADE_APP!, ["feedback", "list", "--json"], {
    env: { ...process.env, ...QUIET, HOME: home, USERPROFILE: home, CFFIXED_USER_HOME: home },
    encoding: "utf8",
    timeout: 60000,
  });
  expect(list.status, list.stderr).toBe(0);
  expect(JSON.parse(list.stdout)).toHaveLength(2);
  expect(list.stdout).not.toContain(fakeKey);
});
