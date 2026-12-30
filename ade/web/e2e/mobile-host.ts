// A fake computer for the paired device's end-to-end tests: it serves the built `dist/` as client access does
// (ade/host/src/client_access, plans/ade-t3-evidence/mobile.md "Kontrakt transportu"), with its headers, pairing,
// scopes, call table, uploads and event stream, written from the computer's code and not from this device's own
// table. Sessions, projects and widgets are made up; nothing touches a real home.
import { randomBytes } from "node:crypto";
import { readFile } from "node:fs/promises";
import { createServer, type IncomingMessage, type Server, type ServerResponse } from "node:http";
import type { AddressInfo } from "node:net";
import { extname, join, normalize, sep } from "node:path";
import type { Event_Serialize, SessionRecord_Serialize } from "../src/bindings";

const READ = "orchestration:read";
const OPERATE = "orchestration:operate";
export const SOURCE_CONTROL = "source-control:write";
export const DIAGNOSTICS = "diagnostics:read";
export const FILES = "filesystem:read";
/** A scope the computer does not offer (scope.rs): only a test that calls `offerMore` grants it. */
const TERMINAL = "terminal:operate";
/** Every scope the computer's pairing dialog offers (scope.rs `Scope::ALL`). */
export const ALL_SCOPES = [READ, OPERATE, SOURCE_CONTROL, DIAGNOSTICS, FILES];

/** The computer's call table and each call's scope, as api.rs `METHODS` lists them. */
const METHODS: Record<string, string> = {
  sessions: READ,
  sidebar: READ,
  projects: READ,
  agents_on_path: READ,
  activity: READ,
  search_sessions: READ,
  session_records: READ,
  mark_seen: READ,
  attachment_preview: READ,
  draft_attachment: READ,
  session_limits: READ,
  prompt_status: READ,
  forge_list: READ,
  forge_query: READ,
  forge_item: READ,
  forge_repo: READ,
  forge_links: READ,
  forge_ci: READ,
  forge_issue_templates: READ,
  forge_act: SOURCE_CONTROL,
  forge_issue_create: SOURCE_CONTROL,
  start_session: OPERATE,
  send_prompt: OPERATE,
  cancel_turn: OPERATE,
  answer: OPERATE,
  save_draft: OPERATE,
  session_action: OPERATE,
  set_option: OPERATE,
  switch_agent: OPERATE,
  warm_session: OPERATE,
  rewind_session: OPERATE,
  cancel_rewind: OPERATE,
  continue_after_setup: OPERATE,
  rename_session: OPERATE,
  file_sessions: OPERATE,
  restore_sessions: OPERATE,
  drop_session: OPERATE,
  set_unread: OPERATE,
  link_session: OPERATE,
  unlink_session: OPERATE,
  forge_guide: OPERATE,
  session_failover: OPERATE,
  session_switch_account: OPERATE,
  usage_summary: DIAGNOSTICS,
  usage_limits: DIAGNOSTICS,
  session_files: FILES,
};
/** Calls this device can use that the computer does not offer yet (MOB-05 terminals, MOB-07 widgets). */
const MORE: Record<string, string> = {
  widgets_list: READ,
  widget_apply_edits: OPERATE,
  widget_delete: OPERATE,
  terminal_list: TERMINAL,
  terminal_clear: TERMINAL,
  terminal_open: TERMINAL,
  terminal_write: TERMINAL,
  terminal_resize: TERMINAL,
  terminal_close: TERMINAL,
};
/** What the computer offers beyond the first contract (api.rs `FEATURES`). */
const FEATURES = ["resumable-uploads", "prompt-keys", "followed-sessions"];
const MAX_FILE_BYTES = 100 * 1024 * 1024;
const MAX_CHUNK_BYTES = 4 * 1024 * 1024;
/** send_prompt's fields: the computer refuses any other (`deny_unknown_fields`). */
const PROMPT_FIELDS = new Set(["id", "text", "attachments", "key"]);
const KEY = /^[A-Za-z0-9_-]{8,64}$/;

type Upload = {
  id: string;
  client: string;
  session: string;
  name: string;
  size: number;
  data: Buffer[];
  offset: number;
};

const CSP = [
  "default-src 'self'",
  "script-src 'self'",
  "style-src 'self' 'unsafe-inline'",
  "img-src 'self' data: blob:",
  "media-src 'self' data: blob:",
  "font-src 'self' data:",
  "connect-src 'self'",
  "worker-src 'self'",
  "manifest-src 'self'",
  "frame-src 'none'",
  "object-src 'none'",
  "base-uri 'none'",
  "form-action 'self'",
  "frame-ancestors 'none'",
].join("; ");

const TYPES: Record<string, string> = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".json": "application/json",
  ".webmanifest": "application/manifest+json",
  ".woff2": "font/woff2",
  ".ttf": "font/ttf",
  ".wasm": "application/wasm",
  ".txt": "text/plain; charset=utf-8",
};

