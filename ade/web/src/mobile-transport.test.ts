// The device's link to the computer (MOB-01, MOB-02): pairing once, calls under /client/v1 with their errors, the
// event stream that brings the device online, and the end of a pairing the computer revoked. Fake host only.
import { describe, expect, it, vi } from "vitest";
import { createTransport, isNetworkError, offers, TransportError, type EventStream, type Me } from "./mobile-transport";

const ME: Me = {
  client: { id: "client-1", label: "Test phone", scopes: ["orchestration:read"], created: 1, last_seen: 1, expires: 0 },
  host: { id: "host-1", name: "Test computer", version: "0.0.0-test" },
};

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json" } });

class FakeStream implements EventStream {
  readyState = 1;
  onerror: ((event: Event) => void) | null = null;
  closed = false;
  readonly listeners = new Map<string, ((event: MessageEvent<string>) => void)[]>();
  addEventListener(type: string, listener: (event: MessageEvent<string>) => void) {
    this.listeners.set(type, [...(this.listeners.get(type) ?? []), listener]);
  }
  send(type: string, data: unknown) {
    for (const listener of this.listeners.get(type) ?? [])
      listener({ data: JSON.stringify(data) } as MessageEvent<string>);
  }
  close() {
    this.closed = true;
  }
}

function memory() {
  const values = new Map<string, string>();
  return {
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => void values.set(key, value),
    removeItem: (key: string) => void values.delete(key),
    values,
  };
}

const settle = async () => {
  for (let round = 0; round < 10; round++) await new Promise((resolve) => setTimeout(resolve, 0));
};

