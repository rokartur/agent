// The paired device's IPC (MOB-01, MOB-02, MOB-04) and its privacy rules: a session whose server runs with
// `--no-session` leaves nothing on the device, not in IndexedDB, the queue, a draft or a kept file. Fake data only.
import { describe, expect, it, vi } from "vitest";
import { createMobileIpc, FLUSH_RETRY_MS, privateCommand, routeOf } from "./mobile-ipc";
import { createOffline, isOfflinePath } from "./mobile-offline";
import { memoryStore } from "./mobile-store";
import {
  DIAGNOSTICS,
  OPERATE,
  SOURCE_CONTROL,
  READ,
  TransportError,
  type Connection,
  type Me,
  type StreamEvents,
  type Transport,
} from "./mobile-transport";

const HOST = "host-test";
const me = (features: string[] = [], scopes = [READ, OPERATE]): Me => ({
  client: { id: "client-test", label: "Test phone · Test browser", scopes, created: 1, last_seen: 1, expires: 0 },
  host: { id: HOST, name: "Test computer", version: "0.0.0-test", features },
});

type Answers = Record<string, (args: Record<string, unknown>) => unknown>;

function fakeTransport(answers: Answers, known: Me = me()) {
  let connection: Connection = { state: "online", me: known, epoch: "epoch-1", since: 0 };
  const watchers = new Set<() => void>();
  const listeners = new Map<string, Set<(data: unknown) => void>>();
  const calls: { method: string; args: Record<string, unknown> }[] = [];
  const uploads: { name: string; session: string | undefined; size: number }[] = [];
  /** Files sent in pieces, by upload id, and where each try started. */
  const pieced = new Map<string, { offset: number; size: number }>();
  const tries: { id: string; from: number }[] = [];
  let breakAt = -1;
  const transport = {
    get connection() {
      return connection;
    },
    get known() {
      return known;
    },
    watch(watcher: () => void) {
      watchers.add(watcher);
      return () => void watchers.delete(watcher);
    },
    on(type: string, listener: (data: unknown) => void) {
      const group = listeners.get(type) ?? new Set();
      listeners.set(type, group);
      group.add(listener);
      return () => void group.delete(listener);
    },
    async call(method: string, args: Record<string, unknown>) {
      calls.push({ method, args });
      if (connection.state !== "online") throw new TransportError("network", "No connection.");
      const answer = answers[method];
      return answer ? answer(args) : null;
    },
    async upload(blob: Blob, name: string, session?: string) {
      if (connection.state !== "online") throw new TransportError("network", "No connection.");
      uploads.push({ name, session, size: blob.size });
      return `/attachments/${name}`;
    },
    async uploadInPieces(
      blob: Blob,
      name: string,
      session: string,
      options: { resume?: string; started?: (id: string) => Promise<void> | void } = {},
    ) {
      if (connection.state !== "online") throw new TransportError("network", "No connection.");
      let id = options.resume && pieced.has(options.resume) ? options.resume : "";
      if (!id) {
        id = `upload-${pieced.size + 1}`;
        pieced.set(id, { offset: 0, size: blob.size });
        await options.started?.(id);
      }
      const upload = pieced.get(id)!;
      tries.push({ id, from: upload.offset });
      while (upload.offset < upload.size) {
        if (upload.offset >= breakAt && breakAt >= 0) {
          breakAt = -1;
          throw new TransportError("network", "The connection dropped.");
        }
        upload.offset = Math.min(upload.size, upload.offset + 4);
      }
      uploads.push({ name, session, size: blob.size });
      return `/attachments/${name}`;
    },
  };
  return {
    transport: transport as unknown as Transport,
    calls,
    uploads,
    tries,
    /** The connection drops once a file in pieces reaches `bytes`. */
    breakAt(bytes: number) {
      breakAt = bytes;
    },
    disconnect() {
      connection = { state: "offline", me: known, since: 0, problem: "Test" };
      for (const watcher of watchers) watcher();
    },
    reconnect() {
      connection = { state: "online", me: known, epoch: "epoch-2", since: 0 };
      for (const watcher of watchers) watcher();
    },
    emit<K extends keyof StreamEvents>(type: K, data: StreamEvents[K]) {
      for (const listener of listeners.get(type) ?? []) listener(data);
    },
  };
}

function setup(answers: Answers = {}, known?: Me) {
  const fake = fakeTransport(answers, known);
  const store = memoryStore();
  const offline = createOffline(store);
  const ipc = createMobileIpc({ transport: fake.transport, offline, openUrl: () => {} });
  return { ...fake, store, offline, ipc };
}