// The computer's records as it serializes them (src/bindings.ts), so a field the shared views read is never missing.
type Record_ = SessionRecord_Serialize;
/** A session's first record; `private` is there only for a session that keeps nothing, as the computer writes it. */
function started(agentSession: string, secret: boolean): Event_Serialize {
  return {
    type: "started",
    agent_session: agentSession,
    resumed: false,
    version: "0.0.0-fake",
    ...(secret ? { private: true } : {}),
  };
}

/** A finished `WidgetSet` call, as the CLI records it: its answer names the widget it saved. */
function widgetSet(id: string, title: string): Event_Serialize {
  const answer = { widget: { id, title }, placement: "Saved." };
  return {
    type: "tool_call",
    id: `call-${id}`,
    title: `WidgetSet ${JSON.stringify({ title })}`,
    kind: "other",
    status: "completed",
    input: { title, elements: [{ type: "text", text: "Before the tag" }] },
    content: [{ type: "content", content: { type: "text", text: JSON.stringify(answer) } }],
    locations: [],
  };
}

export type FakeSession = {
  command?: string[];
  id: string;
  title: string;
  project: string;
  private: boolean;
  archived: boolean;
  settled?: boolean;
  records: Record_[];
  draft: string;
  draftAttachments: string[];
  working: boolean;
};
type Client = {
  id: string;
  label: string;
  scopes: string[];
  created: number;
  last_seen: number;
  expires: number;
  revoked: boolean;
};
export type Call = { method: string; args: Record<string, unknown>; client: string };

const PROJECT = "/fake/projects/demo";
/** A project with no session, whose pull requests can only start one. */
const EMPTY_PROJECT = "/fake/projects/empty";

export class FakeHost {
  readonly id = `host-${randomBytes(4).toString("hex")}`;
  readonly name = "Test computer";
  readonly version = "0.0.0-mobile-test";
  features: string[] = [...FEATURES];
  origin = "";
  calls: Call[] = [];
  /** Calls the computer refused: outside its table, or outside the pairing's scopes. */
  refused: string[] = [];
  /** Files that arrived whole, sent at once or in pieces. */
  uploads: { name: string; session: string | null; size: number }[] = [];
  /** Each piece of a file sent in pieces, as it arrived, and whether the connection dropped on it. */
  pieces: { offset: number; size: number; dropped: boolean }[] = [];
  /** The next piece whose connection drops before the computer answers (1 = the next one). */
  dropPiece = 0;
  /** How long the answer to `sidebar` is on its way, in ms, as on a slow link. */
  listDelay = 0;
  /** Offers the calls of `MORE` too, as a computer with terminals and widgets would. */
  more = false;
  sessions: FakeSession[] = [];
  widgets: Record<string, unknown>[] = [];
  pullRequests: Record<string, unknown>[] = [];
  /** Sessions whose records come as an old or broken computer might send them: a field the views read is missing. */
  broken = new Set<string>();
  private server: Server | null = null;
  private codes = new Map<string, string[]>();
  private clients = new Map<string, Client>();
  private streams = new Set<{ response: ServerResponse; client: string }>();
  private keys = new Set<string>();
  private seq = 100;
  private terminals = new Map<
    string,
    {
      owner: string;
      summary: import("../src/mobile-terminal-host").TerminalSummary;
      output: string;
      viewers: Set<ServerResponse>;
    }
  >();
  private timers = new Set<ReturnType<typeof setInterval>>();
  private pending = new Map<string, Upload>();

  constructor(private readonly dist: string) {
    const now = Date.now();
    const session = (
      id: string,
      title: string,
      privateServer = false,
      text = "Plan the release notes",
      work: Event_Serialize[] = [],
    ): FakeSession => ({
      id,
      title,
      project: PROJECT,
      private: privateServer,
      archived: false,
      draft: "",
      draftAttachments: [],
      working: false,
      records: [
        { seq: 1, at: now - 60_000, event: started(`agent-${id}`, privateServer) },
        { seq: 2, at: now - 50_000, event: { type: "user", text, attachments: [] } },
        { seq: 3, at: now - 49_000, event: { type: "turn_start" } },
        ...work.map((event, ix) => ({ seq: 4 + ix, at: now - 48_500, event })),
        { seq: 4 + work.length, at: now - 48_000, event: { type: "agent_text", text: `Answer in ${title}.` } },
        {
          seq: 5 + work.length,
          at: now - 47_000,
          event: { type: "turn_end", stop_reason: "end_turn", tokens: null },
        },
      ],
    });
    this.sessions = [
      session("session-alpha", "Release notes", false, undefined, [widgetSet("widget-checklist", "Release checklist")]),
      session("session-beta", "Fix the flaky test", false, "Why does the test fail?"),
      session("session-secret", "Private session", true, "private words that stay off the device"),
    ];
    this.widgets = [
      {
        id: "widget-checklist",
        title: "Release checklist",
        threadId: "session-alpha",
        createdAt: new Date(now).toISOString(),
        updatedAt: new Date(now).toISOString(),
        elements: [
          { type: "text", text: "Before the tag", style: "caption" },
          {
            type: "list",
            toggleable: true,
            items: [
              { text: "Changelog", done: false },
              { text: "Version bump", done: false },
            ],
          },
          { type: "counter", label: "Builds", value: 1, step: 1 },
        ],
      },
    ];
    this.pullRequests = [
      {
        number: 42,
        title: "Make the mobile client work offline",
        author: "tester",
        group: "",
        checks: "passing",
        review: "approved",
        ready: true,
        additions: 10,
        deletions: 2,
        stack: [],
        base: "main",
        labels: [],
        state: "open",
        url: "https://forge.test/demo/pull/42",
        updated: new Date(now - 3_600_000).toISOString(),
        head: "mobile-offline",
        draft: false,
      },
    ];
  }

