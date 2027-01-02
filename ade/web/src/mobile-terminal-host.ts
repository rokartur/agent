// The paired device's side of the computer's terminals (MOB-05): six calls of the client access table and one stream
// of a terminal's output, all under the scope `terminal:operate` (ade/host/src/mobile_terminal.rs,
// plans/ade-t3-evidence/mobile-terminal.md). A device names a session, a terminal, a size and what was typed. It
// never names a program, a folder or a variable: the computer starts its login shell in the session's folder.
import { byteLength, closingOf, isInterrupt, pieces, WRITE_BYTES } from "./mobile-terminal-input";
import { API, TransportError, bytesOfBase64, messageFor, type Transport } from "./mobile-transport";

/** The permission as the computer's pairing dialog names it. */
export const TERMINAL_PERMISSION = "Use terminals";

/** A terminal of this device, as the computer lists it. `folder` is the folder's name, not where it is. */
export type TerminalSummary = {
  terminal: string;
  session: string;
  label: string;
  folder: string;
  status: "running" | "exited";
  /** How the shell ended, once it has. */
  how: string | null;
  cols: number;
  rows: number;
  created: number;
  /** The count of output so far. */
  seq: number;
};
/** What the computer holds a device to. */
export type TerminalLimits = {
  terminals: number;
  write_bytes: number;
  cols: number;
  rows: number;
  kept_bytes: number;
  stream_ms: number;
  idle_ms: number;
};
export type TerminalList = { terminals: TerminalSummary[]; limits: TerminalLimits };
/** A stream's first word: where the terminal is, and whether this screen leads up to it. */
export type Hello = {
  terminal: string;
  status: "running" | "exited";
  how: string | null;
  cols: number;
  rows: number;
  seq: number;
  /** The screen clears first: what it shows does not lead up to `seq`. */
  reset: boolean;
};

type Calls = Pick<Transport, "call">;

/** This device's terminals of session `session`, oldest first, and the computer's limits. */
export const listTerminals = (transport: Calls, session: string) =>
  transport.call<TerminalList>("terminal_list", { id: session });
/** Starts the computer's login shell in the session's folder. */
export const openTerminal = (transport: Calls, session: string, cols: number, rows: number) =>
  transport.call<TerminalSummary>("terminal_open", { id: session, cols, rows });
export const writeTerminal = (transport: Calls, terminal: string, data: string) =>
  transport.call<null>("terminal_write", { terminal, data });
export const resizeTerminal = (transport: Calls, terminal: string, cols: number, rows: number) =>
  transport.call<null>("terminal_resize", { terminal, cols, rows });
/** Forgets the output the computer keeps for a device that comes back; every screen of the terminal clears. */
export const clearTerminal = (transport: Calls, terminal: string) =>
  transport.call<null>("terminal_clear", { terminal });
/** Ends the shell and what runs in it. */
export const closeTerminal = (transport: Calls, terminal: string) =>
  transport.call<null>("terminal_close", { terminal });

/** A grid the computer takes: whole numbers within T3 Code's bounds, and its 80 by 24 for a screen not measured. */
export function gridOf(cols: number | undefined, rows: number | undefined) {
  const within = (value: number | undefined, most: number, unmeasured: number) =>
    typeof value === "number" && Number.isFinite(value) ? Math.min(most, Math.max(1, Math.floor(value))) : unmeasured;
  return { cols: within(cols, 1000, 80), rows: within(rows, 500, 24) };
}

/**
 * Reads Server-Sent Events from text as it arrives. `event` hears each event's name and data; `comment` hears a line
 * that is only a sign of life.
 */
export function createEventParser(event: (name: string, data: string) => void, comment: () => void = () => {}) {
  let rest = "";
  let name = "";
  let data: string[] = [];
  return (chunk: string) => {
    const lines = (rest + chunk).split("\n");
    rest = lines.pop() ?? "";
    for (const raw of lines) {
      const line = raw.endsWith("\r") ? raw.slice(0, -1) : raw;
      if (line === "") {
        if (data.length > 0) event(name || "message", data.join("\n"));
        name = "";
        data = [];
      } else if (line.startsWith(":")) comment();
      else if (line.startsWith("event:")) name = line.slice(6).trim();
      else if (line.startsWith("data:")) data.push(line.slice(5).replace(/^ /, ""));
    }
  };
}

