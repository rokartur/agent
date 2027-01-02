// The paired device's IPC (MOB-01, MOB-02, MOB-04) and its privacy rules: a session whose server runs with
// `--no-session` leaves nothing on the device, not in IndexedDB, the queue, a draft or a kept file. Fake data only.
import { describe, expect, it, vi } from "vitest";
import { createMobileIpc, FLUSH_RETRY_MS, routeOf } from "./mobile-ipc";
import { createOffline, isOfflinePath } from "./mobile-offline";
import { memoryStore } from "./mobile-store";
import {
  FILES,
  OPERATE,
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
      title: "Private thread",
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
          { id: PRIVATE, title: "Private thread" },
        ],
      },
    ],
    notices: [],
    awaiting: [PUBLIC, PRIVATE],
  }),
};
const nameHeader = (name: string) => btoa(name);

describe("private threads on the paired device", () => {
  it("keeps nothing of a conversation whose server started it private", async () => {
    const { ipc, store } = setup(answers);
    await ipc.invoke("session_records", { id: PRIVATE });
    await ipc.invoke("session_records", { id: PUBLIC });
    await ipc.invoke("sidebar", { view: {} });
    await settle();
    const all = await kept(store);
    expect(all).toContain("public words");
    expect(all).toContain(`"awaiting":["${PUBLIC}"]`);
    expect(all).not.toContain("private plan words");
    expect(all).not.toContain(PRIVATE);
  });

  it("refuses a private thread's attachment before any upload, unless the computer keeps it in memory", async () => {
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

  it("reads a thread's changes without naming a checkout, and changes none", async () => {
    const known = me([], [READ, OPERATE, FILES]);
    const { ipc, calls } = setup({ review_snapshot: () => ({ patch: "" }) }, known);
    const args = { id: PUBLIC, scope: { kind: "branch", against: null }, ignoreWhitespace: true };
    await expect(ipc.invoke("review_snapshot", { ...args, checkout: null })).resolves.toEqual({ patch: "" });
    expect(calls).toEqual([{ method: "review_snapshot", args }]);
    await expect(ipc.invoke("review_checkouts", { id: PUBLIC })).resolves.toEqual([]);
    for (const command of ["review_stage_file", "review_discard_file", "review_apply_hunk", "review_commit"])
      await expect(ipc.invoke(command, { id: PUBLIC })).rejects.toMatchObject({ code: "local_only" });
    expect(calls).toHaveLength(1);
  });

  it("offers no commit's diff, which the computer refuses to a paired device", async () => {
    const { ipc } = setup({ forge_item: () => ({ head: "abc", can: ["comment", "commit_diff"] }) });
    const item = await ipc.invoke("forge_item", { id: PUBLIC, kind: "pull_requests", number: 7 });
    expect(item).toEqual({ head: "abc", can: ["comment"] });
  });

  /** A computer that knows which copy is the start of its records, as `compared` in backend.rs does. */
  function growing(privateServer = false) {
    const name = (records: unknown[]) => `${records.length}-${JSON.stringify(records)}`;
    const computer = {
      records: transcript(PUBLIC, privateServer, "first words").records as { seq: number; event: unknown }[],
      sent: 0,
      add(text: string) {
        computer.records = [...computer.records, { seq: computer.records.length + 1, event: { type: "user", text } }];
      },
      session_records({ known }: Record<string, unknown>) {
        const at = computer.records.findIndex((_, index) => name(computer.records.slice(0, index + 1)) === known);
        const records = computer.records.slice(at + 1);
        computer.sent = records.length;
        const state = { ...transcript(PUBLIC, privateServer, ""), records, seen: computer.records.length };
        return known === undefined ? state : { ...state, same: at + 1, known: name(computer.records) };
      },
    };
    return computer;
  }
  type Read = { records: unknown[]; seen: number };

  it("asks only for what follows its copy of a transcript, and takes the whole when the copy no longer fits", async () => {
    const computer = growing();
    const { ipc, ...fake } = setup({ ...answers, session_records: computer.session_records }, me(["known-records"]));
    const read = async () => {
      const shown = (await ipc.invoke("session_records", { id: PUBLIC })) as Read;
      expect(shown.records).toEqual(computer.records);
      expect(shown.seen).toBe(computer.records.length);
      await settle();
      return computer.sent;
    };
    expect(await read()).toBe(2);
    computer.add("second words");
    expect(await read()).toBe(1);
    expect(await read()).toBe(0);
    // Rewound on the computer: its last record is another one now, under the same number.
    computer.records = computer.records.slice(0, 2);
    computer.add("other words");
    expect(await read()).toBe(3);
    // Another tab wrote its own, older copy meanwhile: a copy names itself, whoever kept it.
    const old = await fake.offline.cached(HOST, "session_records", { id: PUBLIC });
    computer.add("third words");
    expect(await read()).toBe(1);
    await fake.offline.keep(HOST, "session_records", { id: PUBLIC }, old!.value);
    expect(await read()).toBe(1);
    fake.disconnect();
    expect(((await ipc.invoke("session_records", { id: PUBLIC })) as Read).records).toEqual(computer.records);
  });

  it("takes the last turns alone, keeps no copy of them, and never puts an older copy in their place", async () => {
    const computer = growing();
    computer.add("second words");
    // The start of the session is there, so the device knows that it may keep a copy.
    const end = () => [computer.records[0], computer.records.at(-1)];
    let last = true;
    const answers = {
      session_records: (args: Record<string, unknown>) =>
        args.last_turns && last
          ? { ...transcript(PUBLIC, false, ""), records: end(), turns_from: 1 }
          : computer.session_records(args),
    };
    const { ipc, calls, offline, ...fake } = setup(answers, me(["known-records", "last-turns"]));
    const read = async (options = {}) => {
      const shown = (await ipc.invoke("session_records", { id: PUBLIC, ...options })) as Read & { turns_from?: number };
      await settle();
      return shown;
    };
    const copy = () => offline.cached<Read>(HOST, "session_records", { id: PUBLIC });
    expect(await read({ lastTurns: true })).toMatchObject({ records: end(), turns_from: 1 });
    expect(await copy()).toBeUndefined();
    expect((await read({ fresh: true })).turns_from).toBeUndefined();
    expect((await copy())!.value.records).toEqual(computer.records);
    expect(calls.map((call) => call.args)).toEqual([
      { id: PUBLIC, known: "", last_turns: true },
      { id: PUBLIC, known: "" },
    ]);
    last = false;
    expect((await read({ lastTurns: true })).records).toEqual(computer.records);
    fake.disconnect();
    await expect(read({ fresh: true })).rejects.toMatchObject({ code: "network" });
    expect((await read({ lastTurns: true })).records).toEqual(computer.records);

    const old = setup({ session_records: computer.session_records }, me(["known-records"]));
    await old.ipc.invoke("session_records", { id: PUBLIC, lastTurns: true });
    expect(old.calls[0].args).toEqual({ id: PUBLIC, known: "" });
  });

  it("reads a transcript whole from a computer that cannot check a copy, and when the copy does not read", async () => {
    const computer = growing();
    const old = setup({ ...answers, session_records: computer.session_records });
    for (let round = 0; round < 2; round++) {
      await old.ipc.invoke("session_records", { id: PUBLIC });
      await settle();
    }
    expect(old.calls.map((call) => call.args)).toEqual([{ id: PUBLIC }, { id: PUBLIC }]);

    const broken = setup({ ...answers, session_records: computer.session_records }, me(["known-records"]));
    broken.offline.cached = () => Promise.reject(new Error("Failed to read large IndexedDB value"));
    expect(((await broken.ipc.invoke("session_records", { id: PUBLIC })) as Read).records).toEqual(computer.records);
  });

  it("reads a private thread's transcript whole each time: no copy of it stays here", async () => {
    const computer = growing(true);
    const { ipc, store } = setup({ session_records: computer.session_records }, me(["known-records"]));
    for (let round = 0; round < 2; round++) {
      await ipc.invoke("session_records", { id: PUBLIC });
      await settle();
      expect(computer.sent).toBe(2);
      expect(await kept(store)).toBe("");
    }
  });

  const edit = (draft: string, previous: string) => ({
    id: PUBLIC,
    draft,
    previous,
    attachments: [],
    previousAttachments: [],
    fresh: { previous: false, value: false },
  });

  /** The computer may have taken the first edit, but this device never heard its answer. */
  async function interruptedDraft(first: Record<string, unknown> = {}) {
    const phone = setup({
      ...answers,
      save_draft: () => {
        phone.disconnect();
        throw new TransportError("network", "The connection dropped.");
      },
    });
    await phone.ipc.invoke("session_records", { id: PUBLIC });
    await phone.ipc.invoke("save_draft", { ...edit("sent", ""), ...first });
    return phone;
  }

  it("clears exactly the text whose save lost its answer, even across a restart", async () => {
    const { ipc, offline, store } = await interruptedDraft();
    await ipc.invoke("send_prompt", { id: PUBLIC, text: "sent" });
    const [queued] = await offline.queued(HOST);
    await ipc.invoke("save_draft", edit("", "sent"));
    const next = fakeTransport(answers);
    await createMobileIpc({ transport: next.transport, offline: createOffline(store) }).flush();
    expect(next.calls).toEqual([
      { method: "send_prompt", args: { id: PUBLIC, text: "sent", attachments: [], key: queued.id } },
      { method: "save_draft", args: edit("", "sent") },
    ]);
    expect(await offline.draft(HOST, PUBLIC)).toBeUndefined();
    expect(await offline.queued(HOST)).toEqual([]);
  });

  it.each([
    { change: "the text", text: "from another phone", paths: [], fresh: false },
    { change: "the attachments", text: "sent", paths: ["/attachment"], fresh: false },
    { change: "the /clear flag", text: "sent", paths: [], fresh: true },
  ])("keeps a conflict when the computer changed $change after the lost answer", async ({ text, paths, fresh }) => {
    const { ipc, offline } = await interruptedDraft();
    await ipc.invoke("save_draft", edit("", "sent"));
    const next = fakeTransport({
      save_draft: (args) => {
        if (
          args.previous !== text ||
          JSON.stringify(args.previousAttachments) !== JSON.stringify(paths) ||
          (args.fresh as { previous?: boolean })?.previous !== fresh
        )
          throw new TransportError("conflict", "The draft changed in another window.", 409);
      },
    });
    await createMobileIpc({ transport: next.transport, offline }).flush();
    expect(next.calls).toEqual([{ method: "save_draft", args: edit("", "sent") }]);
    const kept = await offline.draft(HOST, PUBLIC);
    expect(kept).toMatchObject({ text: "", conflict: "The draft changed in another window." });
    expect(kept?.interrupted).toBeUndefined();
  });

  it("never treats text written entirely offline as a save the computer may have taken", async () => {
    const { ipc, calls, ...phone } = setup(answers);
    await ipc.invoke("session_records", { id: PUBLIC });
    phone.disconnect();
    await ipc.invoke("save_draft", edit("sent", ""));
    await ipc.invoke("save_draft", edit("", "sent"));
    phone.reconnect();
    await ipc.flush();
    expect(calls.filter(({ method }) => method === "save_draft")).toMatchObject([
      { args: { previous: "", draft: "" } },
    ]);
  });

  it("keeps the original base for a new edit typed after an interrupted save and a clear", async () => {
    const { ipc, offline } = await interruptedDraft();
    await ipc.invoke("save_draft", edit("", "sent"));
    await ipc.invoke("save_draft", edit("new text", ""));
    const next = fakeTransport(answers);
    await createMobileIpc({ transport: next.transport, offline }).flush();
    expect(next.calls).toMatchObject([{ method: "save_draft", args: { previous: "", draft: "new text" } }]);
  });

  it.each([
    { change: "a nonempty base", first: { previous: "before" }, clear: {}, expected: "before" },
    { change: "an attachment", first: { attachments: ["/a"] }, clear: { previousAttachments: ["/a"] }, expected: "" },
    {
      change: "/clear",
      first: { fresh: { previous: false, value: true } },
      clear: { fresh: { previous: true, value: false } },
      expected: "",
    },
    { change: "a different edit", first: {}, clear: { previous: "not sent" }, expected: "" },
  ])("keeps the original check for $change", async ({ first, clear, expected }) => {
    const { ipc, offline } = await interruptedDraft(first);
    await ipc.invoke("save_draft", { ...edit("", "sent"), ...clear });
    const next = fakeTransport(answers);
    await createMobileIpc({ transport: next.transport, offline }).flush();
    expect(next.calls).toMatchObject([{ method: "save_draft", args: { previous: expected, draft: "" } }]);
  });

  it.each(["saved", "conflict", "private"])(
    "respects a later edit or removal when a clear finishes late (%s)",
    async (outcome) => {
      const { ipc, store, offline } = await interruptedDraft();
      await ipc.invoke("save_draft", edit("", "sent"));
      const clear = await offline.draft(HOST, PUBLIC);
      // Even in the same clock tick the answer belongs to the clear, not the next edit.
      const restarted = createOffline(store, () => clear!.at);
      const started = Promise.withResolvers<void>();
      const answer = Promise.withResolvers<void>();
      const next = fakeTransport({
        ...answers,
        save_draft: () => {
          started.resolve();
          return answer.promise;
        },
      });
      const phone = createMobileIpc({ transport: next.transport, offline: restarted });
      await phone.invoke("session_records", { id: PUBLIC });
      const flushing = phone.flush();
      await started.promise;
      next.disconnect();
      if (outcome === "private") {
        next.emit("updates", [{ session: PUBLIC, record: { event: { type: "started", private: true } } }] as never);
        await settle();
      } else await phone.invoke("save_draft", edit("typing again", ""));
      if (outcome === "saved") answer.resolve();
      else answer.reject(new TransportError("conflict", "The draft changed.", 409));
      await flushing;
      const kept = await restarted.draft(HOST, PUBLIC);
      if (outcome === "private") expect(kept).toBeUndefined();
      else {
        expect(kept?.text).toBe("typing again");
        expect(!!kept?.conflict).toBe(outcome === "conflict");
      }
    },
  );

  it("retries newer typing when its save times out after a background clear, without a reconnect", async () => {
    const { ipc, store } = await interruptedDraft();
    await ipc.invoke("save_draft", edit("", "sent"));
    const offline = createOffline(store);
    const clearing = Promise.withResolvers<void>();
    const cleared = Promise.withResolvers<void>();
    const typing = Promise.withResolvers<void>();
    const saved = Promise.withResolvers<void>();
    const writes: unknown[] = [];
    const next = fakeTransport({
      ...answers,
      save_draft: ({ draft }) => {
        writes.push(draft);
        if (writes.length === 1) {
          clearing.resolve();
          return cleared.promise;
        }
        if (writes.length === 2) {
          typing.resolve();
          return saved.promise;
        }
      },
    });
    const phone = createMobileIpc({ transport: next.transport, offline });
    await phone.invoke("session_records", { id: PUBLIC });
    vi.useFakeTimers();
    try {
      const flushing = phone.flush();
      await clearing.promise;
      const editing = phone.invoke("save_draft", edit("typing", ""));
      await typing.promise;
      cleared.resolve();
      await flushing;
      saved.reject(new TransportError("network", "The request timed out."));
      await editing;
      expect((await offline.draft(HOST, PUBLIC))?.text).toBe("typing");
      await vi.advanceTimersByTimeAsync(FLUSH_RETRY_MS - 1);
      expect(writes).toEqual(["", "typing"]);
      await vi.advanceTimersByTimeAsync(1);
      expect(writes).toEqual(["", "typing", "typing"]);
      expect(await offline.draft(HOST, PUBLIC)).toBeUndefined();
    } finally {
      vi.useRealTimers();
    }
  });

  it.each(["not_found", "invalid", "unknown_method"])(
    "never retries a refused clear without its checks (%s)",
    async (code) => {
      const { ipc, offline } = await interruptedDraft();
      await ipc.invoke("save_draft", edit("", "sent"));
      const next = fakeTransport({
        save_draft: () => {
          throw new TransportError(code, "Refused.", code === "invalid" ? 400 : 404);
        },
      });
      const phone = createMobileIpc({ transport: next.transport, offline });
      await phone.flush();
      await phone.flush();
      expect(next.calls).toEqual([{ method: "save_draft", args: edit("", "sent") }]);
      const kept = await offline.draft(HOST, PUBLIC);
      if (code === "not_found") expect(kept).toBeUndefined();
      else expect(kept?.conflict).toBe("Refused.");
    },
  );

  it("keeps no interrupted draft for a private or unknown session", async () => {
    const phone = setup({
      ...answers,
      save_draft: () => {
        throw new TransportError("network", "The connection dropped.");
      },
    });
    await phone.ipc.invoke("session_records", { id: PRIVATE });
    for (const id of [PRIVATE, "unknown"]) await phone.ipc.invoke("save_draft", { ...edit("never keep", ""), id });
    expect(await kept(phone.store)).toBe("");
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

  it("asks again by the clock while the thread moves to a worktree, as no turn may end after it", async () => {
    vi.useFakeTimers();
    try {
      let moving = true;
      const { ipc, offline, calls } = setup({
        ...answers,
        send_prompt: () => {
          if (moving) throw new TransportError("busy", "The thread moves to a worktree.", 409, undefined, 5);
          return "sent";
        },
      });
      const sends = () => calls.filter((call) => call.method === "send_prompt").length;
      await ipc.invoke("session_records", { id: PUBLIC });
      expect(await ipc.invoke("send_prompt", { id: PUBLIC, text: "and this" })).toBe("queued");
      await vi.advanceTimersByTimeAsync(4_000);
      const asked = sends();
      expect(asked).toBeLessThanOrEqual(2);
      moving = false;
      await vi.advanceTimersByTimeAsync(5_000);
      expect(sends()).toBe(asked + 1);
      expect(await offline.queued(HOST)).toEqual([]);
    } finally {
      vi.useRealTimers();
    }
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
});