  async start() {
    this.server = createServer((request, response) => void this.handle(request, response));
    await new Promise<void>((resolve) => this.server!.listen(0, "127.0.0.1", resolve));
    const { port } = this.server.address() as AddressInfo;
    this.origin = `http://127.0.0.1:${port}`;
    return this.origin;
  }

  async stop() {
    for (const timer of this.timers) clearInterval(timer);
    for (const stream of this.streams) stream.response.end();
    this.streams.clear();
    this.server?.closeAllConnections();
    await new Promise<void>((resolve) => this.server?.close(() => resolve()) ?? resolve());
  }

  /** Listens again at the same address after `stop`, as the computer does after a restart: pairings stay. */
  async resume() {
    const port = Number(new URL(this.origin).port);
    this.server = createServer((request, response) => void this.handle(request, response));
    await new Promise<void>((resolve) => this.server!.listen(port, "127.0.0.1", resolve));
  }

  /** The agent deletes widget `id`, as `WidgetDelete` does: the list loses it and every stream hears of it. The
   * computer's `widgets` event says nothing but that the list changed. */
  deleteWidget(id: string) {
    this.widgets = this.widgets.filter((each) => each.id !== id);
    this.broadcast("widgets", {});
  }

  /** A one-time pairing code for `scopes`, as Settings → Remote access makes one. */
  code(scopes: string[] = ALL_SCOPES) {
    const code = randomBytes(9).toString("base64url");
    this.codes.set(code, scopes);
    return code;
  }

  pairedClients() {
    return [...this.clients.values()];
  }

  /** Removes a device: its stream gets `revoked`, its requests 401. */
  revoke(clientId: string) {
    for (const client of this.clients.values()) if (client.id === clientId) client.revoked = true;
    // Deleting the visited entry while iterating a Set is safe.
    for (const stream of this.streams) {
      if (stream.client !== clientId) continue;
      stream.response.write('event: revoked\ndata: {}\n\nevent: bye\ndata: {"reason":"revoked"}\n\n');
      stream.response.end();
      this.streams.delete(stream);
    }
  }

  session(id: string) {
    return this.sessions.find((session) => session.id === id);
  }

  /** Appends a record to session `id` and sends it to every stream, as the session's server would. */
  record(id: string, event: Event_Serialize) {
    const session = this.session(id);
    if (!session) return;
    const record = { seq: ++this.seq, at: Date.now(), event };
    session.records.push(record);
    this.broadcast("updates", [{ session: id, record }]);
  }

  /** What the list shows changed: every stream hears it. */
  listChanged() {
    this.broadcast("sessions", {});
  }

  callsOf(method: string) {
    return this.calls.filter((call) => call.method === method);
  }

  private broadcast(event: string, data: unknown) {
    for (const stream of this.streams) stream.response.write(`event: ${event}\ndata: ${JSON.stringify(data)}\n\n`);
  }

  /** The computer's table, with `MORE` when the test asked for it. */
  private table(): Record<string, string> {
    return this.more ? { ...METHODS, ...MORE } : METHODS;
  }

  private me(client: Client) {
    const { revoked: _revoked, ...shown } = client;
    const methods = Object.entries(this.table())
      .filter(([, scope]) => client.scopes.includes(scope))
      .map(([method]) => method);
    return {
      client: shown,
      host: { id: this.id, name: this.name, version: this.version, features: this.features },
      methods,
      limits: {
        json_bytes: 1024 * 1024,
        upload_bytes: MAX_FILE_BYTES,
        chunk_bytes: MAX_CHUNK_BYTES,
        idle_ms: 2_592_000_000,
      },
      now: Date.now(),
    };
  }