/** How a terminal's stream stands. */
export type Following =
  | { state: "connecting" }
  | { state: "live" }
  /** Lost for now: it tries again by itself. */
  | { state: "waiting"; problem: string }
  /** The computer said no, and will say it again until something changes there or here. */
  | { state: "refused"; error: TransportError }
  /** The terminal is gone on the computer. */
  | { state: "closed"; reason: string; message: string };

export type OutputHandlers = {
  hello(hello: Hello): void;
  /** What the program wrote, as the bytes it wrote. */
  output(bytes: Uint8Array): void;
  /** The screen clears: the kept output was cleared, or ran past this stream. */
  cleared(): void;
  /** The shell ended. Said again by every stream that follows, while the computer still shows the terminal. */
  exited(how: string): void;
  following(next: Following): void;
};

type Timers = {
  setTimeout: (run: () => void, after: number) => unknown;
  clearTimeout: (handle: unknown) => void;
};

export type FollowOptions = {
  terminal: string;
  handlers: OutputHandlers;
  origin?: string;
  fetch?: typeof fetch;
  /** The computer answered 401: the pairing ended, which the app's own connection finds out. */
  unauthorized?: () => void;
  timers?: Timers;
};

const BACKOFF = [500, 1000, 2000, 5000, 10_000];
/** Silence after which a stream counts as lost. The computer pings a quiet one every 15 s and ends each after 30. */
const SILENCE_MS = 40_000;
const LOST = "The connection to the terminal was lost. Trying again…";

/**
 * Follows terminal `terminal`'s output until `stop`. The computer ends every stream after half a minute and the
 * device asks again from the count it has seen, so a pairing that was revoked, a policy that changed or a session
 * that became private is noticed within that time even on a quiet terminal.
 */