/** Lets the device's background writes, which nothing awaits, finish. */
const settle = async () => {
  for (let round = 0; round < 20; round++) await new Promise((resolve) => setTimeout(resolve, 0));
};

/** Everything the device keeps, as text, to look for a word in it. */
async function kept(store: ReturnType<typeof memoryStore>) {
  const parts: string[] = [];
  for (const key of await store.keys("")) parts.push(key, JSON.stringify((await store.get(key))?.value));
  return parts.join("\n");
}

const PRIVATE = "session-private";
const PUBLIC = "session-public";
const transcript = (id: string, privateServer: boolean, text: string) => ({
  records: [
    { seq: 1, event: { type: "started", agent_session: `agent-${id}`, private: privateServer } },
    { seq: 2, event: { type: "user", text } },
  ],
  seen: 2,
  draft: "",
  draft_attachments: [],
  working: false,
  enter_sends: true,
});
const answers: Answers = {
  session_records: (args) =>
    args.id === PRIVATE
      ? transcript(PRIVATE, true, "private plan words")
      : transcript(String(args.id), false, "public words"),
  sessions: () => [
    {
      id: PUBLIC,
      title: "Public",
      project: "/fake/project",
      cwd: "/fake/project",
      folder: "~/project",
      branch: null,
      pristine: false,
      command: ["agent", "serve"],
    },
    {
      id: PRIVATE,
      title: "Private session",
      project: "/fake/project",
      cwd: "/fake/project",
      folder: "~/project",
      branch: null,
      pristine: false,
      command: ["agent", "serve", "--no-session"],
    },
  ],
  sidebar: () => ({
    groups: [
      {
        title: "project",
        kind: "project",
        rows: [
          { id: PUBLIC, title: "Public" },
          { id: PRIVATE, title: "Private session" },
        ],
      },
    ],
    notices: [],
  }),
};
const nameHeader = (name: string) => btoa(name);

