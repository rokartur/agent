// The device's link to the computer (MOB-01, MOB-02): pairing once, calls under /client/v1 with their errors, the
// event stream that brings the device online, and the end of a pairing the computer revoked. Fake host only.
import { describe, expect, it, vi } from "vitest";
import { createTransport, isNetworkError, type EventStream, type Me } from "./mobile-transport";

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

  it("tells when the computer wants to be asked again", async () => {
    const store = memory();
    store.setItem("agent-mobile:me", JSON.stringify(ME));
    const headers: Record<string, string> = { "Content-Type": "application/json", "Retry-After": "5" };
    const transport = createTransport({
      origin: "https://computer.test",
      memory: store,
      fetch: (async () =>
        new Response(JSON.stringify({ error: { code: "busy", message: "Busy." } }), {
          status: 409,
          headers,
        })) as unknown as typeof fetch,
      events: () => new FakeStream(),
    });
    await expect(transport.call("send_prompt", {})).rejects.toMatchObject({ code: "busy", retryAfter: 5 });
    delete headers["Retry-After"];
    await expect(transport.call("send_prompt", {})).rejects.toMatchObject({ code: "busy", retryAfter: 0 });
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

  it.each([200, 401])("ignores a late /me response (%i) from a previous connection", async (status) => {
    const store = memory();
    const stream = new FakeStream();
    const replies: ((response: Response) => void)[] = [];
    const transport = createTransport({
      origin: "https://computer.test",
      memory: store,
      fetch: (() => new Promise<Response>((resolve) => replies.push(resolve))) as unknown as typeof fetch,
      events: () => stream,
    });
    const latest = { ...ME, host: { ...ME.host, features: ["known-records"] } };
    try {
      transport.start();
      transport.wake();
      expect(replies).toHaveLength(2);
      replies[1]?.(json({ result: latest }));
      await settle();
      stream.send("hello", { ...latest, epoch: "current" });
      replies[0]?.(json(status === 200 ? { result: ME } : { error: { code: "expired" } }, status));
      await settle();
      expect(transport.connection.state).toBe("online");
      expect(transport.known).toEqual(latest);
      expect(store.getItem("agent-mobile:me")).toBe(JSON.stringify(latest));
      expect(stream.closed).toBe(false);
    } finally {
      transport.stop();
    }
  });

  it("clears the stored pairing on a 401 from the current connection attempt", async () => {
    const store = memory();
    store.setItem("agent-mobile:me", JSON.stringify(ME));
    const transport = createTransport({
      origin: "https://computer.test",
      memory: store,
      fetch: (async () => json({ error: { code: "expired" } }, 401)) as unknown as typeof fetch,
      events: () => new FakeStream(),
    });
    transport.start();
    await settle();
    transport.stop();
    expect(transport.connection).toEqual({ state: "unpaired", reason: "expired" });
    expect(transport.known).toBeNull();
    expect(store.getItem("agent-mobile:me")).toBeNull();
  });

  it("does not trust a stream that went quiet once the page is back in front", async () => {
    vi.useFakeTimers();
    try {
      const streams: FakeStream[] = [];
      const answers: (() => void)[] = [];
      let hold = false;
      const transport = createTransport({
        origin: "https://computer.test",
        memory: memory(),
        fetch: (async () => {
          if (hold) await new Promise<void>((resolve) => answers.push(resolve));
          return json({ result: ME });
        }) as unknown as typeof fetch,
        events: () => {
          const stream = new FakeStream();
          streams.push(stream);
          return stream;
        },
      });
      const wait = (ms: number) => vi.advanceTimersByTimeAsync(ms);
      const hello = () => streams.at(-1)?.send("hello", { ...ME, epoch: "epoch-1" });
      transport.start();
      await wait(0);
      hello();
      // Heard a moment ago, and it goes on being heard: the stream stays.
      await wait(14_000);
      transport.wake();
      await wait(1_000);
      streams[0]?.send("ping", {});
      await wait(30_000);
      expect(streams).toHaveLength(1);
      expect(transport.connection.state).toBe("online");
      // Longer than a ping may take: a new stream at once, and one only, though the page wakes twice.
      hold = true;
      transport.wake();
      transport.wake();
      expect(streams[0]?.closed).toBe(true);
      expect(transport.connection.state).toBe("connecting");
      await wait(0);
      for (const answer of answers) answer();
      hold = false;
      await wait(0);
      expect(streams).toHaveLength(2);
      hello();
      // The network changed just after a ping: the next one is due soon and does not come.
      await wait(5_000);
      transport.wake();
      await wait(14_999);
      expect(streams).toHaveLength(2);
      await wait(1);
      expect(streams).toHaveLength(3);
      hello();
      expect(transport.connection.state).toBe("online");
      transport.stop();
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
