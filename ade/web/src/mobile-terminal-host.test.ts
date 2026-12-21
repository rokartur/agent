// The paired device's side of the terminal contract (MOB-05, plans/ade-t3-evidence/mobile-terminal.md): the six
// calls, the output stream with its ways of ending and coming back, the order of what is typed, and what a refusal
// reads as. The computer here is a `fetch` the test answers.
import { describe, expect, test, vi } from "vitest";
import {
  clearTerminal,
  closeTerminal,
  createEventParser,
  createTyping,
  followOutput,
  gridOf,
  listTerminals,
  openTerminal,
  problemOf,
  resizeTerminal,
  writeTerminal,
  type Following,
} from "./mobile-terminal-host";
import { routeOf } from "./mobile-ipc";
import { TransportError } from "./mobile-transport";

const ESC = "\u001b";
const ID = "0123456789abcdef0123456789abcdef";
const ORIGIN = "https://computer.test";
const HELLO = { terminal: ID, status: "running", how: null, cols: 80, rows: 24, seq: 0, reset: true };
const base64 = (text: string) => btoa(String.fromCharCode(...new TextEncoder().encode(text)));
const tick = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

describe("the calls", () => {
  test("send the contract's parameters and nothing else", async () => {
    const calls: [string, unknown][] = [];
    const transport = {
      call: <T>(method: string, params: unknown) => {
        calls.push([method, params]);
        return Promise.resolve(null as T);
      },
    };
    await listTerminals(transport, "session-1");
    await openTerminal(transport, "session-1", 61, 30);
    await writeTerminal(transport, ID, "ls\r");
    await resizeTerminal(transport, ID, 100, 40);
    await clearTerminal(transport, ID);
    await closeTerminal(transport, ID);
    expect(calls).toEqual([
      ["terminal_list", { id: "session-1" }],
      ["terminal_open", { id: "session-1", cols: 61, rows: 30 }],
      ["terminal_write", { terminal: ID, data: "ls\r" }],
      ["terminal_resize", { terminal: ID, cols: 100, rows: 40 }],
      ["terminal_clear", { terminal: ID }],
      ["terminal_close", { terminal: ID }],
    ]);
  });

  test("are the only way to a terminal: the window's own calls, which name a program and a folder, stay there", () => {
    for (const command of ["term_open", "term_write", "term_resize", "term_close"]) {
      expect(routeOf(command), command).toEqual({ kind: "never" });
    }
  });

  test("ask for a grid the computer takes: whole numbers within its bounds, 80 by 24 when unmeasured", () => {
    expect(gridOf(61.9, 30.2)).toEqual({ cols: 61, rows: 30 });
    expect(gridOf(0, 0)).toEqual({ cols: 1, rows: 1 });
    expect(gridOf(5000, 900)).toEqual({ cols: 1000, rows: 500 });
    expect(gridOf(Number.NaN, undefined)).toEqual({ cols: 80, rows: 24 });
  });
});

describe("the event parser", () => {
  const parsed = (chunks: string[]) => {
    const events: [string, string][] = [];
    let comments = 0;
    const parser = createEventParser(
      (name, data) => events.push([name, data]),
      () => comments++,
    );
    for (const chunk of chunks) parser(chunk);
    return { events, comments };
  };

  test("reads events whole, however the network cuts them", () => {
    const text = 'event: hello\ndata: {"seq":0}\n\nevent: output\ndata: {"seq":2}\n\n';
    for (let cut = 1; cut < text.length; cut++) {
      expect(parsed([text.slice(0, cut), text.slice(cut)]).events, `cut at ${cut}`).toEqual([
        ["hello", '{"seq":0}'],
        ["output", '{"seq":2}'],
      ]);
    }
  });

  test("counts a ping, which is a comment, and makes no event of it", () => {
    expect(parsed([": ping\n\n", "event: again\ndata: {}\n\n"])).toEqual({ events: [["again", "{}"]], comments: 1 });
  });

  test("takes carriage returns, more than one data line, and an event without a name", () => {
    expect(parsed(["event: a\r\ndata: 1\r\n\r\n", "data: x\ndata: y\n\n"]).events).toEqual([
      ["a", "1"],
      ["message", "x\ny"],
    ]);
  });

  test("makes no event of an end without data", () => {
    expect(parsed(["event: lonely\n\n", "\n\n"]).events).toEqual([]);
  });
});

