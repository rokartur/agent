// Use Agent in another app (MCP) end to end (plans/ade-t3-evidence/external-mcp.md; EXT-01, EXT-02, EXT-03, EXT-05,
// EXT-06), on a home the test owns. The app is the built one and its listener is client access's real one, on
// 127.0.0.1 and a port the system picks. The "app" that connects is this test: plain HTTP from Node to that port, as
// a client that is no browser sends it. Its redirect address is one nothing listens on and nothing ever opens, the
// webhook receiver is a server of this test on 127.0.0.1, sessions are seeded records, and the only agent that runs
// is the app's own stand-in (`--fake-agent`). Nothing outside the test's home is read or written, and nothing is
// sent beyond this computer.
import { QUIET } from "./diagnostics-env";
import { execFileSync, spawnSync } from "node:child_process";
import { createHash, createHmac } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { createServer, request as httpRequest, type IncomingHttpHeaders, type Server } from "node:http";
import { connect, type AddressInfo } from "node:net";
import { delimiter, join } from "node:path";
import type { Page } from "@playwright/test";
import type { ClientAccessView, PairingTicket_Serialize } from "../src/client-access-bindings";
import type { Access, ExternalMcpView } from "../src/external-mcp-bindings";
import { expect, invoke, newHome, readIndex, seedIndex, seedSession, test } from "./app";
import { test as served } from "./serve-fixture";
import { expectPrivate } from "./private-file";
import { standIn } from "./stand-in";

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
  await expect(dialog).toContainText("Read and act on threads · you decide below");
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
  expectPrivate(join(store, "external-mcp.json"));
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
  await wizard.getByRole("radio", { name: /^Auto-accept edits/ }).click();
  await next.click();
  await expect(wizard).toContainText(`${on.local}/mcp`);
  await expect(wizard).toContainText("Add a remote MCP server with OAuth.");
  await expect(wizard).toContainText("Apps that require their own client ID cannot connect.");
  await expect(wizard).toContainText("Code to approve Auto-accept edits");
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
    level: "read-only",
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
  // Negative: an outside app is given one of the five levels, and nothing else, whoever asks.
  for (const wide of [{ level: "bypass" }, { level: "" }, { scopes: [READ, "filesystem:read"] }]) {
    await expect(invoke(app.page, "external_mcp_pair", { label: "E2E wide", address: null, ...wide })).rejects.toThrow(
      /level/,
    );
  }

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
  expect(clients[0]).toMatchObject({ scopes: [READ, OPERATE], level: "accept-edits" });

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
    // The stand-in agent reports no permission mode, so only full access may message it.
    level: "full-access",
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

async function operator(page: Page, label: string, level: Access = "full-access") {
  const on = (await invoke(page, "client_access_enable", { enabled: true })) as ClientAccessView;
  const made = (await invoke(page, "external_mcp_pair", {
    label,
    level,
    address: null,
  })) as PairingTicket_Serialize;
  const asked = await askToSignIn(on.port, label);
  const approved = await decide(on.port, { request: asked.request, decision: "approve", code: made.code });
  expect(approved.status, approved.text).toBe(200);
  const { token } = await exchange(on.port, asked.clientId, at(approved.json, "result", "redirect") as string);
  return { on, token };
}

/** A home whose installed `agent` is the app's own stand-in, so an outside app may start threads with it by name. */
function homeWithAgent() {
  const home = newHome();
  const fake = ["agent", "acp"];
  mkdirSync(join(home, "bin"));
  standIn(join(home, "bin"), "agent", [process.env.ADE_APP!, "--fake-agent"]);
  const system =
    process.platform === "win32"
      ? [join(process.env.SystemRoot!, "System32"), join(process.env.ProgramFiles!, "Git", "cmd")]
      : ["/usr/bin", "/bin", "/usr/sbin", "/sbin"];
  const env = {
    PATH: [join(home, "bin"), ...system].join(delimiter),
    ADE_FAKE_CHUNKS: "3",
  };
  return { home, fake, env };
}

/** The permission mode a thread runs in, as its agent last said it, through a tool that only reads. */
async function modeOf(port: number, token: string, threadId: string) {
  const read = await tool(port, token, "agent_thread_configure", { threadId });
  expect(read.refused, JSON.stringify(read.value)).toBe(false);
  return (read.value.options as Fields[]).find((option) => option.category === "mode")?.current;
}