  /** The cookie is named after the installation, as the computer names it. */
  private get cookie() {
    return `agent_client_${this.id.slice(5, 13)}`;
  }

  private clientOf(request: IncomingMessage) {
    const cookie = request.headers.cookie ?? "";
    const secret = new RegExp(`(?:^|;\\s*)${this.cookie}=([^;]+)`).exec(cookie)?.[1];
    return secret ? this.clients.get(secret) : undefined;
  }

  private async handle(request: IncomingMessage, response: ServerResponse) {
    const url = new URL(request.url ?? "/", this.origin);
    try {
      if (url.pathname.startsWith("/client/v1/")) return await this.api(url, request, response);
      if (request.method === "POST" && url.pathname === "/mobile-share") {
        // Without the service worker the share sheet's POST still lands in the app.
        response.writeHead(303, { Location: "/mobile.html#/" }).end();
        return;
      }
      return await this.file(url.pathname, response);
    } catch (error) {
      response.writeHead(500, { "Content-Type": "application/json" });
      response.end(JSON.stringify({ error: { code: "failed", message: String(error) } }));
    }
  }

  private async file(pathname: string, response: ServerResponse) {
    const path = pathname === "/" ? "/mobile.html" : pathname;
    // index.html is the desktop window's page: client access never serves it.
    if (path === "/index.html") return void response.writeHead(404).end();
    const full = normalize(join(this.dist, decodeURIComponent(path)));
    if (!full.startsWith(this.dist + sep)) return void response.writeHead(403).end();
    let body: Buffer;
    try {
      body = await readFile(full);
    } catch {
      return void response.writeHead(404).end();
    }
    const headers: Record<string, string> = {
      "Content-Type": TYPES[extname(full)] ?? "application/octet-stream",
      "X-Content-Type-Options": "nosniff",
      "Referrer-Policy": "no-referrer",
    };
    if (path === "/mobile.html") {
      headers["Content-Security-Policy"] = CSP;
      headers["Cache-Control"] = "no-cache";
    } else if (path.startsWith("/assets/")) headers["Cache-Control"] = "public, max-age=31536000, immutable";
    else headers["Cache-Control"] = "no-cache";
    response.writeHead(200, headers).end(body);
  }

  private async body(request: IncomingMessage) {
    const chunks: Buffer[] = [];
    for await (const chunk of request) chunks.push(chunk as Buffer);
    return Buffer.concat(chunks);
  }

  private send(response: ServerResponse, status: number, body: unknown) {
    response.writeHead(status, { "Content-Type": "application/json", "Cache-Control": "no-store" });
    response.end(JSON.stringify(body));
  }

  private fail(response: ServerResponse, status: number, code: string, message: string, scope?: string) {
    this.send(response, status, { error: { code, message, ...(scope ? { scope } : {}) } });
  }

