// The phone's link to the computer: HTTP calls and one Server-Sent Events stream under /client/v1, the client access
// layer the computer serves on an address the user turned on (plans/ade-t3-evidence/mobile.md, "Kontrakt
// transportu"). It is not the session socket of `agent serve` (ADR 0001, 0006): the computer answers only the methods
// its table names, each under a scope given at pairing.
import type { Update } from "./ipc";

export const API = "/client/v1";

/** `features` names what the computer offers beyond contract v1, such as `resumable-uploads`. */
export type Host = { id: string; name: string; version: string; features?: string[] };

/** The computer keeps a private session's attachments in memory only, as the desktop's memory handle does. */
export const PRIVATE_ATTACHMENTS = "private-attachments";
/** The computer takes a file in pieces and says how much of it arrived, so a lost connection resumes the file. */
export const RESUMABLE_UPLOADS = "resumable-uploads";
/** The computer checks the copy of a transcript this device has and sends only what came after it. */
export const KNOWN_RECORDS = "known-records";
/** The computer sends the last turns of a long transcript alone, when it is asked for them. */
export const LAST_TURNS = "last-turns";
export type Client = {
  id: string;
  label: string;
  scopes: string[];
  created: number;
  last_seen: number;
  expires: number;
};
/** How much the computer takes at once. */
export type Limits = { json_bytes: number; upload_bytes: number; chunk_bytes: number; idle_ms: number };
/**
 * `methods` lists the calls this pairing may make on this computer: its table filtered by the pairing's scopes. A
 * computer that leaves it out is asked, and answers `unknown_method` for what it does not offer.
 */
export type Me = { client: Client; host: Host; methods?: string[]; limits?: Limits };

export const READ = "orchestration:read";
export const OPERATE = "orchestration:operate";
export const SOURCE_CONTROL = "source-control:write";
export const DIAGNOSTICS = "diagnostics:read";
export const FILES = "filesystem:read";
export const TERMINAL = "terminal:operate";

/** The scopes as T3 Code and the computer's pairing dialog name them. */
export const SCOPE_TITLES: Record<string, string> = {
  [READ]: "View environment",
  [OPERATE]: "Operate tasks",
  [SOURCE_CONTROL]: "Change pull requests and issues",
  [DIAGNOSTICS]: "View diagnostics and usage",
  [FILES]: "Read files",
  [TERMINAL]: "Terminals",
};

/** Whether the computer `known` describes offers `method` to this pairing; unknown until it lists its methods. */
export function offers(known: Me | null | undefined, method: string) {
  return !known?.methods || known.methods.includes(method);
}

/** Older hosts omit their method list. The granted scope still applies. */
export function canOperate(known: Me | null | undefined, method: string) {
  return !!known?.client.scopes.includes(OPERATE) && offers(known, method);
}

export function canReadChanges(known: Me | null | undefined) {
  return !!known?.client.scopes.includes(FILES) && offers(known, "review_snapshot");
}

/** A file the computer is taking in pieces. `path` names it once it is whole. */
export type UploadStatus = {
  id: string;
  session: string;
  name: string;
  size: number;
  offset: number;
  complete: boolean;
  path: string | null;
};
/** How a prompt sent under a key ended, as the stream tells the device that sent it. */
export type PromptOutcome = {
  key: string;
  session: string;
  state: "running" | "done" | "failed";
  stop_reason?: string;
  message?: string;
};

/** A call that failed. `code` is the computer's (`scope`, `revoked`, …) or `network` when nothing answered. */
export class TransportError extends Error {
  readonly code: string;
  readonly status: number;
  readonly scope: string | undefined;
  /** Seconds after which the computer wants to be asked again; 0 when it named none. */
  readonly retryAfter: number;
  constructor(code: string, message: string, status = 0, scope?: string, retryAfter = 0) {
    super(message);
    this.name = "TransportError";
    this.code = code;
    this.status = status;
    this.scope = scope;
    this.retryAfter = retryAfter;
  }
  get network() {
    return this.code === "network" || this.code === "timeout";
  }
  /** The shared views show `String(error)`, as they do for the app's own errors, which are plain text. */
  override toString() {
    return this.message;
  }
}