test("EXT-02: each of the five levels is a limit on what an app starts and on what it may message", async ({
  launch,
}) => {
  test.setTimeout(240_000);
  const { home, fake, env } = homeWithAgent();
  seedIndex(home, [{ id: "owners", title: "The owner's thread", cwd: home, updated: 1, command: fake }]);
  // The agent starts in its loosest mode, so a level that is only shown and not enforced lets it stay there.
  const modes = "bypassPermissions,auto,acceptEdits,default,plan";
  const app = await launch(home, { ...env, ADE_FAKE_MODES: modes }, { inheritEnv: false });
  const on = (await invoke(app.page, "client_access_enable", { enabled: true })) as ClientAccessView;
  const section = await openSection(app.page);
  // The owner's own thread runs in the loosest mode.
  await invoke(app.page, "warm_session", { id: "owners" });

  const expected = [
    { title: "Read only", level: "read-only", limit: undefined, mode: undefined },
    { title: "Supervised", level: "ask", limit: "ask", mode: "default" },
    { title: "Auto-accept edits", level: "accept-edits", limit: "accept-edits", mode: "acceptEdits" },
    { title: "Auto", level: "auto", limit: "auto", mode: "auto" },
    { title: "Full access", level: "full-access", limit: "", mode: "bypassPermissions" },
  ];
  const signedIn: Paired[] = [];
  for (const [index, { title, level, limit, mode }] of expected.entries()) {
    // The owner answers in Agent's window, where the five levels are the choice.
    const asked = await askToSignIn(on.port, `E2E ${title}`);
    await section.getByRole("button", { name: `Review E2E ${title}`, exact: true }).click();
    const dialog = app.page.getByRole("dialog", { name: "Agent sign-in" });
    await expect(dialog.getByRole("radio")).toHaveText(expected.map((option) => new RegExp(`^${option.title}`)));
    await dialog.getByRole("radio").nth(index).click();
    await dialog.getByRole("button", { name: `Approve ${title}`, exact: true }).click();
    await dialog.getByRole("button", { name: "Done" }).click();
    const continued = await decide(on.port, { request: asked.request, decision: "continue" });
    const { token } = await exchange(on.port, asked.clientId, at(continued.json, "result", "redirect") as string);
    const client = (await access(app.page)).clients.find((paired) => paired.label === `E2E ${title}`);
    expect(client?.level).toBe(level);
    // Thirty days from the sign-in, to the minute.
    expect(Math.abs(client!.expires - client!.created - 30 * 24 * 60 * 60 * 1000)).toBeLessThan(60_000);
    expect((await tool(on.port, token, "agent_environment_read")).value.access).toBe(level);

    const start = {
      title: `From ${title}`,
      scratch: true,
      agent: "agent",
      message: "go",
      clientRequestId: `e2e-${level}`,
    };
    const launched = await tool(on.port, token, "agent_thread_launch", start);
    if (limit === undefined) {
      expect([launched.refused, launched.value.code]).toEqual([true, "capability_denied"]);
      signedIn.push({ token, thread: "", title, id: client!.id });
      continue;
    }
    expect(launched.refused, JSON.stringify(launched.value)).toBe(false);
    const thread = launched.value.threadId as string;
    await settled(on.port, token, thread, launched.value.runId);
    expect(await modeOf(on.port, token, thread), `${title}: the mode its thread ran in`).toBe(mode);
    const saved = readIndex(home).findLast((record) => record.id === thread) as Fields;
    expect(saved.max_mode ?? "", `${title}: the limit is the thread's own`).toBe(limit);
    signedIn.push({ token, thread, title, id: client!.id });
  }
  const [reader, supervised, , , full] = signedIn as [Paired, Paired, Paired, Paired, Paired];

  // The owner cannot loosen a limited thread past its limit either: the limit is the thread's, not the app's.
  const modePicker = {
    id: "mode",
    name: "Permission mode",
    category: "mode",
    current: "default",
    choices: modes.split(",").map((value) => ({ value, name: value })),
  };
  await expect(
    invoke(app.page, "set_option", {
      id: supervised.thread,
      option: modePicker,
      value: "bypassPermissions",
      confirmed: true,
    }),
  ).rejects.toThrow();

  // Below full access an app acts only on threads within its level, whoever started them, and sends no command.
  const refusedBy = async (by: Paired, name: string, args: Fields) => {
    const answer = await tool(on.port, by.token, name, args);
    return [answer.refused, String(answer.value.message)] as const;
  };
  for (const [name, args] of [
    ["agent_thread_send", { threadId: "owners", message: "hi" }],
    ["agent_thread_update", { threadId: "owners", action: "rename", title: "Taken" }],
    ["agent_thread_organize", { threadId: "owners", action: "archive" }],
    ["agent_thread_send", { threadId: full.thread, message: "hi" }],
  ] as [string, Fields][]) {
    const [refused, message] = await refusedBy(supervised, name, args);
    expect(refused, name).toBe(true);
    expect(message).toContain("runs in bypassPermissions, above Supervised");
  }
  const command = await refusedBy(supervised, "agent_thread_send", { threadId: supervised.thread, message: "!ls" });
  expect(command[0]).toBe(true);
  expect(command[1]).toContain("not a command");
  const readable = await tool(on.port, supervised.token, "agent_thread_read", { threadId: "owners" });
  expect(readable.refused, "reading is not acting").toBe(false);
  // An app with a looser level messages the supervised thread, and the thread stays supervised.
  const looser = await tool(on.port, full.token, "agent_thread_send", { threadId: supervised.thread, message: "more" });
  expect(looser.refused, JSON.stringify(looser.value)).toBe(false);
  await settled(on.port, full.token, supervised.thread, looser.value.runId);
  expect(await modeOf(on.port, reader.token, supervised.thread)).toBe("default");
  const owners = await tool(on.port, full.token, "agent_thread_send", { threadId: "owners", message: "hi" });
  expect(owners.refused, JSON.stringify(owners.value)).toBe(false);
  await settled(on.port, full.token, "owners", owners.value.runId);

  // The list of paired clients names the level, and a revoked app loses its access with its next call.
  const paired = app.page.getByRole("region", { name: "Settings" });
  await expect(paired).toContainText("Signs in again in 29 days, used or not (30 days after it signed in).");
  await invoke(app.page, "client_access_revoke", { id: supervised.id });
  const gone = await rpcRaw(on.port, supervised.token, "tools/call", {
    name: "agent_thread_send",
    arguments: { threadId: supervised.thread, message: "after the revoke" },
  });
  expect([gone.status, at(gone.json, "error", "code")]).toEqual([401, "revoked"]);
  const kept = await tool(on.port, reader.token, "agent_thread_read", { threadId: supervised.thread });
  expect(JSON.stringify(kept.value)).not.toContain("after the revoke");
  await app.quit();

  // The levels are kept over a restart.
  const again = await launch(home, { ...env, ADE_FAKE_MODES: modes }, { inheritEnv: false });
  const levels = (await access(again.page)).clients.map((client) => client.level).sort();
  expect(levels).toEqual(["accept-edits", "auto", "full-access", "read-only"]);
  await again.quit();
});