  private async api(url: URL, request: IncomingMessage, response: ServerResponse) {
    const path = url.pathname.slice("/client/v1".length);
    if (path === "/ping") return void response.writeHead(204).end();
    const changes = request.method !== "GET" && request.method !== "HEAD";
    if (changes && request.headers["x-agent-client"] !== "1") {
      return this.fail(response, 403, "origin", "A page of another site sent this request. It was refused.");
    }
    if (path === "/pair" && request.method === "POST") {
      const { code, label } = JSON.parse((await this.body(request)).toString() || "{}") as {
        code?: string;
        label?: string;
      };
      const scopes = code ? this.codes.get(code) : undefined;
      if (!code || !scopes) {
        return this.fail(
          response,
          403,
          "invalid_code",
          "This code does not work. A code pairs one device, once, within five minutes. Create a new one in Agent.",
        );
      }
      this.codes.delete(code);
      const secret = randomBytes(32).toString("base64url");
      const now = Date.now();
      const client: Client = {
        id: `client-${randomBytes(4).toString("hex")}`,
        label: String(label ?? "Device").slice(0, 60),
        scopes,
        created: now,
        last_seen: now,
        expires: now + 30 * 86_400_000,
        revoked: false,
      };
      this.clients.set(secret, client);
      response.setHeader(
        "Set-Cookie",
        `${this.cookie}=${secret}; HttpOnly; SameSite=Strict; Path=/client/; Max-Age=2592000`,
      );
      return this.send(response, 200, { result: this.me(client) });
    }
    const client = this.clientOf(request);
    if (!client) return this.fail(response, 401, "unpaired", "This device is not paired.");
    if (client.revoked) return this.fail(response, 401, "revoked", "The computer removed this device.");
    client.last_seen = Date.now();
    if (path === "/me") return this.send(response, 200, { result: this.me(client) });
    if (path === "/unpair" && request.method === "POST") {
      for (const [secret, each] of this.clients) if (each === client) this.clients.delete(secret);
      return void response.writeHead(204).end();
    }
    const terminalPath = /^\/x\/terminal\/([0-9a-f]{32})\/output$/.exec(path);
    if (terminalPath) {
      if (!client.scopes.includes(TERMINAL)) return this.lacking(response, TERMINAL);
      const t = this.terminals.get(terminalPath[1]!);
      if (!t || t.owner !== client.id) return this.fail(response, 404, "missing", "No such terminal");
      response.writeHead(200, { "Content-Type": "text/event-stream", "Cache-Control": "no-store" });
      t.viewers.add(response);
      response.on("close", () => t.viewers.delete(response));
      const reset = url.searchParams.get("after") !== String(t.summary.seq);
      response.write("event: hello\ndata: " + JSON.stringify({ ...t.summary, reset }) + "\n\n");
      if (reset)
        response.write(
          "event: output\ndata: " +
            JSON.stringify({ seq: t.summary.seq, data: Buffer.from(t.output).toString("base64") }) +
            "\n\n",
        );
      return;
    }
    if (path === "/events") return this.events(client, response);
    if (path === "/attachments" && request.method === "POST") {
      if (!client.scopes.includes(OPERATE)) return this.lacking(response, OPERATE);
      const session = request.headers["x-agent-session"] as string | undefined;
      if (!session) {
        return this.fail(
          response,
          400,
          "invalid",
          "A file is sent for a session: name it in the X-Agent-Session header.",
        );
      }
      // A private session does not exist for a paired device.
      if (this.session(session)?.private !== false)
        return this.fail(response, 404, "not_found", `no session ${session}`);
      const bytes = await this.body(request);
      const name = Buffer.from(String(request.headers["x-name-base64"] ?? ""), "base64").toString("utf8") || "file";
      this.uploads.push({ name, session, size: bytes.length });
      return this.send(response, 200, { result: `/fake/attachments/${randomBytes(4).toString("hex")}/${name}` });
    }
    if (path === "/uploads" || path.startsWith("/uploads/")) return this.upload(path, client, request, response);
    const call = /^\/call\/([a-z_:|]+)$/.exec(path)?.[1];
    if (call && request.method === "POST") {
      const scope = this.table()[call];
      if (!scope || !client.scopes.includes(scope)) this.refused.push(call);
      if (!scope) {
        return this.fail(
          response,
          404,
          "unknown_method",
          "This computer does not offer this. Update Agent on the computer, or do it there.",
        );
      }
      if (!client.scopes.includes(scope)) return this.lacking(response, scope);
      const args = JSON.parse((await this.body(request)).toString() || "{}") as Record<string, unknown>;
      this.calls.push({ method: call, args, client: client.id });
      try {
        const result = this.answer(call, args, client) ?? null;
        if (call === "sidebar") await new Promise((resolve) => setTimeout(resolve, this.listDelay));
        return this.send(response, 200, { result });
      } catch (error) {
        const failure = error as { code?: string; message?: string; status?: number };
        return this.fail(response, failure.status ?? 400, failure.code ?? "failed", failure.message ?? String(error));
      }
    }
    return this.fail(response, 404, "not_found", "No such path.");
  }

  private lacking(response: ServerResponse, scope: string) {
    const message = `This device was paired without the permission "${scope}". Pair it again from Agent with that permission.`;
    return this.fail(response, 403, "scope", message, scope);
  }