export const isNetworkError = (error: unknown) => error instanceof TransportError && error.network;

export type Unpaired = "none" | "unpaired" | "revoked" | "expired";

export type Connection =
  | { state: "starting" }
  | { state: "unpaired"; reason: Unpaired }
  | { state: "connecting"; me: Me | null }
  | { state: "online"; me: Me; epoch: string; since: number }
  | { state: "offline"; me: Me | null; since: number; problem: string };

export type StreamEvents = {
  hello: Me & { epoch: string };
  updates: Update[];
  /** What the session list shows changed: a turn started or ended, a title, a question. */
  sessions: object;
  prompt: PromptOutcome;
  widgets: unknown;
};

/** The part of `EventSource` the stream uses, so a test can stand in for it. */
export interface EventStream {
  readonly readyState: number;
  onerror: ((event: Event) => void) | null;
  addEventListener(type: string, listener: (event: MessageEvent<string>) => void): void;
  close(): void;
}

export type TransportOptions = {
  origin?: string;
  fetch?: typeof fetch;
  events?: (url: string) => EventStream;
  now?: () => number;
  /** Where the last answer of `/me` is kept, so a start without a connection still knows its computer. */
  memory?: Pick<Storage, "getItem" | "setItem" | "removeItem"> | null;
};

/** How long a call may take before it counts as lost: a guide and a summary wait for the agent's model, a change on the host may be slow. */
const TIMEOUTS: Record<string, number> = {
  forge_act: 180_000,
  forge_guide: 600_000,
  forge_issue_create: 180_000,
  rewind_session: 600_000,
  session_action: 180_000,
  warm_session: 180_000,
};
const DEFAULT_TIMEOUT = 60_000;
/** Silence after which the stream counts as lost: the computer sends `ping` every 15 s. */
const SILENCE_MS = 45_000;
/** The same for a page that just came back to the front: one missed ping, with time for a slow link. */
const WAKE_SILENCE_MS = 20_000;
const BACKOFF = [1000, 2000, 5000, 10_000, 30_000];
const ME_KEY = "agent-mobile:me";
/** A piece of a file sent in pieces: small enough that a phone's lost connection costs little of it. */
const PIECE_BYTES = 1024 * 1024;
const PIECE_TIMEOUT = 120_000;

/** A string as UTF-8 bytes in base64, where `Uint8Array.prototype.toBase64` is still missing. */
export function base64Utf8(text: string) {
  let binary = "";
  for (const byte of new TextEncoder().encode(text)) binary += String.fromCharCode(byte);
  return btoa(binary);
}

export function bytesOfBase64(data: string): ArrayBuffer {
  const binary = atob(data);
  const bytes = new Uint8Array(binary.length);
  for (let index = 0; index < binary.length; index++) bytes[index] = binary.charCodeAt(index);
  return bytes.buffer;
}

function unauthorized(code: string): Unpaired {
  return code === "revoked" || code === "expired" ? code : "unpaired";
}

export type Transport = ReturnType<typeof createTransport>;