/** A repository with one commit on `main`, made with none of the user's Git configuration. */
function repository(path: string) {
  mkdirSync(path, { recursive: true });
  const git = (...args: string[]) =>
    execFileSync("git", args, {
      cwd: path,
      env: { ...process.env, HOME: path, GIT_CONFIG_NOSYSTEM: "1", GIT_CONFIG_GLOBAL: join(path, "no-config") },
      stdio: "pipe",
    });
  git("init", "--quiet", "--initial-branch=main");
  writeFileSync(join(path, "README.md"), "# Fixture\n");
  git("add", "README.md");
  const who = ["-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid", "-c", "commit.gpgsign=false"];
  git(...who, "commit", "--quiet", "--message", "Fixture");
}

/** The sessions the store holds, each once, whatever revisions of them it wrote. */
const sessionIds = (home: string) =>
  new Set(
    readIndex(home)
      .filter((record) => record.kind === undefined)
      .map((record) => record.id as string),
  );

/** How many messages `threadId` was given, by its text. */
async function messagesOf(port: number, token: string, threadId: string) {
  const read = await tool(port, token, "agent_thread_read", { threadId, limit: 100 });
  expect(read.refused, JSON.stringify(read.value)).toBe(false);
  const items = read.value.items as { type: string; text: string }[];
  return items
    .filter((item) => item.type === "user")
    .map((item) => item.text)
    .reverse();
}

served("EXT-02: the default agent works within an app's level, whatever its own settings allow", async ({ shared }) => {
  served.setTimeout(120_000);
  const { home, model } = shared;
  // The owner lets the CLI do anything without asking, which an app at Supervised must not inherit.
  const settings = join(home, ".agents", "settings.json");
  writeFileSync(
    settings,
    JSON.stringify({ ...JSON.parse(readFileSync(settings, "utf8")), permission_mode: "full access" }),
  );
  const app = await shared.open();
  const { page } = app;
  const { on, token } = await operator(page, "E2E Supervised", "ask");
  const receipt = join(home, "receipt.txt");
  const writes = (id: string) => ({
    tool: { id, name: "Bash", input: { command: `echo ${id} >> "${receipt}"` } },
  });
  model.replies.push(writes("supervised"), { text: "Written after the owner agreed." });
  const started = await tool(on.port, token, "agent_thread_launch", {
    title: "Write it",
    scratch: true,
    message: "Write the receipt.",
  });
  expect(started.refused, JSON.stringify(started.value)).toBe(false);
  const threadId = started.value.threadId as string;
  expect((readIndex(home).findLast((record) => record.id === threadId) as Fields).max_mode).toBe("ask");
  await page.locator(`[data-session="${threadId}"]`).first().click();
  const allow = page.getByTestId("chat").getByRole("button", { name: "Allow once" });
  await expect(allow, "the command waits for the owner").toBeVisible({ timeout: 30_000 });
  expect(existsSync(receipt)).toBe(false);
  const asking = await tool(on.port, token, "agent_thread_wait", { threadId, timeoutMs: 1000 });
  expect(asking.value.status).toBe("needs_input");
  await allow.click();
  await settled(on.port, token, threadId, started.value.runId);
  expect(readFileSync(receipt, "utf8").trim()).toBe("supervised");
  expect(await modeOf(on.port, token, threadId)).toBe("ask");
  // The same thread takes the app's next message, still within its level.
  model.replies.push({ text: "Still supervised." });
  const next = await tool(on.port, token, "agent_thread_send", { threadId, message: "And now?" });
  expect(next.refused, JSON.stringify(next.value)).toBe(false);
  await settled(on.port, token, threadId, next.value.runId);
  expect(JSON.stringify((await tool(on.port, token, "agent_thread_read", { threadId })).value)).toContain(
    "Still supervised.",
  );
  await app.quit();
});