/** A computer that answers each request with what the test queued for it. */
function computer() {
  type Body = ReturnType<typeof body>;
  const requests: { url: string; init: RequestInit }[] = [];
  const answers: ((signal: AbortSignal | null) => Response | Promise<Response>)[] = [];
  function body() {
    let controller!: ReadableStreamDefaultController<Uint8Array>;
    const stream = new ReadableStream<Uint8Array>({
      start(given) {
        controller = given;
      },
    });
    const encoder = new TextEncoder();
    let open = true;
    return {
      response: new Response(stream, { status: 200, headers: { "Content-Type": "text/event-stream" } }),
      say(event: string, data: unknown) {
        controller.enqueue(encoder.encode(`event: ${event}\ndata: ${JSON.stringify(data)}\n\n`));
      },
      raw(text: string) {
        controller.enqueue(encoder.encode(text));
      },
      end() {
        if (open) controller.close();
        open = false;
      },
      fail() {
        if (open) controller.error(new TypeError("connection reset"));
        open = false;
      },
    };
  }
  return {
    requests,
    /** The next request gets a stream the test writes to. */
    stream(): Body {
      const next = body();
      answers.push((signal) => {
        // An aborted fetch ends its body with an error, as a browser's does.
        signal?.addEventListener("abort", () => next.fail());
        return next.response;
      });
      return next;
    },
    /** The next request is refused with the computer's error body. */
    refuse(status: number, code: string, message: string, scope?: string) {
      answers.push(
        () =>
          new Response(JSON.stringify({ error: { code, message, ...(scope ? { scope } : {}) } }), {
            status,
            headers: { "Content-Type": "application/json" },
          }),
      );
    },
    /** The next request finds no computer. */
    unreachable() {
      answers.push(() => Promise.reject(new TypeError("Failed to fetch")));
    },
    fetch: ((input: RequestInfo | URL, init: RequestInit = {}) => {
      requests.push({ url: String(input), init });
      const answer = answers.shift();
      if (!answer) return Promise.reject(new TypeError("The test queued no answer for this request."));
      return Promise.resolve(answer(init.signal ?? null));
    }) as typeof fetch,
  };
}

/** Timers the test moves by hand. */
function clock() {
  let now = 0;
  let next = 1;
  const pending = new Map<number, { at: number; run: () => void }>();
  return {
    timers: {
      setTimeout: (run: () => void, after: number) => {
        const id = next++;
        pending.set(id, { at: now + after, run });
        return id;
      },
      clearTimeout: (id: unknown) => {
        pending.delete(id as number);
      },
    },
    /** How long from now each timer runs, soonest first. */
    waits: () => [...pending.values()].map((timer) => timer.at - now).sort((a, b) => a - b),
    advance(by: number) {
      now += by;
      const due = Array.from(pending).filter(([, timer]) => timer.at <= now);
      for (const [id, timer] of due) {
        if (!pending.has(id)) continue;
        pending.delete(id);
        timer.run();
      }
    },
  };
}

function follow(net: ReturnType<typeof computer>, time = clock()) {
  const log: unknown[] = [];
  const states: Following[] = [];
  const decoder = new TextDecoder();
  const following = followOutput({
    terminal: ID,
    origin: ORIGIN,
    fetch: net.fetch,
    timers: time.timers,
    unauthorized: () => log.push("unauthorized"),
    handlers: {
      hello: (hello) => log.push(["hello", hello.seq, hello.reset, hello.status]),
      output: (bytes) => log.push(["output", decoder.decode(bytes)]),
      cleared: () => log.push("cleared"),
      exited: (how) => log.push(["exited", how]),
      following: (next) => states.push(next),
    },
  });
  return { log, states, following, time };
}

const state = (states: Following[]) => states.at(-1)?.state;