  /** Files sent in pieces: `POST uploads` starts one, `PATCH uploads/<id>` adds a piece at `Upload-Offset`. */
  private async upload(path: string, client: Client, request: IncomingMessage, response: ServerResponse) {
    if (!client.scopes.includes(OPERATE)) return this.lacking(response, OPERATE);
    const status = (upload: Upload) => ({
      id: upload.id,
      session: upload.session,
      name: upload.name,
      size: upload.size,
      offset: upload.offset,
      complete: upload.offset === upload.size,
      path: upload.offset === upload.size ? `/fake/attachments/${upload.id}/${upload.name}` : null,
    });
    if (path === "/uploads") {
      if (request.method !== "POST") return this.fail(response, 405, "method_not_allowed", "POST only.");
      const { name, size, session } = JSON.parse((await this.body(request)).toString() || "{}") as {
        name?: string;
        size?: number;
        session?: string;
      };
      if (!name || typeof size !== "number" || !session) {
        return this.fail(
          response,
          400,
          "invalid",
          "An upload starts with the file's name, its size and the session it is for.",
        );
      }
      if (this.session(session)?.private !== false)
        return this.fail(response, 404, "not_found", `no session ${session}`);
      if (size === 0) return this.fail(response, 413, "too_large", "An empty file cannot be attached.");
      if (size > MAX_FILE_BYTES) return this.fail(response, 413, "too_large", "A file is at most 100 MB.");
      const upload: Upload = {
        id: randomBytes(8).toString("hex"),
        client: client.id,
        session,
        name,
        size,
        data: [],
        offset: 0,
      };
      this.pending.set(upload.id, upload);
      return this.send(response, 200, { result: status(upload) });
    }
    const upload = this.pending.get(path.slice("/uploads/".length));
    if (!upload || upload.client !== client.id) {
      return this.fail(response, 404, "not_found", "This upload is not on this computer. Start the file again.");
    }
    if (request.method === "GET") return this.send(response, 200, { result: status(upload) });
    if (request.method === "DELETE") {
      this.pending.delete(upload.id);
      return void response.writeHead(204).end();
    }
    if (request.method !== "PATCH") return this.fail(response, 405, "method_not_allowed", "GET, PATCH, DELETE.");
    const offset = Number(request.headers["upload-offset"]);
    const bytes = await this.body(request);
    if (bytes.length > MAX_CHUNK_BYTES) return this.fail(response, 413, "too_large", "A piece is at most 4 MB.");
    const dropped = this.dropPiece === 1;
    if (this.dropPiece > 0) this.dropPiece--;
    this.pieces.push({ offset, size: bytes.length, dropped });
    // The connection goes before the answer and before the computer kept the piece.
    if (dropped) return void request.socket.destroy();
    if (offset !== upload.offset || upload.offset === upload.size) {
      this.send(response, 409, {
        error: { code: "offset", message: "The piece does not start where the file ends.", offset: upload.offset },
      });
      return;
    }
    if (upload.offset + bytes.length > upload.size) {
      return this.fail(response, 413, "too_large", "The piece runs past the size the upload was started with.");
    }
    upload.data.push(bytes);
    upload.offset += bytes.length;
    if (upload.offset === upload.size)
      this.uploads.push({ name: upload.name, session: upload.session, size: upload.size });
    return this.send(response, 200, { result: status(upload) });
  }

  private events(client: Client, response: ServerResponse) {
    response.writeHead(200, {
      "Content-Type": "text/event-stream",
      "Cache-Control": "no-store",
      Connection: "keep-alive",
    });
    const stream = { response, client: client.id };
    this.streams.add(stream);
    const hello = { ...this.me(client), epoch: `epoch-${this.id}` };
    response.write(`event: hello\ndata: ${JSON.stringify(hello)}\n\n`);
    const timer = setInterval(() => response.write("event: ping\ndata: {}\n\n"), 10_000);
    this.timers.add(timer);
    response.on("close", () => {
      clearInterval(timer);
      this.timers.delete(timer);
      this.streams.delete(stream);
    });
  }

  private transcript(session: FakeSession) {
    return {
      records: session.records,
      seen: session.records.at(-1)?.seq ?? null,
      draft: session.draft,
      draft_attachments: session.draftAttachments,
      draft_fresh: false,
      previous_session: null,
      hidden_skills: [],
      tool_calls: "all",
      worktree_setup: [],
      setup_status: null,
      served: session.command === undefined,
      working: session.working,
      enter_sends: true,
      command: session.command ?? (session.private ? ["agent", "serve", "--no-session"] : ["agent", "serve"]),
    };
  }

  private row(session: FakeSession) {
    return {
      id: session.id,
      title: session.title,
      cwd: session.project,
      project: session.project,
      project_label: "demo",
      monogram: "D",
      ago: "1m",
      status: session.working ? "working" : "idle",
      state: "",
      agent: "Agent",
      section: session.settled ? "settled" : "active",
      archived: session.archived,
      coordinator: false,
      nested: false,
      children: 0,
      version: `${session.archived}`,
    };
  }