export function createTransport(options: TransportOptions = {}) {
  const origin = options.origin ?? location.origin;
  const base = origin + API;
  const fetchImpl = options.fetch ?? ((...args: Parameters<typeof fetch>) => fetch(...args));
  const openEvents = options.events ?? ((url: string) => new EventSource(url) as EventStream);
  const now = options.now ?? Date.now;
  const memory = options.memory === undefined ? safeLocalStorage() : options.memory;

  let connection: Connection = { state: "starting" };
  const watchers = new Set<() => void>();
  // Keyed by event name; `on` and `emit` keep each set's listeners to that event's data.
  const listeners = new Map<keyof StreamEvents, Set<(data: never) => void>>();
  let stream: EventStream | null = null;
  let retry: ReturnType<typeof setTimeout> | undefined;
  let silence: ReturnType<typeof setTimeout> | undefined;
  let heardAt = 0;
  let attempt = 0;
  let connects = 0;
  let running = false;
  let known: Me | null = readKnown();

  function readKnown(): Me | null {
    try {
      const text = memory?.getItem(ME_KEY);
      return text ? (JSON.parse(text) as Me) : null;
    } catch {
      return null;
    }
  }
  function remember(me: Me | null) {
    known = me;
    try {
      if (me) memory?.setItem(ME_KEY, JSON.stringify(me));
      else memory?.removeItem(ME_KEY);
    } catch {
      // A browser that keeps nothing for the site still works while the page stays open.
    }
  }
  function set(next: Connection) {
    connection = next;
    for (const watcher of watchers) watcher();
  }
  function emit<K extends keyof StreamEvents>(type: K, data: StreamEvents[K]) {
    for (const listener of listeners.get(type) ?? []) (listener as (data: StreamEvents[K]) => void)(data);
  }

  async function send(path: string, init: RequestInit, timeout = DEFAULT_TIMEOUT): Promise<Response> {
    const abort = new AbortController();
    const timer = setTimeout(() => abort.abort(), timeout);
    try {
      return await fetchImpl(base + path, {
        credentials: "same-origin",
        cache: "no-store",
        ...init,
        signal: abort.signal,
      });
    } catch {
      const name = known?.host.name ?? "the computer";
      throw abort.signal.aborted
        ? new TransportError("timeout", `${name} did not answer in time.`)
        : new TransportError("network", `No connection to ${name}.`);
    } finally {
      clearTimeout(timer);
    }
  }

  /** The body of an answer, or the error it carries. A 401 also ends the pairing on this device. */
  async function read(response: Response, current = () => true): Promise<unknown> {
    const type = response.headers.get("Content-Type") ?? "";
    if (response.ok && type.startsWith("application/octet-stream")) return response.arrayBuffer();
    let body: { result?: unknown; error?: { code?: string; message?: string; scope?: string } } = {};
    try {
      body = (await response.json()) as typeof body;
    } catch {
      if (response.ok) return null;
    }
    if (response.ok && !body.error) return body.result ?? null;
    const code = body.error?.code ?? (response.status === 401 ? "unpaired" : "failed");
    const message = body.error?.message || messageFor(code, response.status, body.error?.scope);
    if (response.status === 401 && current()) lose(unauthorized(code));
    const retryAfter = Number(response.headers.get("Retry-After")) || 0;
    throw new TransportError(code, message, response.status, body.error?.scope, retryAfter);
  }

  function lose(reason: Unpaired) {
    stop();
    remember(null);
    set({ state: "unpaired", reason });
  }

  const json = (body: unknown): RequestInit => ({
    method: "POST",
    headers: { "Content-Type": "application/json", "X-Agent-Client": "1" },
    body: JSON.stringify(body ?? {}),
  });

  async function me(current = () => true): Promise<Me> {
    const result = (await read(await send("/me", { method: "GET" }), current)) as Me;
    if (current()) remember(result);
    return result;
  }

  function stop() {
    running = false;
    clearTimeout(retry);
    closeStream();
  }

  function closeStream() {
    clearTimeout(silence);
    stream?.close();
    stream = null;
  }

  function schedule(problem: string) {
    closeStream();
    if (connection.state !== "offline") set({ state: "offline", me: known, since: now(), problem });
    const delay = BACKOFF[Math.min(attempt, BACKOFF.length - 1)];
    attempt++;
    clearTimeout(retry);
    retry = setTimeout(() => void connect(), delay);
  }

  function heard() {
    heardAt = now();
    clearTimeout(silence);
    silence = setTimeout(() => schedule("The connection went quiet."), SILENCE_MS);
  }

  async function connect() {
    if (!running) return;
    clearTimeout(retry);
    closeStream();
    // Visibility and network changes can wake the page twice. Only the latest answer can change the pairing.
    const own = ++connects;
    const current = () => running && own === connects;
    if (connection.state !== "offline") set({ state: "connecting", me: known });
    let problem = "";
    try {
      await me(current);
    } catch (error) {
      problem = error instanceof Error ? error.message : String(error);
    }
    if (!current()) return;
    if (problem) return schedule(problem);
    const events = openEvents(base + "/events");
    stream = events;
    const on = <K extends keyof StreamEvents>(type: K, apply?: (data: StreamEvents[K]) => void) =>
      events.addEventListener(type, (event) => {
        if (stream !== events) return;
        heard();
        let data: StreamEvents[K];
        try {
          data = JSON.parse(event.data) as StreamEvents[K];
        } catch {
          return;
        }
        apply?.(data);
        emit(type, data);
      });
    on("hello", (hello) => {
      attempt = 0;
      const next: Me = { client: hello.client, host: hello.host, methods: hello.methods, limits: hello.limits };
      remember(next);
      set({ state: "online", me: next, epoch: hello.epoch, since: now() });
    });
    on("updates");
    on("sessions");
    on("prompt");
    on("widgets");
    events.addEventListener("ping", () => {
      if (stream === events) heard();
    });
    events.addEventListener("revoked", () => {
      if (stream === events) lose("revoked");
    });
    // The computer's last word on a stream it ends.
    events.addEventListener("bye", (event) => {
      if (stream !== events) return;
      let reason = "";
      try {
        reason = String((JSON.parse(event.data) as { reason?: unknown }).reason ?? "");
      } catch {
        // A bye that does not read still ends the stream.
      }
      if (reason === "revoked" || reason === "expired") return lose(reason);
      if (reason === "lagged") {
        // This device fell behind: a new stream starts with `hello`, which reads every open view again.
        events.close();
        stream = null;
        attempt = 0;
        void connect();
        return;
      }
      const name = known?.host.name ?? "the computer";
      schedule(reason === "stopped" ? `Client access was turned off on ${name}.` : "The connection closed.");
    });
    events.onerror = () => {
      if (stream !== events) return;
      // CONNECTING: the browser retries by itself and the next `hello` brings the stream back.
      if (events.readyState === 0) {
        if (connection.state === "online") set({ state: "offline", me: known, since: now(), problem: "Reconnecting…" });
        return;
      }
      schedule("The connection closed.");
    };
    heard();
  }

  /**
   * The page came back to the front or the network returned: tries now instead of at the next backoff step. A stream
   * that still looks open may have died with the network it was on, so it has to be heard soon.
   */
  function wake() {
    if (!running || connection.state === "unpaired") return;
    // Never negative: the device's clock may have been set back.
    const quiet = Math.max(0, now() - heardAt);
    if (connection.state === "online" && quiet < WAKE_SILENCE_MS) {
      clearTimeout(silence);
      silence = setTimeout(wake, WAKE_SILENCE_MS - quiet);
      return;
    }
    attempt = 0;
    void connect();
  }

  return {
    get connection() {
      return connection;
    },
    /** The computer this device was last paired with, also while it cannot be reached. */
    get known() {
      return known;
    },
    watch(watcher: () => void) {
      watchers.add(watcher);
      return () => void watchers.delete(watcher);
    },
    on<K extends keyof StreamEvents>(type: K, listener: (data: StreamEvents[K]) => void) {
      let group = listeners.get(type);
      if (!group) {
        group = new Set();
        listeners.set(type, group);
      }
      const own = group;
      own.add(listener);
      return () => void own.delete(listener);
    },
    /** Starts the stream, and keeps it up until `stop` or the end of the pairing. */
    start() {
      if (running) return;
      running = true;
      attempt = 0;
      void connect();
    },
    stop,
    wake,
    /** The browser lost its network: the stream would say so only after a silence. */
    lost() {
      if (running && connection.state === "online") schedule("This device has no network connection.");
    },
    me: () => me(),
    async pair(code: string, label: string): Promise<Me> {
      const result = (await read(await send("/pair", json({ code, label })))) as Me;
      remember(result);
      return result;
    },
    async unpair() {
      try {
        await read(await send("/unpair", json({})));
      } finally {
        lose("none");
      }
    },
    async call<T>(method: string, params: unknown): Promise<T> {
      return (await read(await send(`/call/${method}`, json(params), TIMEOUTS[method]))) as T;
    },
    /** Sends an attachment for `session`, which the computer checks as the desktop checks `agent-session`. */
    async upload(blob: Blob, name: string, session?: string): Promise<string> {
      const response = await send(
        "/attachments",
        {
          method: "POST",
          headers: {
            "Content-Type": blob.type || "application/octet-stream",
            "X-Agent-Client": "1",
            "X-Name-Base64": base64Utf8(name),
            ...(session ? { "X-Agent-Session": session } : {}),
          },
          body: blob,
        },
        300_000,
      );
      return (await read(response)) as string;
    },
    /**
     * Sends a file in pieces the computer keeps until it is whole (`resumable-uploads`). `resume` names an upload
     * started before, which goes on from where the computer says the file ends; `started` hears a new upload's id
     * before its first piece, so a device that loses the connection or restarts can resume it.
     */
    async uploadInPieces(
      blob: Blob,
      name: string,
      session: string,
      options: { resume?: string; started?: (id: string) => Promise<void> | void } = {},
    ): Promise<string> {
      const piece = Math.max(1, Math.min(known?.limits?.chunk_bytes ?? PIECE_BYTES, PIECE_BYTES));
      const status = async (id: string) =>
        (await read(await send(`/uploads/${encodeURIComponent(id)}`, { method: "GET" }))) as UploadStatus;
      let upload: UploadStatus | null = null;
      if (options.resume) {
        try {
          upload = await status(options.resume);
          // Another file under the same id, or one for another session, is not this one.
          if (upload.size !== blob.size || upload.session !== session) upload = null;
        } catch (error) {
          if (!(error instanceof TransportError) || error.code !== "not_found") throw error;
        }
      }
      if (!upload) {
        upload = (await read(await send("/uploads", json({ name, size: blob.size, session })))) as UploadStatus;
        await options.started?.(upload.id);
      }
      while (!upload.complete) {
        if (upload.offset >= blob.size) upload = await status(upload.id);
        if (upload.complete) break;
        if (upload.offset >= blob.size) throw new TransportError("failed", `${name} did not arrive whole.`);
        try {
          const response = await send(
            `/uploads/${encodeURIComponent(upload.id)}`,
            {
              method: "PATCH",
              headers: {
                "Content-Type": "application/offset+octet-stream",
                "X-Agent-Client": "1",
                "Upload-Offset": String(upload.offset),
              },
              body: blob.slice(upload.offset, Math.min(blob.size, upload.offset + piece)),
            },
            PIECE_TIMEOUT,
          );
          upload = (await read(response)) as UploadStatus;
        } catch (error) {
          // The computer has more or less of the file than this device thought: go on from where it ends there.
          if (error instanceof TransportError && error.code === "offset") upload = await status(upload.id);
          else throw error;
        }
      }
      if (!upload.path) throw new TransportError("failed", `The computer did not say where it keeps ${name}.`);
      return upload.path;
    },
  };
}

function safeLocalStorage() {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

export function messageFor(code: string, status: number, scope?: string) {
  switch (code) {
    case "scope":
      return scope
        ? `This device was paired without the permission "${SCOPE_TITLES[scope] ?? scope}". Pair it again from Agent with that permission.`
        : "This device was paired without the permission this needs. Pair it again from Agent with that permission.";
    case "revoked":
      return "This device's access was removed on the computer. Pair it again to continue.";
    case "expired":
      return "This pairing expired after 30 days without use. Pair the device again.";
    case "unpaired":
      return "This device is not paired with the computer.";
    case "origin":
      return "The computer refused a request from this address. Open the address the pairing link shows.";
    case "rate_limited":
      return "Too many attempts. Wait a minute and try again.";
    case "unknown_method":
      return "The computer does not offer this yet. Update Agent on the computer.";
    case "not_found":
      return "The computer no longer has this.";
    case "misdirected":
      return "The computer does not answer under this address. Add it to the addresses in Agent's client access settings.";
    case "too_large":
      return "The computer does not take a file this large.";
    default:
      return `The computer could not do this (${status || code}).`;
  }
}