describe("private sessions on the paired device", () => {
  it("keeps nothing of a conversation whose server started it private", async () => {
    const { ipc, store } = setup(answers);
    await ipc.invoke("session_records", { id: PRIVATE });
    await ipc.invoke("session_records", { id: PUBLIC });
    await settle();
    const all = await kept(store);
    expect(all).toContain("public words");
    expect(all).not.toContain("private plan words");
    expect(all).not.toContain(PRIVATE);
  });

  it("does not queue a private session's message offline, and says why", async () => {
    const { ipc, offline, ...fake } = setup(answers);
    await ipc.invoke("session_records", { id: PRIVATE });
    fake.disconnect();
    const sent = ipc.invoke("send_prompt", { id: PRIVATE, text: "private message words" });
    await expect(sent).rejects.toMatchObject({ code: "private" });
    expect(await offline.queued(HOST)).toEqual([]);
    expect(await offline.drafts(HOST)).toEqual([]);
  });

  it("keeps no offline draft of a private session", async () => {
    const { ipc, store, ...fake } = setup(answers);
    await ipc.invoke("session_records", { id: PRIVATE });
    fake.disconnect();
    await ipc.invoke("save_draft", { id: PRIVATE, draft: "private draft words", attachments: [] });
    await settle();
    expect(await kept(store)).not.toContain("private draft words");
  });

  it("refuses a private session's attachment before any upload, unless the computer keeps it in memory", async () => {
    const bytes = new TextEncoder().encode("private file words");
    const headers = { "name-base64": nameHeader("plan.txt"), "agent-session": PRIVATE };

    const strict = setup(answers);
    await strict.ipc.invoke("session_records", { id: PRIVATE });
    await expect(strict.ipc.invoke("save_attachment", bytes, { headers })).rejects.toMatchObject({ code: "private" });
    strict.disconnect();
    await expect(strict.ipc.invoke("save_attachment", bytes, { headers })).rejects.toMatchObject({ code: "private" });
    expect(strict.uploads).toEqual([]);
    expect((await strict.store.usage()).bytes).toBe(0);

    const memory = setup(answers, me(["private-attachments"]));
    await memory.ipc.invoke("session_records", { id: PRIVATE });
    await expect(memory.ipc.invoke("save_attachment", bytes, { headers })).resolves.toBe("/attachments/plan.txt");
    expect(memory.uploads).toEqual([{ name: "plan.txt", session: PRIVATE, size: bytes.length }]);
    memory.disconnect();
    await expect(memory.ipc.invoke("save_attachment", bytes, { headers })).rejects.toMatchObject({ code: "private" });
    expect((await memory.store.usage()).bytes).toBe(0);
  });

  it("keeps the session list without private sessions, while the live answer shows them", async () => {
    const { ipc, store, ...fake } = setup(answers);
    const live = (await ipc.invoke("sessions")) as { id: string }[];
    expect(live.map((info) => info.id)).toEqual([PUBLIC, PRIVATE]);
    await settle();
    fake.disconnect();
    const saved = (await ipc.invoke("sessions")) as { id: string }[];
    expect(saved.map((info) => info.id)).toEqual([PUBLIC]);
    expect(await kept(store)).not.toContain(PRIVATE);
  });

  it("asks which sessions are private before it keeps a list that names them", async () => {
    const { ipc, store, calls } = setup(answers);
    await ipc.invoke("sidebar", { view: { query: "" } });
    await settle();
    expect(calls.map((call) => call.method)).toContain("sessions");
    const all = await kept(store);
    expect(all).toContain(PUBLIC);
    expect(all).not.toContain(PRIVATE);
  });

  it("forgets what it kept of a session once it learns the session is private", async () => {
    const { ipc, store, offline, ...fake } = setup(answers);
    const id = "session-later";
    await ipc.invoke("session_records", { id });
    fake.disconnect();
    await ipc.invoke("save_draft", { id, draft: "later draft words", attachments: [] });
    await ipc.invoke("send_prompt", { id, text: "later queued words" });
    await settle();
    expect(await kept(store)).toContain("later queued words");
    fake.emit("updates", [{ session: id, record: { seq: 9, event: { type: "started", private: true } } }] as never);
    await settle();
    const all = await kept(store);
    expect(all).not.toContain("later draft words");
    expect(all).not.toContain("later queued words");
    expect(all).not.toContain("public words");
    expect(await offline.queued(HOST)).toEqual([]);
  });

  it("queues offline only for a session it knows keeps its data", async () => {
    const { ipc, offline, ...fake } = setup(answers);
    fake.disconnect();
    await expect(ipc.invoke("send_prompt", { id: "session-unknown", text: "unknown words" })).rejects.toMatchObject({
      code: "private",
    });
    expect(await offline.queued(HOST)).toEqual([]);
  });

  it("reads a private session's server as the computer's attach::private_command does", () => {
    expect(privateCommand(["agent", "serve", "--no-session"])).toBe(true);
    expect(privateCommand(["agent", "serve", "--ask", "--no-session", "--", "x"])).toBe(true);
    expect(privateCommand(["agent", "serve", "--", "--no-session"])).toBe(false);
    expect(privateCommand(["claude", "--no-session"])).toBe(false);
    expect(privateCommand(["agent", "serve"])).toBe(false);
    expect(privateCommand(undefined)).toBe(false);
  });
});

