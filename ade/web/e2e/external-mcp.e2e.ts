// Use Agent in another app (MCP) end to end (plans/ade-t3-evidence/external-mcp.md; EXT-01, EXT-02, EXT-03, EXT-05,
// EXT-06), on a home the test owns. The app is the built one and its listener is client access's real one, on
// 127.0.0.1 and a port the system picks. The "app" that connects is this test: plain HTTP from Node to that port, as
// a client that is no browser sends it. Its redirect address is one nothing listens on and nothing ever opens, the
// webhook receiver is a server of this test on 127.0.0.1, sessions are seeded records, and the only agent that runs
// is the app's own stand-in (`--fake-agent`). Nothing outside the test's home is read or written, and nothing is
// sent beyond this computer.
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { request as httpRequest, type IncomingHttpHeaders } from "node:http";
import { delimiter, join } from "node:path";
import type { Page } from "@playwright/test";
import type { ClientAccessView, PairingTicket_Serialize } from "../src/client-access-bindings";
import type { Access } from "../src/external-mcp-bindings";
import { expect, invoke, newHome, readIndex, seedIndex, test } from "./app";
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

const access = (app: Page) => invoke(app, "client_access_view") as Promise<ClientAccessView>;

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