describe("transport", () => {
  it("pairs once, keeps only the computer's answer, and sends the code nowhere else", async () => {
    const requests: { url: string; init: RequestInit }[] = [];
    const store = memory();
    const transport = createTransport({
      origin: "https://computer.test",
      memory: store,
      fetch: (async (url: string, init: RequestInit) => {
        requests.push({ url, init });
        return json({ result: ME });
      }) as unknown as typeof fetch,
      events: () => new FakeStream(),
    });
    expect(await transport.pair("one-time-code", "Test phone")).toEqual(ME);
    expect(requests).toHaveLength(1);
    expect(requests[0]?.url).toBe("https://computer.test/client/v1/pair");
    expect(JSON.parse(String(requests[0]?.init.body))).toEqual({ code: "one-time-code", label: "Test phone" });
    expect(requests[0]?.init).toMatchObject({ credentials: "same-origin", cache: "no-store" });
    expect([...store.values.values()].join("")).not.toContain("one-time-code");
    expect(transport.known).toEqual(ME);
  });

  it("turns the computer's errors into messages, and a lost connection into a network error", async () => {
    let answer: () => Response | Promise<Response> = () =>
      json(
        { error: { code: "scope", message: "Paired without orchestration:operate.", scope: "orchestration:operate" } },
        403,
      );
    const transport = createTransport({
      origin: "https://computer.test",
      memory: memory(),
      fetch: (async () => answer()) as unknown as typeof fetch,
      events: () => new FakeStream(),
    });
    await expect(transport.call("send_prompt", {})).rejects.toMatchObject({
      code: "scope",
      status: 403,
      scope: "orchestration:operate",
    });
    answer = () => {
      throw new TypeError("Failed to fetch");
    };
    const lost = await transport.call("sessions", {}).catch((error: unknown) => error);
    expect(isNetworkError(lost)).toBe(true);
    expect(String(lost)).toBe("No connection to the computer.");
    expect(lost).toBeInstanceOf(TransportError);
  });

  it("sends an attachment's name and session in headers", async () => {
    const seen: RequestInit[] = [];
    const transport = createTransport({
      origin: "https://computer.test",
      memory: memory(),
      fetch: (async (_: string, init: RequestInit) => {
        seen.push(init);
        return json({ result: "/attachments/x" });
      }) as unknown as typeof fetch,
      events: () => new FakeStream(),
    });
    expect(await transport.upload(new Blob(["fake"]), "plan ż.txt", "session-1")).toBe("/attachments/x");
    const headers = seen[0]?.headers as Record<string, string>;
    expect(new TextDecoder().decode(Uint8Array.from(atob(headers["X-Name-Base64"]!), (c) => c.charCodeAt(0)))).toBe(
      "plan ż.txt",
    );
    expect(headers["X-Agent-Session"]).toBe("session-1");
    expect(headers["X-Agent-Client"]).toBe("1");
  });

  it("comes online on the stream's hello and ends the pairing when the computer revokes it", async () => {
    const store = memory();
    store.setItem("agent-mobile:me", JSON.stringify(ME));
    const streams: FakeStream[] = [];
    const transport = createTransport({
      origin: "https://computer.test",
      memory: store,
      fetch: (async () => json({ result: ME })) as unknown as typeof fetch,
      events: (url) => {
        expect(url).toBe("https://computer.test/client/v1/events");
        const stream = new FakeStream();
        streams.push(stream);
        return stream;
      },
    });
    const updates: unknown[] = [];
    transport.on("updates", (data) => updates.push(data));
    transport.start();
    await settle();
    expect(transport.connection.state).toBe("connecting");
    streams[0]?.send("hello", { host: ME.host, client: ME.client, epoch: "epoch-1" });
    expect(transport.connection.state).toBe("online");
    streams[0]?.send("updates", [{ session: "s1", record: { seq: 1, event: { type: "turn_start" } } }]);
    expect(updates).toHaveLength(1);
    streams[0]?.send("revoked", {});
    expect(transport.connection).toEqual({ state: "unpaired", reason: "revoked" });
    expect(streams[0]?.closed).toBe(true);
    expect(store.getItem("agent-mobile:me")).toBeNull();
    transport.stop();
  });

  it("ends the pairing on a 401 with the computer's reason", async () => {
    const transport = createTransport({
      origin: "https://computer.test",
      memory: memory(),
      fetch: (async () =>
        json({ error: { code: "expired", message: "This pairing expired." } }, 401)) as unknown as typeof fetch,
      events: () => new FakeStream(),
    });
    await expect(transport.me()).rejects.toMatchObject({ code: "expired" });
    expect(transport.connection).toEqual({ state: "unpaired", reason: "expired" });
  });

  it("keeps the calls the computer offers this pairing, and takes one it does not list as not offered", async () => {
    const streams: FakeStream[] = [];
    const transport = createTransport({
      origin: "https://computer.test",
      memory: memory(),
      fetch: (async () => json({ result: ME })) as unknown as typeof fetch,
      events: () => {
        const stream = new FakeStream();
        streams.push(stream);
        return stream;
      },
    });
    transport.start();
    await settle();
    const limits = { json_bytes: 1_048_576, upload_bytes: 104_857_600, chunk_bytes: 4_194_304, idle_ms: 1 };
    streams[0]?.send("hello", { ...ME, methods: ["sessions", "session_records"], limits, epoch: "epoch-1" });
    expect(transport.known).toEqual({ ...ME, methods: ["sessions", "session_records"], limits });
    expect(offers(transport.known, "session_records")).toBe(true);
    expect(offers(transport.known, "terminal_open")).toBe(false);
    // A computer that does not list its calls is asked, and answers for itself.
    expect(offers(ME, "terminal_open")).toBe(true);
    transport.stop();
  });

  it("starts a new stream, waits, or ends the pairing as the computer's bye says", async () => {
    const streams: FakeStream[] = [];
    const transport = createTransport({
      origin: "https://computer.test",
      memory: memory(),
      fetch: (async () => json({ result: ME })) as unknown as typeof fetch,
      events: () => {
        const stream = new FakeStream();
        streams.push(stream);
        return stream;
      },
    });
    transport.start();
    await settle();
    streams[0]?.send("hello", { ...ME, epoch: "epoch-1" });
    // This device fell behind: a new stream at once, whose hello reads every open view again.
    streams[0]?.send("bye", { reason: "lagged" });
    await settle();
    expect(streams[0]?.closed).toBe(true);
    expect(streams).toHaveLength(2);
    streams[1]?.send("hello", { ...ME, epoch: "epoch-1" });
    expect(transport.connection.state).toBe("online");
    // Client access turned off on the computer: offline, saying why, and asked again later.
    streams[1]?.send("bye", { reason: "stopped" });
    expect(transport.connection).toMatchObject({
      state: "offline",
      problem: "Client access was turned off on Test computer.",
    });
    expect(streams[1]?.closed).toBe(true);
    transport.wake();
    await settle();
    streams[2]?.send("hello", { ...ME, epoch: "epoch-2" });
    expect(transport.connection.state).toBe("online");
    // The browser lost its network: offline at once, though the stream has not noticed.
    transport.lost();
    expect(transport.connection).toMatchObject({ state: "offline", problem: "This device has no network connection." });
    expect(streams[2]?.closed).toBe(true);
    transport.wake();
    await settle();
    streams[3]?.send("hello", { ...ME, epoch: "epoch-2" });
    expect(transport.connection.state).toBe("online");
    // Thirty days unused: the pairing is over.
    streams[3]?.send("bye", { reason: "expired" });
    expect(transport.connection).toEqual({ state: "unpaired", reason: "expired" });
    expect(transport.known).toBeNull();
    transport.stop();
  });

  it("waits for a change on the host longer than for a read, as the computer does", async () => {
    vi.useFakeTimers();
    try {
      const transport = createTransport({
        origin: "https://computer.test",
        memory: memory(),
        fetch: ((_url: string, { signal }: RequestInit) =>
          new Promise((_, reject) =>
            signal!.addEventListener("abort", () => reject(new Error("aborted"))),
          )) as unknown as typeof fetch,
        events: () => new FakeStream(),
      });
      const ended: string[] = [];
      for (const method of ["forge_list", "forge_act", "forge_issue_create"])
        transport.call(method, {}).catch((error: TransportError) => ended.push(`${method} ${error.code}`));
      await vi.advanceTimersByTimeAsync(170_000);
      expect(ended).toEqual(["forge_list timeout"]);
      await vi.advanceTimersByTimeAsync(10_000);
      expect(ended).toEqual(["forge_list timeout", "forge_act timeout", "forge_issue_create timeout"]);
    } finally {
      vi.useRealTimers();
    }
  });

  it("sends a file in pieces and resumes it where the computer says it ends", async () => {
    const server = uploadServer();
    const store = memory();
    // The computer's limit decides the piece: four bytes here.
    store.setItem("agent-mobile:me", JSON.stringify({ ...ME, limits: { ...LIMITS, chunk_bytes: 4 } }));
    const transport = createTransport({
      origin: "https://computer.test",
      memory: store,
      fetch: server.fetch,
      events: () => new FakeStream(),
    });
    const blob = new Blob(["0123456789"]);
    let started = "";
    server.dropAt = 4;
    const lost = await transport
      .uploadInPieces(blob, "log.txt", "session-1", { started: (id) => void (started = id) })
      .catch((error: unknown) => error);
    expect(isNetworkError(lost)).toBe(true);
    expect(started).toBe("upload-1");
    expect(server.files.get("upload-1")?.offset).toBe(4);
    await expect(transport.uploadInPieces(blob, "log.txt", "session-1", { resume: started })).resolves.toBe(
      "/blobs/log.txt",
    );
    expect(server.patches()).toEqual([
      ["upload-1", "0", 4],
      ["upload-1", "4", 4],
      ["upload-1", "4", 4],
      ["upload-1", "8", 2],
    ]);
    expect(server.requests.filter((request) => request.method !== "GET").every((request) => request.client)).toBe(true);
    expect(JSON.parse(server.requests[0]?.body ?? "{}")).toEqual({ name: "log.txt", size: 10, session: "session-1" });
  });

  it("starts a file again when the computer lost it, and goes on from where another piece left it", async () => {
    const server = uploadServer();
    const store = memory();
    store.setItem("agent-mobile:me", JSON.stringify({ ...ME, limits: { ...LIMITS, chunk_bytes: 4 } }));
    const transport = createTransport({
      origin: "https://computer.test",
      memory: store,
      fetch: server.fetch,
      events: () => new FakeStream(),
    });
    // Another tab already sent the first piece of the new upload.
    server.ahead = 4;
    await expect(
      transport.uploadInPieces(new Blob(["0123456789"]), "log.txt", "session-1", { resume: "gone" }),
    ).resolves.toBe("/blobs/log.txt");
    expect(server.patches()).toEqual([
      ["upload-1", "0", 4],
      ["upload-1", "4", 4],
      ["upload-1", "8", 2],
    ]);
    expect(server.requests.map((request) => `${request.method} ${request.path}`)).toEqual([
      "GET /uploads/gone",
      "POST /uploads",
      "PATCH /uploads/upload-1",
      "GET /uploads/upload-1",
      "PATCH /uploads/upload-1",
      "PATCH /uploads/upload-1",
    ]);
  });
});