describe("the paired device's IPC", () => {
  it("refuses desktop-only commands without a request", async () => {
    const { ipc, calls } = setup(answers);
    for (const command of [
      "read_text_file",
      "write_text_file",
      "forge_settings",
      "settings_view",
      "launch",
      "made_up",
    ]) {
      expect(routeOf(command).kind).toBe("never");
      await expect(ipc.invoke(command, {})).rejects.toMatchObject({ code: "local_only" });
    }
    expect(calls).toEqual([]);
  });

  it("refuses a call the pairing's scopes leave out", async () => {
    const { ipc, calls } = setup(answers, me([], [READ]));
    await expect(ipc.invoke("send_prompt", { id: PUBLIC, text: "words" })).rejects.toMatchObject({
      code: "scope",
      scope: OPERATE,
    });
    expect(calls).toEqual([]);
  });

  it("writes to a repository's host only with source-control:write", async () => {
    const write = { id: PUBLIC, kind: "issues", number: 9, action: { type: "reopen" }, confirm: null };
    const operator = setup(answers, me([], [READ, OPERATE]));
    for (const [command, args] of [
      ["forge_act", write],
      ["forge_issue_create", { scope: { session: PUBLIC }, input: { title: "Bug", body: "" } }],
    ] as const)
      await expect(operator.ipc.invoke(command, args)).rejects.toMatchObject({ code: "scope", scope: SOURCE_CONTROL });
    expect(operator.calls).toEqual([]);
    expect(routeOf("forge_act")).toEqual({ kind: "remote", scope: SOURCE_CONTROL });
  });

  it("serves a saved list offline, marked stale", async () => {
    const { ipc, ...fake } = setup(answers);
    await ipc.invoke("sessions");
    await settle();
    expect(ipc.staleAt("sessions", {})).toBeNull();
    fake.disconnect();
    await ipc.invoke("sessions");
    expect(ipc.staleAt("sessions", {})).toEqual(expect.any(Number));
  });

  it("sends offline messages in order with their own keys once the computer is back", async () => {
    const { ipc, offline, calls, ...fake } = setup({ ...answers, send_prompt: () => "sent" });
    await ipc.invoke("session_records", { id: PUBLIC });
    fake.disconnect();
    expect(await ipc.invoke("send_prompt", { id: PUBLIC, text: "first" })).toBe("queued");
    expect(await ipc.invoke("send_prompt", { id: PUBLIC, text: "second" })).toBe("queued");
    const queued = await offline.queued(HOST);
    expect(queued.map((item) => item.text)).toEqual(["first", "second"]);
    fake.reconnect();
    await ipc.flush();
    // The first holds the session until its turn ends; the turn's end lets the second go.
    fake.emit("updates", [{ session: PUBLIC, record: { seq: 10, event: { type: "turn_end" } } }] as never);
    await settle();
    await ipc.flush();
    const sent = calls.filter((call) => call.method === "send_prompt");
    expect(sent.map((call) => call.args.text)).toEqual(["first", "second"]);
    expect(sent.map((call) => call.args.key)).toEqual(queued.map((item) => item.id));
    expect(await offline.queued(HOST)).toEqual([]);
  });

  it("sends a queued message only to the computer it was written for", async () => {
    const offline = createOffline(memoryStore());
    const first = fakeTransport({ ...answers, send_prompt: () => "sent" });
    const ipc = createMobileIpc({ transport: first.transport, offline, openUrl: () => {} });
    await ipc.invoke("session_records", { id: PUBLIC });
    first.disconnect();
    expect(await ipc.invoke("send_prompt", { id: PUBLIC, text: "for the first computer" })).toBe("queued");
    // Paired with another computer since: the same device store, another computer's id.
    const other: Me = { ...me(), host: { ...me().host, id: "host-other", name: "Other computer" } };
    const second = fakeTransport({ ...answers, send_prompt: () => "sent" }, other);
    await createMobileIpc({ transport: second.transport, offline, openUrl: () => {} }).flush();
    await settle();
    expect(second.calls.filter((call) => call.method === "send_prompt")).toEqual([]);
    expect((await offline.queued(HOST)).map((item) => item.text)).toEqual(["for the first computer"]);
    expect(await offline.queued("host-other")).toEqual([]);
  });

  /** The computer's list: one session in Active, or where `state` says. */
  const listing = (state: { section: string; archived?: boolean; version: string }, id = PUBLIC) => ({
    groups: [
      {
        title: "Pinned",
        kind: { kind: "section", section: "pinned" },
        rows: [{ id: "top", section: "pinned", status: "idle", version: "0" }],
      },
      {
        title: state.section[0]!.toUpperCase() + state.section.slice(1),
        kind: { kind: "section", section: state.section },
        rows: [{ id, title: "Fix it", status: "idle", nested: false, archived: false, ...state }],
      },
    ],
    notices: [],
  });
  const shown = async (ipc: ReturnType<typeof setup>["ipc"]) =>
    ((await ipc.invoke("sidebar", { view: {} })) as ReturnType<typeof listing>).groups.map((group) => [
      group.title,
      group.rows.map((row) => row.id),
    ]);

  it("BAR-33: files offline, shows it at once, and tells the computer what it was made against", async () => {
    const filed = { id: PUBLIC, section: "active", archived: false, times: {}, after: "after-1" };
    const { ipc, offline, calls, ...fake } = setup({
      ...answers,
      sidebar: () => listing({ section: "active", version: "v1" }),
      file_sessions: () => [filed],
      send_prompt: () => "sent",
    });
    await ipc.invoke("sessions");
    await shown(ipc);
    await settle();
    fake.disconnect();
    const before = await ipc.invoke("file_sessions", { ids: [PUBLIC], section: "settled", archived: false });
    expect(before).toMatchObject([{ id: PUBLIC, section: "active", archived: false }]);
    expect(await shown(ipc)).toEqual([
      ["Pinned", ["top"]],
      ["Settled", [PUBLIC]],
    ]);
    // Settled, then archived: one entry with both.
    await ipc.invoke("file_sessions", { ids: [PUBLIC], section: null, archived: true });
    expect(await offline.filings(HOST)).toMatchObject([
      { session: PUBLIC, section: "settled", archived: true, seen: "v1" },
    ]);
    await ipc.invoke("send_prompt", { id: PUBLIC, text: "later" });
    fake.reconnect();
    await ipc.flush();
    expect(calls.filter((call) => ["file_sessions", "send_prompt"].includes(call.method))).toMatchObject([
      { args: { ids: [PUBLIC], section: "settled", archived: true, seen: { [PUBLIC]: "v1" } } },
      { method: "send_prompt" },
    ]);
    expect(await offline.filings(HOST)).toEqual([]);
    // An undo pressed after it went takes the computer's own answer back to it.
    await ipc.invoke("restore_sessions", { filed: before });
    expect(calls.at(-1)).toMatchObject({ method: "restore_sessions", args: { filed: [filed] } });
  });

  it("BAR-33: an undo while offline cancels the waiting change, and nothing is sent", async () => {
    const { ipc, offline, calls, ...fake } = setup({
      ...answers,
      sidebar: () => listing({ section: "pinned", version: "v1" }),
    });
    await ipc.invoke("sessions");
    await shown(ipc);
    await settle();
    fake.disconnect();
    const unpinned = await ipc.invoke("file_sessions", { ids: [PUBLIC], section: "active", archived: false });
    const settled = await ipc.invoke("file_sessions", { ids: [PUBLIC], section: "settled", archived: false });
    await ipc.invoke("restore_sessions", { filed: settled });
    expect(await offline.filings(HOST)).toMatchObject([{ section: "active", from: { section: "pinned" } }]);
    await ipc.invoke("restore_sessions", { filed: unpinned });
    expect(await offline.filings(HOST)).toEqual([]);
    fake.reconnect();
    await ipc.flush();
    expect(calls.some((call) => call.method.includes("file") || call.method === "restore_sessions")).toBe(false);
  });

  it("BAR-33: a waiting change loses to a newer one of the computer, and its undo says so", async () => {
    let state = { section: "active", version: "v1" };
    const { ipc, offline, calls, ...fake } = setup({
      ...answers,
      sidebar: () => listing(state),
      // As ade_core::sidebar::unchanged: a session that changed since is left out of the answer.
      file_sessions: (args) =>
        (args.seen as Record<string, string>)[PUBLIC] === state.version ? [{ id: PUBLIC }] : [],
    });
    await ipc.invoke("sessions");
    await shown(ipc);
    await settle();
    fake.disconnect();
    const before = await ipc.invoke("file_sessions", { ids: [PUBLIC], section: "settled", archived: false });
    state = { section: "pinned", version: "v2" };
    fake.reconnect();
    await ipc.flush();
    expect(await offline.filings(HOST)).toEqual([]);
    expect((await shown(ipc)).at(-1)).toEqual(["Pinned", [PUBLIC]]);
    await expect(ipc.invoke("restore_sessions", { filed: before })).rejects.toThrow("Nothing was undone");
    expect(calls.some((call) => call.method === "restore_sessions")).toBe(false);
  });

  it("BAR-33: a change whose answer was lost is sent again under its key, and an undo made meanwhile holds", async () => {
    const filed = [{ id: PUBLIC, section: "active", archived: false, times: {}, after: "after-1" }];
    let lost = true;
    const { ipc, offline, calls, ...fake } = setup({
      ...answers,
      sidebar: () => listing({ section: "active", version: "v1" }),
      file_sessions: () => {
        if (lost) throw new TransportError("network", "The answer was lost.");
        return filed;
      },
    });
    await ipc.invoke("sessions");
    await shown(ipc);
    await settle();
    const before = await ipc.invoke("file_sessions", { ids: [PUBLIC], section: "settled", archived: false });
    const key = calls.find((call) => call.method === "file_sessions")!.args.key;
    expect(key).toMatch(/^[0-9a-f]{24}$/);
    expect(await offline.filings(HOST)).toMatchObject([{ section: "settled", seen: "v1", sent: { key } }]);
    fake.disconnect();
    // The computer may have settled it: the undo waits too, and the list shows it done.
    await ipc.invoke("restore_sessions", { filed: before });
    expect((await shown(ipc)).at(-1)).toEqual(["Active", [PUBLIC]]);
    expect(await offline.filings(HOST)).toHaveLength(1);
    lost = false;
    calls.length = 0;
    fake.reconnect();
    await ipc.flush();
    expect(calls.filter((call) => call.method !== "sessions")).toEqual([
      {
        method: "file_sessions",
        args: { ids: [PUBLIC], section: "settled", archived: false, key, seen: { [PUBLIC]: "v1" } },
      },
      { method: "restore_sessions", args: { filed } },
    ]);
    expect(await offline.filings(HOST)).toEqual([]);

    // Filed elsewhere instead of undone: the first change is taken back, and the last one is made.
    lost = true;
    await ipc.invoke("file_sessions", { ids: [PUBLIC], section: "settled", archived: false });
    fake.disconnect();
    await ipc.invoke("file_sessions", { ids: [PUBLIC], section: "pinned", archived: false });
    lost = false;
    calls.length = 0;
    fake.reconnect();
    await ipc.flush();
    const sent = calls.filter((call) => call.method !== "sessions");
    expect(sent).toMatchObject([
      { method: "file_sessions", args: { section: "settled" } },
      { method: "restore_sessions", args: { filed } },
      { method: "file_sessions", args: { section: "pinned", seen: { [PUBLIC]: "v1" } } },
    ]);
    expect(sent[2]!.args.key).not.toBe(sent[0]!.args.key);
    expect(await offline.filings(HOST)).toEqual([]);
  });

  it("BAR-33: an undo goes back to before the change when the list shows it before its answer is lost", async () => {
    let section = "active";
    const { ipc } = setup({
      ...answers,
      sidebar: () => listing({ section, version: section === "active" ? "v1" : "v2" }),
      file_sessions: async () => {
        section = "settled";
        await shown(ipc);
        throw new TransportError("network", "The answer was lost.");
      },
    });
    await ipc.invoke("sessions");
    await shown(ipc);
    await settle();
    const before = await ipc.invoke("file_sessions", { ids: [PUBLIC], section: "settled", archived: false });
    expect(before).toMatchObject([{ section: "active", version: "v1" }]);
    await ipc.invoke("restore_sessions", { filed: before });
    expect((await shown(ipc)).at(-1)).toEqual(["Active", [PUBLIC]]);
  });

  it("BAR-33: a change lost on a connection that still stands is sent again by itself", async () => {
    vi.useFakeTimers();
    try {
      let lost = true;
      const { ipc, offline, calls } = setup({
        ...answers,
        sidebar: () => listing({ section: "active", version: "v1" }),
        file_sessions: () => {
          if (lost) throw new TransportError("network", "The answer was lost.");
          return [];
        },
      });
      await ipc.invoke("sessions");
      await shown(ipc);
      await vi.advanceTimersByTimeAsync(0);
      await ipc.invoke("file_sessions", { ids: [PUBLIC], section: "settled", archived: false });
      await vi.advanceTimersByTimeAsync(FLUSH_RETRY_MS);
      expect(await offline.filings(HOST)).toHaveLength(1);
      lost = false;
      calls.length = 0;
      await vi.advanceTimersByTimeAsync(FLUSH_RETRY_MS);
      expect(calls.filter((call) => call.method === "file_sessions")).toHaveLength(1);
      expect(await offline.filings(HOST)).toEqual([]);
    } finally {
      vi.useRealTimers();
    }
  });

  /** A computer that files the one session, says its version after each change, and refuses an outdated one. */
  function computer() {
    const state = { section: "active", archived: false, version: "v1" };
    const change = (next: Partial<typeof state>) =>
      Object.assign(state, next, { version: `v${Number(state.version.slice(1)) + 1}` });
    const listed = () => listing({ ...state });
    return {
      state,
      change,
      answers: {
        ...answers,
        sidebar: (args) =>
          state.archived && !(args.view as { show_archived?: boolean }).show_archived
            ? { ...listed(), groups: listed().groups.slice(0, 1) }
            : listed(),
        file_sessions: ({ section, archived, seen }) => {
          if (seen && (seen as Record<string, string>)[PUBLIC] !== state.version) return [];
          const was = { id: PUBLIC, section: state.section, archived: state.archived, times: {} };
          change({ section: (section as string | null) ?? state.section, archived: archived as boolean });
          return [{ ...was, after: state.version, version: state.version }];
        },
        restore_sessions: ({ filed }) => {
          const [was] = filed as { section: string; archived: boolean }[];
          change({ section: was!.section, archived: was!.archived });
          return { [PUBLIC]: state.version };
        },
        drop_session: () => {
          change({});
          return { [PUBLIC]: state.version };
        },
      } satisfies Answers,
    };
  }

  it.each(["pinned", "undone", "moved", "sent from the queue"])(
    "BAR-33: an offline change right after this device's own (%s) is made against that one",
    async (own) => {
      const { state, answers } = computer();
      const { ipc, offline, store, transport, ...fake } = setup(answers);
      await ipc.invoke("sessions");
      await shown(ipc);
      await settle();
      const pin = { ids: [PUBLIC], section: "pinned", archived: false };
      if (own === "moved") {
        await ipc.invoke("drop_session", { dragged: PUBLIC, target: "top", after: true, from: "active" });
      } else if (own === "sent from the queue") {
        fake.disconnect();
        await ipc.invoke("file_sessions", pin);
        fake.reconnect();
        await ipc.flush();
      } else {
        const filed = await ipc.invoke("file_sessions", pin);
        if (own === "undone") await ipc.invoke("restore_sessions", { filed });
      }
      const { section, version } = { ...state };
      expect(version).not.toBe("v1");
      // The connection goes before the list is read again, and the page starts anew from what the device kept.
      fake.disconnect();
      const again = createMobileIpc({ transport, offline, openUrl: () => {} });
      for (const each of [ipc, again]) {
        const there = section === "pinned" ? "Pinned" : "Active";
        expect((await shown(each)).find(([, rows]) => rows!.includes(PUBLIC))?.[0]).toBe(there);
        await each.invoke("file_sessions", {
          ids: [PUBLIC],
          section: section === "pinned" ? "active" : "pinned",
          archived: false,
        });
        expect(await offline.filings(HOST)).toMatchObject([{ seen: version, from: { section } }]);
        await offline.dropFiling(HOST, PUBLIC);
      }
      await again.invoke("file_sessions", { ids: [PUBLIC], section: "settled", archived: false });
      fake.reconnect();
      await again.flush();
      expect(state).toMatchObject({ section: "settled" });
      expect(await offline.filings(HOST)).toEqual([]);
      expect(await store.keys("filing/")).toEqual([]);
    },
  );

  it("BAR-33: a list asked for before this device's change is read again, and an archived session leaves the kept one", async () => {
    const { answers } = computer();
    let release = () => {};
    let slow = false;
    const { ipc, ...fake } = setup({
      ...answers,
      sidebar: (args) => {
        const early = answers.sidebar(args);
        if (!slow) return early;
        slow = false;
        return new Promise((resolve) => (release = () => resolve(early)));
      },
    });
    await ipc.invoke("sessions");
    await shown(ipc);
    await settle();
    slow = true;
    const asked = shown(ipc);
    await settle();
    await ipc.invoke("file_sessions", { ids: [PUBLIC], section: "pinned", archived: false });
    release();
    expect((await asked).at(-1)).toEqual(["Pinned", [PUBLIC]]);
    const filed = await ipc.invoke("file_sessions", { ids: [PUBLIC], section: null, archived: true });
    fake.disconnect();
    expect((await shown(ipc)).flatMap(([, rows]) => rows)).not.toContain(PUBLIC);
    fake.reconnect();
    await ipc.invoke("restore_sessions", { filed });
    fake.disconnect();
    expect((await shown(ipc)).at(-1)).toEqual(["Pinned", [PUBLIC]]);
  });

  it("BAR-33: a private session's change never waits on the device", async () => {
    const { ipc, store, ...fake } = setup({
      ...answers,
      sidebar: () => listing({ section: "active", version: "v1" }, PRIVATE),
    });
    await ipc.invoke("sessions");
    await shown(ipc);
    await settle();
    fake.disconnect();
    await expect(
      ipc.invoke("file_sessions", { ids: [PRIVATE], section: "settled", archived: false }),
    ).rejects.toMatchObject({ code: "private" });
    expect(await store.keys("filing/")).toEqual([]);
  });

  it("opens only web and mail links on the device", async () => {
    const opened: string[] = [];
    const fake = fakeTransport(answers);
    const ipc = createMobileIpc({
      transport: fake.transport,
      offline: createOffline(memoryStore()),
      openUrl: (url) => opened.push(url),
    });
    await ipc.invoke("open_link", { url: "https://example.com/pr/1" });
    await expect(ipc.invoke("open_link", { url: "file:///etc/hosts" })).rejects.toMatchObject({ code: "local_only" });
    expect(opened).toEqual(["https://example.com/pr/1"]);
  });

  it("refuses what the computer does not offer, and asks for usage under its own permission", async () => {
    const listed: Me = { ...me([], [READ, OPERATE]), methods: ["sessions", "session_records", "send_prompt"] };
    const { ipc, calls } = setup(answers, listed);
    await expect(ipc.invoke("widgets_list")).rejects.toMatchObject({ code: "unknown_method" });
    await expect(ipc.invoke("providers_view")).rejects.toMatchObject({
      code: "unknown_method",
      message: expect.stringContaining("Test computer does not offer this"),
    });
    await expect(ipc.invoke("usage_limits")).rejects.toMatchObject({
      code: "scope",
      scope: DIAGNOSTICS,
      message: expect.stringContaining('"View diagnostics and usage"'),
    });
    expect(calls).toEqual([]);
    await ipc.invoke("sessions");
    expect(calls.map((call) => call.method)).toEqual(["sessions"]);
  });

  it("CHAT-30: a paired upload preserves its Blob and reads only the requested draft piece", async () => {
    const args = { id: PUBLIC, path: "/attachments/log.txt", offset: 4 * 1024 * 1024 };
    const tail = new Uint8Array([5, 6]).buffer;
    const client = setup({ ...answers, draft_attachment: () => tail }, me(["resumable-uploads", "draft-chunks"]));
    await client.ipc.invoke("sessions");
    const file = new Blob(["abcdef"]);
    const headers = { "name-base64": nameHeader("log.txt"), "agent-session": PUBLIC };
    expect(await client.ipc.invoke("save_attachment", { file }, { headers })).toBe(args.path);
    expect(client.uploads).toEqual([{ name: "log.txt", session: PUBLIC, size: 6 }]);
    expect(await client.ipc.invoke("draft_attachment", args)).toEqual(tail);
    expect(client.calls.at(-1)?.args).toEqual(args);
    const old = setup({ ...answers, draft_attachment: () => new Uint8Array(args.offset + 2).buffer }, me());
    expect(((await old.ipc.invoke("draft_attachment", args)) as ArrayBuffer).byteLength).toBe(2);
    expect(old.calls.at(-1)?.args).toEqual({ id: PUBLIC, path: args.path });
  });

  it("CMD-64: rewinds an earlier computer the way it reads, and never asks it for a choice it does not have", async () => {
    const target = { id: PUBLIC, nth: 1, expected: "two" };
    const rewinds = { ...answers, rewind_session: () => "" };
    const { ipc, calls } = setup(rewinds, { ...me(), methods: ["sessions", "rewind_session", "cancel_rewind"] });
    for (const scope of ["both", "conversation", "code", "summary"])
      await ipc.invoke("rewind_session", { ...target, scope });
    expect(calls.map((call) => call.args)).toEqual([
      { ...target, files: true },
      { ...target, files: false },
      { ...target, scope: "code" },
      { ...target, scope: "summary" },
    ]);
    const old = setup(rewinds, { ...me(), methods: ["sessions", "rewind_session"] });
    await old.ipc.invoke("rewind_session", { ...target, scope: "both" });
    await expect(old.ipc.invoke("rewind_session", { ...target, scope: "summary" })).rejects.toMatchObject({
      code: "unknown_method",
    });
    expect(old.calls.map((call) => call.args)).toEqual([{ ...target, files: true }]);
  });

  it("resumes an attachment whose upload broke off, from where the computer has it", async () => {
    const { ipc, store, ...fake } = setup(answers, me(["resumable-uploads"]));
    await ipc.invoke("sessions");
    const bytes = new TextEncoder().encode("0123456789abcdef");
    fake.breakAt(8);
    const path = (await ipc.invoke("save_attachment", bytes, {
      headers: { "name-base64": nameHeader("log.txt"), "agent-session": PUBLIC },
    })) as string;
    // Half of it is on the computer; the rest waits here with the upload it belongs to.
    expect(isOfflinePath(path)).toBe(true);
    expect(fake.uploads).toEqual([]);
    expect(await kept(store)).toContain("uploading/host-test/");
    await ipc.invoke("save_draft", { id: PUBLIC, draft: "see the log", attachments: [path] });
    expect(fake.tries).toEqual([
      { id: "upload-1", from: 0 },
      { id: "upload-1", from: 8 },
    ]);
    expect(fake.uploads).toEqual([{ name: "log.txt", session: PUBLIC, size: 16 }]);
    expect(fake.calls.find((call) => call.method === "save_draft")?.args.attachments).toEqual(["/attachments/log.txt"]);
    expect(await kept(store)).not.toContain("uploading/");
  });

  it("asks for a file only with the session it is for", async () => {
    const { ipc, uploads } = setup(answers, me(["resumable-uploads"]));
    const bytes = new TextEncoder().encode("words");
    await expect(
      ipc.invoke("save_attachment", bytes, { headers: { "name-base64": nameHeader("a.txt") } }),
    ).rejects.toMatchObject({ code: "invalid" });
    expect(uploads).toEqual([]);
  });
});