describe("the output stream", () => {
  test("asks for the terminal's output with the pairing's cookie and shows what the program writes", async () => {
    const net = computer();
    const stream = net.stream();
    const { log, states, following } = follow(net);
    expect(states).toEqual([{ state: "connecting" }]);
    stream.say("hello", HELLO);
    stream.say("output", { seq: 2, data: base64("hi") });
    stream.say("cleared", { seq: 3 });
    stream.say("output", { seq: 9, data: base64("zażółć") });
    stream.say("exited", { seq: 9, how: "Exited with code 0." });
    await vi.waitFor(() => expect(log).toHaveLength(5));
    expect(log).toEqual([
      ["hello", 0, true, "running"],
      ["output", "hi"],
      "cleared",
      ["output", "zażółć"],
      ["exited", "Exited with code 0."],
    ]);
    expect(states).toEqual([{ state: "connecting" }, { state: "live" }]);
    expect(net.requests).toHaveLength(1);
    expect(net.requests[0]!.url).toBe(`${ORIGIN}/client/v1/x/terminal/${ID}/output`);
    expect(net.requests[0]!.init).toMatchObject({ method: "GET", credentials: "same-origin", cache: "no-store" });
    expect(following.seen()).toBe(9);
    following.stop();
  });

  test("comes again at once, from the count it has seen, when the computer ends a stream for the next one", async () => {
    const net = computer();
    const first = net.stream();
    const second = net.stream();
    const { log, states, following, time } = follow(net);
    first.say("hello", HELLO);
    first.say("output", { seq: 2, data: base64("hi") });
    first.say("again", { seq: 2 });
    first.end();
    await vi.waitFor(() => expect(net.requests).toHaveLength(2));
    expect(net.requests[1]!.url).toBe(`${ORIGIN}/client/v1/x/terminal/${ID}/output?after=2`);
    second.say("hello", { ...HELLO, seq: 2, reset: false });
    second.say("output", { seq: 3, data: base64("!") });
    await vi.waitFor(() => expect(log).toHaveLength(4));
    expect(log).toEqual([
      ["hello", 0, true, "running"],
      ["output", "hi"],
      ["hello", 2, false, "running"],
      ["output", "!"],
    ]);
    // Coming again is the stream working: the screen never says it is waiting.
    expect(states.map((each) => each.state)).toEqual(["connecting", "live", "live"]);
    expect(time.waits().filter((wait) => wait < 30_000)).toEqual([]);
    following.stop();
  });

  test("tries again by itself, a little later each time, when the connection breaks", async () => {
    const net = computer();
    const first = net.stream();
    const { log, states, following, time } = follow(net);
    first.say("hello", HELLO);
    first.say("output", { seq: 5, data: base64("hello") });
    await vi.waitFor(() => expect(log).toHaveLength(2));
    first.fail();
    await vi.waitFor(() => expect(time.waits()).toEqual([500]));
    expect(states.at(-1)).toEqual({
      state: "waiting",
      problem: "The connection to the terminal was lost. Trying again…",
    });
    expect(net.requests).toHaveLength(1);
    net.unreachable();
    time.advance(499);
    await tick();
    expect(net.requests).toHaveLength(1);
    time.advance(1);
    await vi.waitFor(() => expect(net.requests).toHaveLength(2));
    expect(net.requests[1]!.url).toBe(`${ORIGIN}/client/v1/x/terminal/${ID}/output?after=5`);
    await vi.waitFor(() => expect(time.waits()).toEqual([1000]));
    net.refuse(503, "unavailable", "The computer is busy.");
    time.advance(1000);
    await vi.waitFor(() => expect(net.requests).toHaveLength(3));
    await vi.waitFor(() => expect(time.waits()).toEqual([2000]));
    expect(states.at(-1)).toEqual({ state: "waiting", problem: "The computer is busy." });
    // A stream that says hello starts the count over.
    const back = net.stream();
    time.advance(2000);
    await vi.waitFor(() => expect(net.requests).toHaveLength(4));
    back.say("hello", { ...HELLO, seq: 5, reset: false });
    await vi.waitFor(() => expect(state(states)).toBe("live"));
    back.fail();
    await vi.waitFor(() => expect(time.waits()).toEqual([500]));
    following.stop();
    expect(time.waits()).toEqual([]);
  });

  test("a stream that ends without a last word is a broken one", async () => {
    const net = computer();
    const first = net.stream();
    const { states, following } = follow(net);
    first.say("hello", HELLO);
    first.end();
    await vi.waitFor(() => expect(state(states)).toBe("waiting"));
    following.stop();
  });

  test("ends for good when the terminal went, with the computer's reason", async () => {
    const net = computer();
    const stream = net.stream();
    const { states, following, time } = follow(net);
    stream.say("hello", HELLO);
    stream.say("closed", {
      reason: "revoked",
      message: "This device's access was removed on the computer, and its terminals ended with it.",
    });
    stream.end();
    await vi.waitFor(() => expect(state(states)).toBe("closed"));
    expect(states.at(-1)).toEqual({
      state: "closed",
      reason: "revoked",
      message: "This device's access was removed on the computer, and its terminals ended with it.",
    });
    time.advance(60_000);
    await tick();
    expect(net.requests).toHaveLength(1);
    following.wake();
    await tick();
    expect(net.requests).toHaveLength(1);
  });

  test("a terminal the computer no longer has is closed, not an error to retry", async () => {
    const net = computer();
    net.refuse(404, "not_found", "This terminal is not open on the computer any more.");
    const { states, time } = follow(net);
    await vi.waitFor(() => expect(state(states)).toBe("closed"));
    expect(states.at(-1)).toEqual({
      state: "closed",
      reason: "gone",
      message: "This terminal is not open on the computer any more.",
    });
    time.advance(60_000);
    await tick();
    expect(net.requests).toHaveLength(1);
  });

  test("tells the app when the pairing ended, and asks nothing more", async () => {
    const net = computer();
    net.refuse(401, "revoked", "The computer removed this device.");
    const { log, states, time } = follow(net);
    await vi.waitFor(() => expect(log).toEqual(["unauthorized"]));
    expect(state(states)).toBe("refused");
    time.advance(60_000);
    await tick();
    expect(net.requests).toHaveLength(1);
  });

  test.each([
    ["scope", 'This device was paired without the permission "Use terminals".'],
    ["policy", "Your organization does not allow terminals through client access on this computer."],
    ["insecure", "Terminals need an encrypted connection."],
    ["kind", "Terminals are for a paired device."],
    ["forbidden", "This project is not trusted on the computer."],
  ])("stops at a refusal the computer will repeat (%s), until the person asks again", async (code, message) => {
    const net = computer();
    net.refuse(403, code, message, code === "scope" ? "terminal:operate" : undefined);
    const { states, following, time } = follow(net);
    await vi.waitFor(() => expect(state(states)).toBe("refused"));
    const last = states.at(-1) as Extract<Following, { state: "refused" }>;
    expect(last.error).toBeInstanceOf(TransportError);
    expect([last.error.code, last.error.status, last.error.message]).toEqual([code, 403, message]);
    time.advance(60_000);
    await tick();
    following.wake();
    await tick();
    expect(net.requests).toHaveLength(1);
    const stream = net.stream();
    following.retry();
    await vi.waitFor(() => expect(net.requests).toHaveLength(2));
    stream.say("hello", HELLO);
    await vi.waitFor(() => expect(state(states)).toBe("live"));
    following.stop();
  });

  test("waits out a limit and an unready computer by itself", async () => {
    const net = computer();
    net.refuse(429, "rate_limited", "This device shows this terminal twice already.");
    const { states, following, time } = follow(net);
    await vi.waitFor(() => expect(state(states)).toBe("waiting"));
    expect(states.at(-1)).toEqual({ state: "waiting", problem: "This device shows this terminal twice already." });
    const stream = net.stream();
    time.advance(500);
    await vi.waitFor(() => expect(net.requests).toHaveLength(2));
    stream.say("hello", HELLO);
    await vi.waitFor(() => expect(state(states)).toBe("live"));
    following.stop();
  });

  test("tries now when the page comes back, instead of at the next step", async () => {
    const net = computer();
    net.unreachable();
    const { states, following, time } = follow(net);
    await vi.waitFor(() => expect(state(states)).toBe("waiting"));
    net.stream();
    following.wake();
    await vi.waitFor(() => expect(net.requests).toHaveLength(2));
    // The step it was waiting for does not ask a third time.
    time.advance(10_000);
    await tick();
    expect(net.requests).toHaveLength(2);
    following.stop();
  });

  test("takes a stream that says nothing for 40 seconds as lost, and a ping as a sign of life", async () => {
    const net = computer();
    const quiet = net.stream();
    const { states, following, time } = follow(net);
    quiet.say("hello", HELLO);
    await vi.waitFor(() => expect(state(states)).toBe("live"));
    expect(time.waits()).toEqual([40_000]);
    time.advance(30_000);
    expect(time.waits()).toEqual([10_000]);
    quiet.raw(": ping\n\n");
    await vi.waitFor(() => expect(time.waits()).toEqual([40_000]));
    time.advance(30_000);
    await tick();
    expect(state(states)).toBe("live");
    time.advance(10_000);
    await vi.waitFor(() => expect(state(states)).toBe("waiting"));
    expect(net.requests[0]!.init.signal?.aborted).toBe(true);
    following.stop();
  });

  test("skips an event it cannot read and goes on", async () => {
    const net = computer();
    const stream = net.stream();
    const { log, following } = follow(net);
    stream.say("hello", HELLO);
    stream.raw("event: output\ndata: {not json\n\n");
    stream.raw('event: output\ndata: {"seq":4,"data":"***"}\n\n');
    stream.raw('event: later\ndata: {"new":true}\n\n');
    stream.say("output", { seq: 2, data: base64("ok") });
    await vi.waitFor(() => expect(log).toHaveLength(2));
    expect(log.at(-1)).toEqual(["output", "ok"]);
    expect(following.seen()).toBe(2);
    following.stop();
  });

  test("hears nothing after it is stopped, and lets the request go", async () => {
    const net = computer();
    const stream = net.stream();
    const { log, states, following, time } = follow(net);
    stream.say("hello", HELLO);
    await vi.waitFor(() => expect(log).toHaveLength(1));
    following.stop();
    expect(net.requests[0]!.init.signal?.aborted).toBe(true);
    await tick();
    time.advance(60_000);
    await tick();
    expect(net.requests).toHaveLength(1);
    expect(log).toHaveLength(1);
    expect(state(states)).toBe("live");
  });
});