const LIMITS = { json_bytes: 1_048_576, upload_bytes: 104_857_600, chunk_bytes: 4_194_304, idle_ms: 1 };

/** The computer's uploads as client access answers them: `POST uploads`, then `GET` and `PATCH uploads/<id>`. */
function uploadServer() {
  type File_ = { name: string; size: number; session: string; offset: number };
  const files = new Map<string, File_>();
  const requests: {
    method: string;
    path: string;
    offset: string | null;
    size: number;
    body: string;
    client: boolean;
  }[] = [];
  const status = (id: string) => {
    const file = files.get(id)!;
    const complete = file.offset === file.size;
    return {
      id,
      session: file.session,
      name: file.name,
      size: file.size,
      offset: file.offset,
      complete,
      path: complete ? `/blobs/${file.name}` : null,
    };
  };
  const server = {
    files,
    requests,
    /** The offset of a piece whose connection drops before the computer answers, once. */
    dropAt: -1,
    /** Bytes a new upload already has when it starts, as if another tab sent them. */
    ahead: 0,
    patches: () =>
      requests
        .filter((request) => request.method === "PATCH")
        .map((request) => [request.path.slice("/uploads/".length), request.offset, request.size]),
    fetch: (async (url: string, init: RequestInit = {}) => {
      const path = new URL(url).pathname.slice("/client/v1".length);
      const method = init.method ?? "GET";
      const headers = new Headers(init.headers);
      const piece = init.body instanceof Blob ? init.body : null;
      requests.push({
        method,
        path,
        offset: headers.get("Upload-Offset"),
        size: piece?.size ?? 0,
        body: typeof init.body === "string" ? init.body : "",
        client: headers.get("X-Agent-Client") === "1",
      });
      if (path === "/uploads" && method === "POST") {
        const { name, size, session } = JSON.parse(String(init.body)) as File_;
        const id = `upload-${files.size + 1}`;
        files.set(id, { name, size, session, offset: 0 });
        const answer = json({ result: status(id) });
        files.get(id)!.offset = server.ahead;
        return answer;
      }
      const id = path.slice("/uploads/".length);
      const file = files.get(id);
      if (!file) return json({ error: { code: "not_found", message: "This upload is not on this computer." } }, 404);
      if (method === "GET") return json({ result: status(id) });
      const offset = Number(headers.get("Upload-Offset"));
      if (offset === server.dropAt) {
        server.dropAt = -1;
        throw new TypeError("Failed to fetch");
      }
      if (offset !== file.offset) {
        return json(
          { error: { code: "offset", message: "The piece does not start where the file ends.", offset: file.offset } },
          409,
        );
      }
      file.offset += piece?.size ?? 0;
      return json({ result: status(id) });
    }) as unknown as typeof fetch,
  };
  return server;
}