test("EXT-06: a launch sent again with its clientRequestId starts no second thread, also after a restart", async ({
  launch,
}) => {
  test.setTimeout(120_000);
  const { home, env } = homeWithAgent();
  const app = await launch(home, env, { inheritEnv: false });
  const { on, token } = await operator(app.page, "E2E Launcher");
  const other = await operator(app.page, "E2E Other launcher");
  const before = sessionIds(home).size;
  const start = { title: "Asked once", scratch: true, agent: "agent", message: "go", clientRequestId: "launch-1" };
  // Twice at the same time, as after a timeout, and once more when the turn is over.
  const [first, second] = await Promise.all([1, 2].map(() => tool(on.port, token, "agent_thread_launch", start)));
  expect(first!.refused, JSON.stringify(first!.value)).toBe(false);
  expect(second!.refused, JSON.stringify(second!.value)).toBe(false);
  const { threadId, runId } = first!.value as { threadId: string; runId: string };
  expect(second!.value).toMatchObject({ threadId, runId });
  await settled(on.port, token, threadId, runId);
  await tool(on.port, token, "agent_thread_update", { threadId, action: "rename", title: "Renamed since" });
  expect((await tool(on.port, token, "agent_thread_launch", start)).value).toMatchObject({
    threadId,
    runId,
    status: "idle",
  });
  expect(sessionIds(home).size, "one session on disk").toBe(before + 1);
  expect(await messagesOf(on.port, token, threadId), "with its message once").toEqual(["go"]);

  // Another id is another thread, and an id is its app's own: the other app's launch-1 is not this one's.
  const more = await tool(on.port, token, "agent_thread_launch", { ...start, clientRequestId: "launch-2" });
  const others = await tool(on.port, other.token, "agent_thread_launch", start);
  expect(new Set([threadId, more.value.threadId, others.value.threadId]).size).toBe(3);
  await settled(on.port, token, more.value.threadId as string, more.value.runId);
  await settled(on.port, token, others.value.threadId as string, others.value.runId);
  expect(sessionIds(home).size).toBe(before + 3);
  await app.quit();

  const again = await launch(home, env, { inheritEnv: false });
  await expect.poll(async () => (await access(again.page)).running).toBe(true);
  const { port } = await access(again.page);
  const repeated = await tool(port, token, "agent_thread_launch", start);
  expect(repeated.value, JSON.stringify(repeated.value)).toMatchObject({ threadId, status: "idle" });
  expect(sessionIds(home).size, "and none after a restart").toBe(before + 3);
  expect(await messagesOf(port, token, threadId)).toEqual(["go"]);
  const listed = await tool(port, token, "agent_thread_list", { titleContains: "Renamed since" });
  expect(listed.value, "the retry did not take the new title back").toMatchObject({ total: 1 });
  await again.quit();
});