/** The computer's `terminal_write`, answered when the test says so. */
function wire() {
  const sent: string[] = [];
  const waiting: { resolve: () => void; reject: (error: unknown) => void }[] = [];
  return {
    sent,
    send: (data: string) =>
      new Promise<void>((resolve, reject) => {
        sent.push(data);
        waiting.push({ resolve, reject });
      }),
    async done() {
      waiting.shift()!.resolve();
      await tick();
    },
    async fail(error: unknown) {
      waiting.shift()!.reject(error);
      await tick();
    },
  };
}

describe("what is typed", () => {
  test("goes one write at a time, in order, and keys typed meanwhile share the next write", async () => {
    const net = wire();
    const typing = createTyping({ send: net.send, failed: () => {} });
    typing.type("l");
    typing.type("s");
    typing.type("\r");
    expect(net.sent).toEqual(["l"]);
    await net.done();
    expect(net.sent).toEqual(["l", "s\r"]);
    await net.done();
    expect(net.sent).toEqual(["l", "s\r"]);
    expect(typing.waiting()).toBe(0);
  });

  test("sends a long paste in pieces, with what was typed after it behind", async () => {
    const net = wire();
    const typing = createTyping({ send: net.send, failed: () => {}, limit: 8 });
    typing.type("0123456789abcdefghij");
    typing.type("x");
    typing.type("y");
    expect(net.sent).toEqual(["01234567"]);
    await net.done();
    await net.done();
    await net.done();
    expect(net.sent).toEqual(["01234567", "89abcdef", "ghij", "xy"]);
  });

  test("lets Ctrl+C past everything that waits, and drops what waited", async () => {
    const net = wire();
    const typing = createTyping({ send: net.send, failed: () => {} });
    typing.type("sleep 100\r");
    typing.type("echo later\r");
    typing.type("\u0003");
    typing.type("ls\r");
    expect(net.sent).toEqual(["sleep 100\r"]);
    await net.done();
    expect(net.sent).toEqual(["sleep 100\r", "\u0003"]);
    await net.done();
    expect(net.sent).toEqual(["sleep 100\r", "\u0003", "ls\r"]);
  });

  test("ends a bracketed paste it cuts short, so the program is not left inside it", async () => {
    const net = wire();
    const typing = createTyping({ send: net.send, failed: () => {}, limit: 12 });
    typing.type(`${ESC}[200~0123456789abcdefghij${ESC}[201~`);
    expect(net.sent).toEqual([`${ESC}[200~012345`]);
    typing.type("\u0004");
    await net.done();
    expect(net.sent).toEqual([`${ESC}[200~012345`, `${ESC}[201~\u0004`]);
    await net.done();
    expect(net.sent).toHaveLength(2);
  });

  test("adds no end to a paste that went whole, nor to one that never started", async () => {
    const net = wire();
    const typing = createTyping({ send: net.send, failed: () => {}, limit: 64 });
    typing.type(`${ESC}[200~whole${ESC}[201~`);
    typing.type(`${ESC}[200~never${ESC}[201~`);
    typing.type("\u0003");
    await net.done();
    expect(net.sent).toEqual([`${ESC}[200~whole${ESC}[201~`, "\u0003"]);
  });

  test("drops what waits behind a write that failed, says so once, and types again afterwards", async () => {
    const net = wire();
    const failures: unknown[] = [];
    const typing = createTyping({ send: net.send, failed: (error) => failures.push(error) });
    typing.type("rm -rf build");
    typing.type("/\r");
    const lost = new TransportError("network", "No connection to Test computer.");
    await net.fail(lost);
    expect(failures).toEqual([lost]);
    expect(net.sent).toEqual(["rm -rf build"]);
    expect(typing.waiting()).toBe(0);
    typing.type("ls\r");
    expect(net.sent).toEqual(["rm -rf build", "ls\r"]);
  });

  test("sends nothing once it is stopped", async () => {
    const net = wire();
    const failures: unknown[] = [];
    const typing = createTyping({ send: net.send, failed: (error) => failures.push(error) });
    typing.type("a");
    typing.type("b");
    typing.stop();
    await net.fail(new Error("the page left"));
    typing.type("c");
    await tick();
    expect(net.sent).toEqual(["a"]);
    expect(failures).toEqual([]);
  });

  test("types nothing for nothing", () => {
    const net = wire();
    const typing = createTyping({ send: net.send, failed: () => {} });
    typing.type("");
    expect(net.sent).toEqual([]);
  });
});