export function followOutput(options: FollowOptions) {
  const { terminal, handlers } = options;
  const origin = options.origin ?? location.origin;
  const fetchImpl = options.fetch ?? ((...args: Parameters<typeof fetch>) => fetch(...args));
  const timers: Timers = options.timers ?? {
    setTimeout: (run, after) => setTimeout(run, after),
    clearTimeout: (handle) => clearTimeout(handle as ReturnType<typeof setTimeout>),
  };

  let seen: number | null = null;
  let attempt = 0;
  let stopped = false;
  /** Ended for good, or until `retry`. */
  let settled = false;
  let request: AbortController | null = null;
  let retryTimer: unknown;
  let silenceTimer: unknown;
  let state: Following["state"] | null = null;

  function tell(next: Following) {
    state = next.state;
    handlers.following(next);
  }

  function heard() {
    timers.clearTimeout(silenceTimer);
    silenceTimer = timers.setTimeout(() => request?.abort(), SILENCE_MS);
  }

  function later(problem: string) {
    if (stopped) return;
    tell({ state: "waiting", problem });
    const delay = BACKOFF[Math.min(attempt, BACKOFF.length - 1)]!;
    attempt++;
    timers.clearTimeout(retryTimer);
    retryTimer = timers.setTimeout(() => void connect(), delay);
  }

  function settle(next: Following) {
    settled = true;
    tell(next);
  }

  async function refusal(response: Response) {
    let body: { error?: { code?: string; message?: string; scope?: string } } = {};
    try {
      body = (await response.json()) as typeof body;
    } catch {
      // An answer without a body still has its status.
    }
    const code = body.error?.code ?? (response.status === 401 ? "unpaired" : "failed");
    const message = body.error?.message || messageFor(code, response.status, body.error?.scope);
    return new TransportError(code, message, response.status, body.error?.scope);
  }

  /** One event of the stream. Answers whether the stream goes on after it. */
  function take(name: string, text: string): "on" | "again" | "closed" {
    let data: Record<string, unknown>;
    try {
      data = JSON.parse(text) as Record<string, unknown>;
    } catch {
      return "on";
    }
    const seq = typeof data.seq === "number" ? data.seq : null;
    switch (name) {
      case "hello":
        if (seq === null) return "on";
        seen = seq;
        attempt = 0;
        handlers.hello(data as unknown as Hello);
        tell({ state: "live" });
        return "on";
      case "output": {
        if (seq === null || typeof data.data !== "string") return "on";
        let bytes: Uint8Array;
        try {
          bytes = new Uint8Array(bytesOfBase64(data.data));
        } catch {
          return "on";
        }
        seen = seq;
        handlers.output(bytes);
        return "on";
      }
      case "cleared":
        if (seq !== null) seen = seq;
        handlers.cleared();
        return "on";
      case "exited":
        handlers.exited(typeof data.how === "string" ? data.how : "");
        return "on";
      case "again":
        if (seq !== null) seen = seq;
        return "again";
      case "closed":
        settle({
          state: "closed",
          reason: typeof data.reason === "string" ? data.reason : "closed",
          message: typeof data.message === "string" ? data.message : "This terminal was closed.",
        });
        return "closed";
      default:
        // An event of a later contract.
        return "on";
    }
  }

  async function connect() {
    if (stopped || settled) return;
    timers.clearTimeout(retryTimer);
    const abort = new AbortController();
    request = abort;
    const mine = () => request === abort && !stopped;
    if (state === null) tell({ state: "connecting" });
    heard();
    // Set by the events as they are read. The cast keeps the type whole: the compiler does not see that change.
    let last = "on" as "on" | "again" | "closed";
    try {
      const after = seen === null ? "" : `?after=${seen}`;
      const response = await fetchImpl(`${origin}${API}/x/terminal/${terminal}/output${after}`, {
        method: "GET",
        credentials: "same-origin",
        cache: "no-store",
        headers: { Accept: "text/event-stream" },
        signal: abort.signal,
      });
      if (!mine()) return;
      if (!response.ok || !response.body) {
        timers.clearTimeout(silenceTimer);
        const error = await refusal(response);
        if (!mine()) return;
        if (response.status === 401) {
          settle({ state: "refused", error });
          options.unauthorized?.();
        } else if (response.status === 404) {
          settle({ state: "closed", reason: "gone", message: error.message });
        } else if (response.status === 403 || response.status === 400) {
          settle({ state: "refused", error });
        } else later(error.message);
        return;
      }
      const reader = response.body.getReader();
      const decoder = new TextDecoder();
      const parse = createEventParser((name, data) => {
        if (last === "on" && mine()) last = take(name, data);
      }, heard);
      while (last === "on") {
        const { done, value } = await reader.read();
        if (!mine()) return;
        if (done) break;
        heard();
        parse(decoder.decode(value, { stream: true }));
      }
      void reader.cancel().catch(() => {});
    } catch {
      if (!mine()) return;
    }
    timers.clearTimeout(silenceTimer);
    if (last === "closed") return;
    // The computer ended this stream for the next one: that is the stream working.
    if (last === "again") return void connect();
    later(LOST);
  }

  void connect();

  return {
    /** The count of output this device has seen. */
    seen: () => seen,
    /** Tries now instead of at the next step: the page came back to the front, or the network returned. */
    wake() {
      if (stopped || settled || state !== "waiting") return;
      request?.abort();
      attempt = 0;
      void connect();
    },
    /** Asks again after a refusal, when the person says so. */
    retry() {
      if (stopped || state === "closed") return;
      request?.abort();
      settled = false;
      attempt = 0;
      state = null;
      void connect();
    },
    stop() {
      stopped = true;
      timers.clearTimeout(retryTimer);
      timers.clearTimeout(silenceTimer);
      request?.abort();
      request = null;
    },
  };
}

type Job = { parts: string[]; sent: number; closing: string | null; alone: boolean };