test("EXT-06: projects, worktrees, defaults, attachments and forks are the app's to change only at its level", async ({
  launch,
}) => {
  test.setTimeout(180_000);
  const { home, env } = homeWithAgent();
  repository(join(home, "repo"));
  repository(join(home, "remote"));
  mkdirSync(join(home, "plain"));
  const git = { GIT_CONFIG_NOSYSTEM: "1", GIT_CONFIG_GLOBAL: join(home, "no-gitconfig"), GIT_ALLOW_PROTOCOL: "file" };
  const app = await launch(home, { ...env, ...git }, { inheritEnv: false });
  const { on, token } = await operator(app.page, "E2E Full");
  const reader = (await operator(app.page, "E2E Reader", "read-only")).token;
  const auto = (await operator(app.page, "E2E Auto", "auto")).token;
  const full = async (name: string, args: Fields = {}) => {
    const answer = await tool(on.port, token, name, args);
    expect(answer.refused, `${name}: ${JSON.stringify(answer.value)}`).toBe(false);
    return answer.value;
  };
  const projectsNow = async () => (await full("agent_project_list")).projects as { projectId: string; title: string }[];

  // The tools of projects are Full access's: a lower level neither sees them nor calls them.
  const mine = ["agent_project_create", "agent_project_update", "agent_project_delete", "agent_project_clone"];
  const changes: [string, Fields][] = [
    ["agent_project_create", { workspaceRoot: join(home, "plain") }],
    ["agent_environment_preferences_update", { defaultThreadEnvMode: "worktree" }],
  ];
  for (const [name, args] of changes) {
    for (const lower of [reader, auto]) {
      const refused = await tool(on.port, lower, name, args);
      expect([refused.refused, refused.value.code], name).toEqual([true, "capability_denied"]);
    }
  }
  expect((await toolNames(on.port, auto)).filter((name) => mine.includes(name))).toEqual([]);
  expect((await toolNames(on.port, token)).filter((name) => mine.includes(name)).sort()).toEqual([...mine].sort());
  expect(await projectsNow()).toEqual([]);

  // A folder that is there, one that is not, and one made from a title.
  const repo = await full("agent_project_create", { workspaceRoot: join(home, "repo"), title: "Demo" });
  expect(repo).toMatchObject({ projectId: join(home, "repo"), created: false });
  const missing = await tool(on.port, token, "agent_project_create", { workspaceRoot: join(home, "new", "one") });
  expect(missing.refused).toBe(true);
  expect(existsSync(join(home, "new"))).toBe(false);
  const made = await full("agent_project_create", {
    workspaceRoot: join(home, "new", "one"),
    createWorkspaceRootIfMissing: true,
  });
  expect(made).toMatchObject({ projectId: join(home, "new", "one"), created: true });
  expect(existsSync(join(home, "new", "one"))).toBe(true);
  await full("agent_project_update", { projectId: repo.projectId, title: "Demo renamed" });
  expect(await projectsNow()).toContainEqual(
    expect.objectContaining({ projectId: repo.projectId, title: "Demo renamed" }),
  );

  // A clone answers at once, and the project says how far it is.
  const clone = await full("agent_project_clone", {
    remoteUrl: join(home, "remote"),
    destination: join(home, "cloned"),
  });
  await expect
    .poll(
      async () =>
        ((await full("agent_project_read", { projectId: clone.projectId })).clone as Fields)?.status ?? "ready",
      {
        timeout: 30_000,
      },
    )
    .toBe("done");
  await expect.poll(() => existsSync(join(home, "cloned", "README.md")), { timeout: 30_000 }).toBe(true);

  // Agent's defaults: read with the environment, changed one at a time.
  const defaults = { defaultThreadEnvMode: "local", newWorktreesStartFromOrigin: false };
  expect((await full("agent_environment_read")).preferences).toMatchObject(defaults);
  await full("agent_environment_preferences_update", { newWorktreesStartFromOrigin: true });
  await full("agent_environment_preferences_update", { sourceControlWritingStyle: "conventional_commits" });
  expect((await full("agent_environment_read")).preferences).toMatchObject({
    ...defaults,
    newWorktreesStartFromOrigin: true,
    sourceControlWritingStyle: "conventional_commits",
  });
  await full("agent_environment_preferences_update", { newWorktreesStartFromOrigin: false });

  // A thread in a new worktree, which the list then names; one more thread goes into the same worktree.
  const listed = await full("agent_worktree_list", { projectId: repo.projectId });
  expect(listed).toMatchObject({ repository: join(home, "repo"), defaultBaseRef: "main" });
  const tree = await full("agent_thread_launch", {
    title: "In a worktree",
    agent: "agent",
    projectId: repo.projectId,
    message: "go",
    workspaceStrategy: { type: "create_worktree", baseRef: "main" },
  });
  await settled(on.port, token, tree.threadId as string, tree.runId);
  const where = (id: unknown) => (readIndex(home).findLast((record) => record.id === id) as Fields).cwd as string;
  const folder = where(tree.threadId);
  expect(folder).not.toBe(repo.projectId);
  expect(existsSync(join(folder, "README.md"))).toBe(true);
  const trees = (await full("agent_worktree_list", { projectId: repo.projectId })).worktrees as Fields[];
  // In use means that a turn works in it now, and this one has ended.
  expect(trees).toContainEqual(expect.objectContaining({ path: folder, madeByAgent: true, inUse: false }));
  const beside = await full("agent_thread_launch", {
    title: "Beside it",
    agent: "agent",
    projectId: repo.projectId,
    workspaceStrategy: { type: "existing_worktree", worktreePath: folder },
  });
  expect(where(beside.threadId)).toBe(folder);
  const outsideIt = await tool(on.port, token, "agent_thread_launch", {
    title: "Elsewhere",
    agent: "agent",
    projectId: repo.projectId,
    workspaceStrategy: { type: "existing_worktree", worktreePath: home },
  });
  expect(outsideIt.refused, "a folder that is no worktree of the project is refused").toBe(true);

  // An upload that is not sent is taken back, by the app that sent it.
  const upload = await full("agent_attachment_prepare_upload", { threadId: tree.threadId, name: "note.txt" });
  const address = new URL(upload.uploadUrl as string);
  const uploaded = await fetch(`http://${LOCAL}:${on.port}${address.pathname}`, {
    method: "POST",
    headers: { ...(upload.headers as Record<string, string>), Authorization: `Bearer ${token}` },
    body: "a note",
  });
  expect(uploaded.status).toBe(200);
  const attachment = at(await uploaded.json(), "result") as string;
  expect(readFileSync(attachment, "utf8")).toBe("a note");
  const foreign = await tool(on.port, auto, "agent_attachment_discard", { attachment });
  expect(foreign.refused, "another app's upload is not there").toBe(true);
  await full("agent_attachment_discard", { attachment });
  expect(existsSync(attachment)).toBe(false);

  // A fork is a thread of its own that says where it is from.
  const fork = await full("agent_thread_transfer", { threadId: tree.threadId, action: "fork", title: "Another try" });
  expect(fork.targetThreadId).not.toBe(tree.threadId);
  const related = await full("agent_thread_transfer", { threadId: tree.threadId, action: "status" });
  expect(related.transfers).toContainEqual(
    expect.objectContaining({ sourceThreadId: tree.threadId, targetThreadId: fork.targetThreadId }),
  );

  // A turn that hangs is ended by the app that names it.
  const hung = await full("agent_thread_send", { threadId: tree.threadId, message: "hold" });
  expect(hung.delivery).toBe("started");
  await expect
    .poll(async () => (await tool(on.port, token, "agent_thread_force_stop", { threadId: tree.threadId })).value.runId)
    .toBeTruthy();
  const running = await full("agent_thread_force_stop", { threadId: tree.threadId });
  expect(running.status).toBe("running");
  await full("agent_thread_force_stop", { threadId: tree.threadId, runId: running.runId });
  await settled(on.port, token, tree.threadId as string, undefined);

  // A project with threads goes only when the app says so, and takes neither its folder nor its threads along.
  const keepIt = await tool(on.port, token, "agent_project_delete", { projectId: repo.projectId });
  expect(keepIt.refused).toBe(true);
  expect(String(keepIt.value.message)).toContain("force");
  await full("agent_project_delete", { projectId: repo.projectId, force: true });
  await full("agent_project_delete", { projectId: made.projectId });
  expect(existsSync(join(home, "repo", "README.md"))).toBe(true);
  const kept = await full("agent_thread_read", { threadId: tree.threadId });
  expect(JSON.stringify(kept)).toContain("go");
  const closed = await tool(on.port, token, "agent_thread_launch", {
    title: "Too late",
    agent: "agent",
    projectId: repo.projectId,
  });
  expect(closed.refused, "no new thread starts in a removed project").toBe(true);
  await app.quit();
});