describe("what a refusal reads as", () => {
  const read = (code: string, message: string, status = 403) =>
    problemOf(new TransportError(code, message, status), "Test computer");

  test("a pairing without the permission is sent to pair again", () => {
    expect(read("scope", 'This device was paired without the permission "Use terminals".')).toEqual({
      title: "Terminal access unavailable",
      detail: 'This device was paired without the permission "Use terminals".',
      action: "pair",
    });
  });

  test("what the owner or the organization turned off offers nothing to press", () => {
    expect(
      read("policy", "Your organization does not allow terminals through client access on this computer."),
    ).toEqual({
      title: "Terminals are turned off",
      detail: "Your organization does not allow terminals through client access on this computer.",
      action: "none",
    });
    expect(read("insecure", "").action).toBe("none");
    expect(read("insecure", "").title).toBe("Terminals need an encrypted connection");
    expect(read("insecure", "").detail).toContain("https://");
    expect(read("kind", "Terminals are for a paired device.").action).toBe("none");
    expect(read("unknown_method", "", 404)).toEqual({
      title: "Terminal access unavailable",
      detail: "Test computer does not offer terminals to a paired device. Open the terminal in Agent on the computer.",
      action: "none",
    });
  });

  test("a session that may not have a terminal says why, and can be asked again", () => {
    expect(read("forbidden", "This project is not trusted on the computer. Trust it in Agent there.")).toEqual({
      title: "No terminal for this session",
      detail: "This project is not trusted on the computer. Trust it in Agent there.",
      action: "retry",
    });
  });

  test("a session the computer does not show is not named by its id", () => {
    const problem = read("not_found", "no session 0f3a9c", 404);
    expect(problem.title).toBe("Terminal unavailable");
    expect(problem.detail).toBe("This session is not on Test computer any more, or it is private there.");
    expect(read("not_found", "This terminal is not open on the computer any more.", 404).detail).toBe(
      "This terminal is not open on the computer any more.",
    );
  });

  test("limits, a shell that did not start and a lost connection can be tried again", () => {
    expect(read("busy", "This device has 4 terminals running, the most a device may have.", 409)).toEqual({
      title: "No room for another terminal",
      detail: "This device has 4 terminals running, the most a device may have.",
      action: "retry",
    });
    expect(read("unavailable", "The computer could not start a shell: no pty", 503)).toEqual({
      title: "Terminal unavailable",
      detail: "The computer could not start a shell: no pty",
      action: "retry",
    });
    expect(read("rate_limited", "Too many.", 429).action).toBe("retry");
    expect(problemOf(new TransportError("network", "No connection to Test computer."), "Test computer")).toEqual({
      title: "No connection to Test computer",
      detail: "The terminal comes back when the connection does.",
      action: "retry",
    });
  });

  test("anything else is shown as it was said", () => {
    expect(problemOf(new Error("boom"), "Test computer")).toEqual({
      title: "Terminal unavailable",
      detail: "boom",
      action: "retry",
    });
    expect(problemOf("plain words", "Test computer").detail).toBe("plain words");
  });
});