  private answer(method: string, args: Record<string, unknown>, _client: Client): unknown {
    const id = String(args.id ?? "");
    const session = this.session(id);
    switch (method) {
      case "sessions":
        return this.sessions
          .filter((each) => !each.archived)
          .map((each) => ({
            id: each.id,
            title: each.title,
            project: each.project,
            cwd: each.project,
            folder: "~/projects/demo",
            branch: "main",
            pristine: false,
            command: each.command ?? (each.private ? ["agent", "serve", "--no-session"] : ["agent", "serve"]),
          }));
      case "sidebar": {
        const view = (args.view ?? {}) as { show_archived?: boolean; query?: string };
        const query = (view.query ?? "").toLowerCase();
        const rows = this.sessions
          .filter((each) => (view.show_archived ? each.archived : !each.archived))
          .filter((each) => !query || each.title.toLowerCase().includes(query))
          .map((each) => this.row(each));
        return {
          groups: [
            {
              title: PROJECT,
              kind: { kind: "project", label: "demo", monogram: "D", pinned: false, hidden: false },
              rows: rows.filter((row) => row.section === "active"),
            },
            {
              title: "Settled",
              kind: { kind: "section", section: "settled" },
              rows: rows.filter((row) => row.section === "settled"),
            },
          ],
          notices: [],
        };
      }
      case "projects":
        return [
          { name: "demo", path: PROJECT },
          { name: "empty", path: EMPTY_PROJECT },
        ];
      case "session_records": {
        if (!session) throw { code: "not_found", message: `no session ${id}`, status: 404 };
        const transcript = this.transcript(session);
        if (!this.broken.has(session.id)) return transcript;
        const records = transcript.records.map(({ event, ...rest }) => {
          const { attachments: _attachments, ...partial } = event as Event_Serialize & { attachments?: string[] };
          return { ...rest, event: partial };
        });
        return { ...transcript, records };
      }
      case "send_prompt": {
        const unknown = Object.keys(args).find((field) => !PROMPT_FIELDS.has(field));
        if (unknown)
          throw { code: "invalid", message: `The parameters do not read: unknown field \`${unknown}\`.`, status: 400 };
        if (!session) throw { code: "not_found", message: `no session ${id}`, status: 404 };
        const key = typeof args.key === "string" ? args.key : "";
        if (key && !KEY.test(key)) {
          throw {
            code: "invalid",
            message: "key is 8 to 64 letters, digits, - or _, and new for each prompt.",
            status: 400,
          };
        }
        // The same key twice is one prompt.
        if (key && this.keys.has(key)) return null;
        if (key) this.keys.add(key);
        const text = String(args.text ?? "");
        this.record(id, { type: "user", text, attachments: (args.attachments as string[] | undefined) ?? [] });
        this.record(id, { type: "turn_start" });
        setTimeout(() => {
          this.record(id, { type: "agent_text", text: `Echo: ${text}` });
          this.record(id, { type: "turn_end", stop_reason: "end_turn", tokens: null });
          this.listChanged();
        }, 150);
        return null;
      }
      case "save_draft": {
        if (!session) throw { code: "not_found", message: `no session ${id}`, status: 404 };
        if (typeof args.previous === "string" && args.previous !== session.draft) {
          throw {
            code: "conflict",
            status: 409,
            message: "The draft changed in another window. Copy your text, reopen this chat and merge your changes.",
          };
        }
        session.draft = String(args.draft ?? "");
        session.draftAttachments = (args.attachments as string[] | undefined) ?? [];
        return null;
      }
      case "rename_session":
        if (session) session.title = String(args.title ?? session.title);
        return null;
      case "file_sessions": {
        // Answers what each session was before, for Undo.
        const ids = (args.ids ?? []) as string[];
        const before = ids.flatMap((each) => {
          const target = this.session(each);
          if (!target) return [];
          const filed = { id: each, section: "active", archived: target.archived };
          target.archived = args.archived === true;
          return [filed];
        });
        return before;
      }
      case "restore_sessions":
        for (const filed of (args.filed ?? []) as { id: string; archived: boolean }[]) {
          const target = this.session(filed.id);
          if (target) target.archived = filed.archived;
        }
        return null;
      // Its one project group keeps no order: the move is only recorded.
      case "drop_session":
        return null;
      case "agents_on_path":
        return [{ name: "Agent", command: ["agent", "acp"] }];
      case "start_session": {
        const created: FakeSession = {
          id: `session-${randomBytes(3).toString("hex")}`,
          title: "",
          project: String(args.cwd ?? PROJECT),
          private: false,
          archived: false,
          records: [{ seq: 1, at: Date.now(), event: started("agent-new", false) }],
          draft: "",
          draftAttachments: [],
          working: false,
        };
        this.sessions.unshift(created);
        return created.id;
      }
      case "session_files":
        return ["README.md", "src/main.ts"];
      case "search_sessions": {
        const query = String(args.query ?? "").toLowerCase();
        return this.sessions.flatMap((each) =>
          each.records
            .map((record) => String((record.event as { text?: string }).text ?? ""))
            .filter((text) => query && text.toLowerCase().includes(query))
            .slice(0, 1)
            .map((line) => ({ id: each.id, line })),
        );
      }
      case "usage_limits":
        return {
          read_at: Date.now(),
          groups: [
            {
              provider: "anthropic",
              session: null,
              title: "Test plan",
              observed_at: Date.now(),
              windows: [
                { window: "5h", used: 72, resets_at: Math.round(Date.now() / 1000) + 7200 },
                { window: "week", used: 31, resets_at: Math.round(Date.now() / 1000) + 3 * 86_400 },
              ],
              credits: null,
              reached: false,
            },
          ],
          accounts: [],
          local: [],
          sources: [],
        };
      case "widgets_list":
        return { widgets: this.widgets };
      case "widget_apply_edits": {
        // As the computer (T3's applyEdits): a widget gone, or one this device may not see, takes no tap and changes
        // nothing; a tap reaches a toggleable list's item that kept its text and place, or a counter its label.
        const widget = this.widgets.find((each) => each.id === args.id);
        if (!widget) return { applied: 0 };
        const elements = widget.elements as Record<string, unknown>[];
        let applied = 0;
        for (const edit of (args.items ?? []) as { element: number; item: number; text: string; done: boolean }[]) {
          const list = elements[edit.element] as
            | { type?: string; toggleable?: boolean; items?: { text: string; done?: boolean }[] }
            | undefined;
          const item = list?.type === "list" && list.toggleable === true ? list.items?.[edit.item] : undefined;
          if (item && item.text === edit.text) {
            item.done = edit.done;
            applied++;
          }
        }
        for (const edit of (args.counters ?? []) as { element: number; label: string; value: number }[]) {
          const counter = elements[edit.element] as { type?: string; label?: string; value?: number } | undefined;
          if (counter?.type === "counter" && counter.label === edit.label) {
            counter.value = edit.value;
            applied++;
          }
        }
        if (!applied) return { applied };
        // Every change moves the version forward, by a millisecond when the clock has not.
        widget.updatedAt = new Date(Math.max(Date.now(), Date.parse(String(widget.updatedAt)) + 1)).toISOString();
        this.broadcast("widgets", {});
        return { applied, updatedAt: widget.updatedAt };
      }
      case "widget_delete":
        if (!this.widgets.some((each) => each.id === args.id))
          throw { code: "invalid", message: `No Home Screen widget has id ${String(args.id)}.`, status: 400 };
        this.widgets = this.widgets.filter((each) => each.id !== args.id);
        this.broadcast("widgets", {});
        return { id: args.id };
      case "forge_item":
        return {
          item: { ...this.pullRequests[0], body: "Cache the last successful read." },
          patch:
            "diff --git a/cache.ts b/cache.ts\n--- a/cache.ts\n+++ b/cache.ts\n@@ -1 +1 @@\n-oldCache\n+savedResult\n",
          blocked: null,
          checks: [],
          breakdown: [],
          linked: false,
          head: "abc123",
          state: "OPEN",
          provider: "github",
          term: "pull request",
          // What the host takes for an issue. A device paired without `source-control:write` hides it all the same.
          can: args.kind === "issues" ? ["edit", "comment", "close"] : [],
          timeline: [],
          viewed: [],
          artifacts: [],
          method: "merge",
          auto_merge: false,
          watching: false,
        };
      case "forge_issue_templates":
        return [];
      case "forge_act":
        return { done: true, confirm: null, message: "Commented.", url: "", posted: 0 };
      case "forge_issue_create":
        return { done: true, confirm: null, message: "Filed.", url: "https://forge.test/demo/issues/43", posted: 0 };
      case "forge_guide":
        return [{ path: "cache.ts", line: 1, note: "Keep the latest result." }];
      case "forge_query":
      case "forge_list":
        return this.pullRequests;
      case "terminal_list":
        return {
          terminals: [...this.terminals.values()]
            .filter((t) => t.owner === _client.id && t.summary.session === args.id)
            .map((t) => t.summary),
          limits: {
            terminals: 4,
            write_bytes: 16384,
            cols: 1000,
            rows: 500,
            kept_bytes: 65536,
            stream_ms: 30000,
            idle_ms: 3600000,
          },
        };
      case "terminal_open": {
        const terminal = (this.terminals.size + 1).toString(16).padStart(32, "0");
        const summary = {
          terminal,
          session: String(args.id),
          label: "Terminal",
          folder: "demo",
          cols: Number(args.cols),
          rows: Number(args.rows),
          created: Date.now(),
          status: "running" as const,
          how: null,
          seq: 1,
        };
        this.terminals.set(terminal, { owner: _client.id, summary, output: "fake-shell $ ", viewers: new Set() });
        return summary;
      }
      case "terminal_write":
      case "terminal_resize":
      case "terminal_clear":
      case "terminal_close": {
        const t = this.terminals.get(String(args.terminal));
        if (!t || t.owner !== _client.id) throw new Error("No such terminal");
        if (method === "terminal_resize") {
          t.summary.cols = Number(args.cols);
          t.summary.rows = Number(args.rows);
          return null;
        }
        const seq = ++t.summary.seq;
        const data = args.data === "\r" ? "\r\n" : String(args.data ?? "");
        const event = method === "terminal_write" ? "output" : method === "terminal_clear" ? "cleared" : "closed";
        t.output = event === "cleared" ? "" : t.output + data;
        for (const viewer of t.viewers) {
          viewer.write(
            "event: " +
              event +
              "\ndata: " +
              JSON.stringify({ seq, data: Buffer.from(data).toString("base64") }) +
              "\n\n",
          );
          if (event === "closed") viewer.end();
        }
        if (event === "closed") this.terminals.delete(t.summary.terminal);
        return null;
      }
      case "mark_seen":
      case "warm_session":
      case "set_unread":
        return null;
      case "activity":
        return [];
      default:
        return null;
    }
  }
}