test("EXT-06: messages an app queued wait above the composer, stop with the turn, and go on one at a time", async ({
  launch,
}) => {
  test.setTimeout(120_000);
  const { home, fake, env } = homeWithAgent();
  seedIndex(home, [{ id: "work", title: "Work", cwd: home, updated: 1, command: fake }]);
  const app = await launch(home, env, { inheritEnv: false });
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "work");
  const { on, token } = await operator(app.page, "E2E Queue");
  const reader = (await operator(app.page, "E2E Queue reader", "read-only")).token;
  const say = async (message: string, mode = "queue") => {
    const sent = await tool(on.port, token, "agent_thread_send", { threadId: "work", message, mode });
    expect(sent.refused, JSON.stringify(sent.value)).toBe(false);
    return sent.value;
  };
  const queue = (args: Fields, by = token) => tool(on.port, by, "agent_queue", { threadId: "work", ...args });
  const texts = async () => ((await queue({ action: "list" })).value.items as Fields[]).map((item) => item.text);

  expect((await say("hold")).delivery, "an idle thread takes it at once").toBe("started");
  const one = await say("one");
  const two = await say("two");
  const three = await say("three");
  expect([one.delivery, two.delivery, three.delivery]).toEqual(["queued", "queued", "queued"]);
  const waiting = app.page.getByRole("list", { name: "Messages waiting from outside" }).getByRole("listitem");
  await expect(waiting).toHaveCount(3);
  await expect(waiting.first()).toContainText("one");
  await expect(waiting.first()).toContainText("From E2E Queue");

  // The app reorders and edits what waits; one that only reads sees it and changes nothing.
  await queue({ action: "reorder", queuedRunId: two.runId, beforeRunId: one.runId });
  await queue({ action: "edit", queuedRunId: one.runId, text: "one, edited" });
  expect(await texts()).toEqual(["two", "one, edited", "three"]);
  expect((await queue({ action: "list" }, reader)).refused).toBe(false);
  expect((await queue({ action: "cancel", queuedRunId: two.runId }, reader)).value.code).toBe("capability_denied");
  await expect(waiting.first()).toContainText("two");
  // The person takes one out.
  await waiting
    .filter({ hasText: "three" })
    .getByRole("button", { name: /^Remove the message/ })
    .click();
  await expect(waiting).toHaveCount(2);
  expect(await texts()).toEqual(["two", "one, edited"]);
  expect((await queue({ action: "read", queuedRunId: three.runId })).value.code).toBe("conflict");

  // Stopping the turn holds the rest: nothing goes to the agent behind the person's back.
  await tool(on.port, token, "agent_thread_interrupt", { threadId: "work" });
  await expect(app.page.getByRole("region", { name: /waiting from outside$/ })).toContainText("Paused");
  await new Promise((resolve) => setTimeout(resolve, 1500));
  expect(await messagesOf(on.port, token, "work")).toEqual(["hold"]);
  // The person sends the first on, and the next follows by itself when that turn ends.
  await waiting
    .first()
    .getByRole("button", { name: /^Send the message/ })
    .click();
  await expect
    .poll(() => messagesOf(on.port, token, "work"), { timeout: 30_000 })
    .toEqual(["hold", "two", "one, edited"]);
  await expect(waiting).toHaveCount(0);
  await settled(on.port, token, "work", one.runId);
  await app.quit();
});