/**
 * What is typed, sent one write at a time so that it arrives in the order typed. Keys typed while a write is on its
 * way share the next one. Ctrl+C and Ctrl+D go before everything that waits, and what waited is dropped, as in T3
 * Code. A write that fails takes what waits behind it along: the end of a command is never typed without its start.
 */
export function createTyping(options: {
  send: (data: string) => Promise<unknown>;
  failed: (error: unknown) => void;
  limit?: number;
}) {
  const limit = options.limit ?? WRITE_BYTES;
  let queue: Job[] = [];
  let flying: Job | null = null;
  let stopped = false;
  /** Raised by every interrupt and failure, so a write on its way knows the queue it belonged to is gone. */
  let generation = 0;

  function next() {
    if (stopped || flying) return;
    const job = queue[0];
    if (!job) return;
    const data = job.parts[job.sent]!;
    job.sent++;
    if (job.sent >= job.parts.length) queue.shift();
    flying = job;
    const mine = generation;
    options.send(data).then(
      () => {
        flying = null;
        next();
      },
      (error: unknown) => {
        flying = null;
        if (stopped) return;
        if (mine === generation) {
          generation++;
          queue = [];
        }
        options.failed(error);
        next();
      },
    );
  }

  return {
    type(data: string) {
      if (stopped || !data) return;
      if (isInterrupt(data)) {
        // A bracketed paste cut in the middle is ended first, in the same write, so the order holds.
        const cut = flying && flying.sent < flying.parts.length ? flying.closing : null;
        generation++;
        queue = [{ parts: [(cut ?? "") + data], sent: 0, closing: null, alone: true }];
        return next();
      }
      const parts = pieces(data, limit);
      const closing = closingOf(data);
      const last = queue.at(-1);
      const alone = parts.length > 1 || closing !== null;
      if (last && !last.alone && !alone && last.sent === 0 && byteLength(last.parts[0]!) + byteLength(data) <= limit) {
        last.parts[0] = last.parts[0]! + data;
      } else queue.push({ parts, sent: 0, closing, alone });
      next();
    },
    /** How many writes wait, the one on its way included. */
    waiting: () => queue.reduce((count, job) => count + job.parts.length - job.sent, 0) + (flying ? 1 : 0),
    stop() {
      stopped = true;
      queue = [];
    },
  };
}

/** What stands in place of the terminal when the computer refuses, and what the person can do about it. */
export type Problem = { title: string; detail: string; action: "pair" | "retry" | "none" };

export function problemOf(error: unknown, host: string): Problem {
  const said = error instanceof Error ? error.message : String(error);
  const code = error instanceof TransportError ? error.code : "";
  switch (code) {
    case "scope":
      return { title: "Terminal access unavailable", detail: said, action: "pair" };
    case "kind":
      return { title: "Terminal access unavailable", detail: said, action: "none" };
    case "unknown_method":
      return {
        title: "Terminal access unavailable",
        detail: `${host} does not offer terminals to a paired device. Open the terminal in Agent on the computer.`,
        action: "none",
      };
    case "policy":
      return { title: "Terminals are turned off", detail: said, action: "none" };
    case "insecure":
      return {
        title: "Terminals need an encrypted connection",
        detail: said || `Open ${host} through an https:// address, then open the terminal again.`,
        action: "none",
      };
    case "forbidden":
      return { title: "No terminal for this thread", detail: said, action: "retry" };
    case "not_found":
      return {
        title: "Terminal unavailable",
        // The computer answers for a private thread in the words of a missing one, and names it by its id. An Agent from
        // before the rename says "session".
        detail: /^no (thread|session) /.test(said)
          ? `This thread is not on ${host} any more, or it is private there.`
          : said,
        action: "retry",
      };
    case "busy":
      return { title: "No room for another terminal", detail: said, action: "retry" };
    case "network":
    case "timeout":
      return {
        title: `No connection to ${host}`,
        detail: "The terminal comes back when the connection does.",
        action: "retry",
      };
    default:
      return { title: "Terminal unavailable", detail: said, action: "retry" };
  }
}