served("EXT-06: an app answers a question, sends a file and finds the thread again by its text", async ({ shared }) => {
  served.setTimeout(120_000);
  const { model } = shared;
  const app = await shared.open();
  const { on, token } = await operator(app.page, "E2E Requests", "ask");
  const reader = (await operator(app.page, "E2E Requests reader", "read-only")).token;
  const call = async (name: string, args: Fields) => {
    const answer = await tool(on.port, token, name, args);
    expect(answer.refused, `${name}: ${JSON.stringify(answer.value)}`).toBe(false);
    return answer.value;
  };
  const colours = [
    { label: "Red", description: "warm" },
    { label: "Blue", description: "cold" },
  ];
  model.replies.push(
    {
      tool: {
        id: "colour",
        name: "AskUserQuestion",
        input: { questions: [{ question: "Which colour?", header: "Colour", options: colours }] },
      },
    },
    { text: "Blue it is, for the orchard." },
  );
  const started = await call("agent_thread_launch", { title: "Pick one", scratch: true, message: "Pick a colour" });
  const threadId = started.threadId as string;
  await expect
    .poll(async () => (await call("agent_thread_wait", { threadId, timeoutMs: 1000 })).status, { timeout: 30_000 })
    .toBe("needs_input");
  const [requestId] = (await call("agent_pending_request", { threadId, action: "list" })).requestIds as string[];
  const read = await call("agent_pending_request", { threadId, action: "read", requestId });
  expect(JSON.stringify(read)).toContain("Which colour?");
  // The question has one field; an answer names it with the value of a choice.
  const { properties } = read.schema as { properties: Record<string, Fields> };
  const field = Object.keys(properties)[0]!;
  const respond = { threadId, action: "respond", requestId, answers: { [field]: "Blue" } };
  expect((await tool(on.port, reader, "agent_pending_request", respond)).value.code).toBe("capability_denied");
  await call("agent_pending_request", respond);
  await settled(on.port, token, threadId, started.runId);
  expect((await call("agent_pending_request", { threadId, action: "list" })).requestIds).toEqual([]);
  expect((await tool(on.port, token, "agent_pending_request", respond)).refused, "a question is answered once").toBe(
    true,
  );

  // A file goes up on its own and to the agent with the next message.
  const upload = await call("agent_attachment_prepare_upload", { threadId, name: "pears.txt" });
  const uploaded = await fetch(`http://${LOCAL}:${on.port}${new URL(upload.uploadUrl as string).pathname}`, {
    method: "POST",
    headers: { ...(upload.headers as Record<string, string>), Authorization: `Bearer ${token}` },
    body: "eleven pears",
  });
  expect(uploaded.status).toBe(200);
  model.replies.push({ text: "Got the pears." });
  const sent = await call("agent_thread_send_attachments", {
    threadId,
    attachments: [at(await uploaded.json(), "result") as string],
    message: "Count these",
  });
  await settled(on.port, token, threadId, sent.runId);
  expect(JSON.stringify(model.requests), "the agent was given the file").toMatch(/pears\.txt|eleven pears/);

  // What was said is found by its text, by an app that only reads too, and what was not said is not.
  for (const by of [token, reader]) {
    const found = await tool(on.port, by, "agent_thread_search", { query: "for the orchard" });
    expect((found.value.matches as Fields[]).map((match) => match.threadId)).toEqual([threadId]);
  }
  expect((await call("agent_thread_search", { query: "no such words anywhere" })).matches).toEqual([]);
  await app.quit();

  // Agent runs again and nobody opened the thread: it is still found and read, and nothing is started for that.
  const again = await shared.open();
  await expect.poll(async () => (await access(again.page)).running).toBe(true);
  const { port } = await access(again.page);
  const later = await tool(port, reader, "agent_thread_search", { query: "for the orchard" });
  expect((later.value.matches as Fields[]).map((match) => match.threadId)).toEqual([threadId]);
  const kept = await tool(port, reader, "agent_thread_read", { threadId });
  expect((kept.value.items as Fields[]).map((item) => [item.type, item.text]).reverse()).toEqual([
    ["user", "Pick a colour"],
    ["assistant", "Blue it is, for the orchard."],
    ["user", "Count these"],
    ["assistant", "Got the pears."],
  ]);
  await again.quit();
});

served("EXT-06: the default agent gets what an app sends again after a restart once", async ({ shared }) => {
  served.setTimeout(120_000);
  const { home, cwd, model } = shared;
  seedIndex(home, [{ id: "other", title: "Other", cwd, updated: 1, command: [] }]);
  const app = await shared.open();
  const { on, token } = await operator(app.page, "E2E Again", "ask");
  const start = { title: "Orchard", scratch: true, message: "Plant pears", clientRequestId: "launch-1" };
  model.replies.push({ text: "Planted." });
  const launched = await tool(on.port, token, "agent_thread_launch", start);
  expect(launched.refused, JSON.stringify(launched.value)).toBe(false);
  const { threadId, runId } = launched.value as { threadId: string; runId: string };
  await settled(on.port, token, threadId, runId);
  const water = { threadId, message: "Water them", clientRequestId: "send-1" };
  model.replies.push({ text: "Watered." });
  const sent = await tool(on.port, token, "agent_thread_send", water);
  await settled(on.port, token, threadId, sent.value.runId);
  const asked = model.requests.length;
  await app.page.locator('[data-session="other"]').first().click();
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "other");
  await app.quit();

  const again = await shared.open();
  await expect.poll(async () => (await access(again.page)).running).toBe(true);
  const { port } = await access(again.page);
  // The window shows another thread, so nothing has attached to this one.
  await expect(again.page.getByTestId("chat")).toHaveAttribute("data-thread", "other");
  const repeated = await tool(port, token, "agent_thread_launch", start);
  expect(repeated.value, JSON.stringify(repeated.value)).toMatchObject({ threadId, runId, status: "idle" });
  const resent = await tool(port, token, "agent_thread_send", water);
  expect(resent.value).toMatchObject({ threadId, runId: sent.value.runId });
  const queued = await tool(port, token, "agent_thread_send", { ...water, mode: "queue" });
  expect(queued.value).toMatchObject({ threadId, runId: sent.value.runId });
  await new Promise((resolve) => setTimeout(resolve, 2000));
  expect(model.requests.length, "the model heard nothing twice").toBe(asked);
  expect(await messagesOf(port, token, threadId)).toEqual(["Plant pears", "Water them"]);
  const listed = await tool(port, token, "agent_thread_list", { clientRequestId: "launch-1" });
  expect(listed.value).toMatchObject({ total: 1, threads: [{ threadId }] });
  // A new id is a new message.
  model.replies.push({ text: "Picked." });
  const next = await tool(port, token, "agent_thread_send", { ...water, message: "Pick", clientRequestId: "send-2" });
  await settled(port, token, threadId, next.value.runId);
  expect(await messagesOf(port, token, threadId)).toEqual(["Plant pears", "Water them", "Pick"]);
  await again.quit();
});

served("EXT-06: what an app queued stays when client access is turned off", async ({ shared }) => {
  served.setTimeout(120_000);
  const { model } = shared;
  const app = await shared.open();
  const { on, token } = await operator(app.page, "E2E Leaves", "ask");
  const release = model.pause({ text: "Slow." });
  const launched = await tool(on.port, token, "agent_thread_launch", { title: "Slow", scratch: true, message: "Go" });
  const threadId = launched.value.threadId as string;
  const later = await tool(on.port, token, "agent_thread_send", { threadId, message: "Later", mode: "queue" });
  expect(later.value.delivery).toBe("queued");
  await app.page.locator(`[data-session="${threadId}"]`).first().click();
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", threadId);
  const waiting = app.page.getByRole("region", { name: /waiting from outside$/ });
  await expect(waiting).toContainText("Later");
  await expect(waiting).not.toContainText("Paused");
  await invoke(app.page, "client_access_enable", { enabled: false });
  await expect(waiting).toContainText("Paused");
  await expect.poll(() => model.requests.length).toBe(1);
  release();
  await expect(app.page.getByTestId("chat")).toContainText("Slow.");
  await new Promise((resolve) => setTimeout(resolve, 2000));
  expect(model.requests.length, "the turn's end sends nothing of the app's").toBe(1);
  await expect(waiting).toContainText("Later");
  // The person may still send it on, by hand.
  model.replies.push({ text: "By hand." });
  await waiting.getByRole("button", { name: /^Send the message/ }).click();
  await expect(app.page.getByTestId("chat")).toContainText("By hand.");
  await expect(waiting).toHaveCount(0);
  await app.quit();
});

type Paired = { token: string; thread: string; title: string; id: string };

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
    await page.getByRole("button", { name: "Customize", exact: true }).click();
    const editor = page.getByRole("dialog", { name: "Sidebar thread rows" });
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
    await expect(editor).toHaveCount(0);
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
      level: "read-only",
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
    // The app draws what a closed outline holds once it is open.
    await card.locator("summary").click();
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
