import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, test } from "vitest";
import type { Event } from "./ipc";
import {
  answersOf,
  applyRecords,
  emptyThread,
  foldLive,
  openRequest,
  storedThread,
  VISIT,
  type LiveThread,
  type Row,
} from "./thread";

const fixture = (name: string): Event[] =>
  readFileSync(join(import.meta.dirname, "../../tests", name), "utf8")
    .split("\n")
    .filter(Boolean)
    .map((line) => JSON.parse(line));

const fold = (events: Event[], at = (ix: number) => ix) =>
  applyRecords(
    emptyThread,
    events.map((event, ix) => ({ at: at(ix), event })),
  ).rows;

/** Each row as one line. */
const shown = (rows: Row[]) =>
  rows.map((row) => {
    switch (row.kind) {
      case "user":
      case "text":
      case "sent":
      case "note":
      case "divider":
        return `${row.kind}: ${row.text}`;
      case "tools":
        return `tools: ${row.calls.map((call) => `${call.title} (${call.status})`).join(", ")}`;
      case "footer":
        return `footer: ${row.ended?.reason ?? "running"}`;
      default:
        return row.kind;
    }
  });

test("a sound a call made is a file of the thread, also when its history is opened again", () => {
  const path = "/data/blobs/sound-1/music-1s-abcdef123456.wav";
  const events: Event[] = [
    { type: "turn_start" },
    {
      type: "tool_call",
      id: "1",
      title: "codex_apps.sound.get_audio_result",
      kind: "other",
      status: "in_progress",
      input: {},
      content: [],
      locations: [],
    },
    {
      type: "tool_update",
      id: "1",
      status: "completed",
      title: null,
      output: null,
      input: null,
      content: [{ type: "attachment", path, name: "music-1s-abcdef123456.wav", mimeType: "audio/wav", size: 46 }],
    },
  ];
  const records = events.map((event, ix) => ({ seq: ix + 1, at: ix, event }));
  for (const rows of [fold([...events, events[2]!]), storedThread(records, null).rows])
    expect(rows.filter((row) => row.kind === "file")).toMatchObject([{ path }]);
});

test("a coordinator's question lists its answers in the thread, and stays open until it is decided", () => {
  const ask: Event = { type: "gate", question: "Ship it?", options: ["Ship", "Hold"] };
  const { rows, crew } = applyRecords(emptyThread, [{ at: 0, event: ask }]);
  expect(rows).toMatchObject([{ kind: "gate", text: "Ship it?\n\n- Ship\n- Hold" }]);
  expect(crew.gate?.options).toEqual(["Ship", "Hold"]);
  expect(
    applyRecords(emptyThread, [
      { at: 0, event: ask },
      { at: 1, event: { type: "decided" } },
    ]).crew.gate,
  ).toBeNull();
});

describe("the recorded agents' events", () => {
  test("agent acp: its calls share one row, the plan keeps one card, the reply is one text row", () => {
    const rows = fold(fixture("acp-events.jsonl"));
    expect(rows.map((row) => row.kind)).toEqual(["tools", "plan", "tools", "permission", "tools", "text"]);
    const plan = rows.find((row) => row.kind === "plan");
    expect(plan?.kind === "plan" && plan.entries.map((entry) => entry.status)).toEqual(["completed", "completed"]);
    const permission = rows.find((row) => row.kind === "permission");
    expect(permission?.kind === "permission" && permission.answer).toBeNull();
  });

  test("claude-agent-acp: the reply's chunks join in one text row after the calls", () => {
    const rows = fold(fixture("claude-acp-events.jsonl"));
    expect(rows.map((row) => row.kind)).toEqual(["tools", "permission", "text"]);
    const text = rows[2];
    expect(text.kind === "text" && text.text).toMatch(/^I created `plan.txt`.*\n\ndone$/s);
  });

  test("codex: every chunk lands in the text row it continues", () => {
    const events = fixture("codex-events.jsonl");
    const rows = fold(events);
    const texts = rows.filter((row) => row.kind === "text");
    const streamed = events.flatMap((event) => (event.type === "agent_text" ? [event.text] : [])).join("");
    expect(texts.map((row) => (row.kind === "text" ? row.text : "")).join("")).toBe(streamed);
  });
});

test("the last turns alone draw the rows, and stand, as they do in the whole thread", () => {
  const events: Event[] = [
    { type: "mode", id: "plan" },
    { type: "usage", used: 1, size: 10, cost: 1 },
    { type: "plan", entries: [{ content: "Do it", status: "pending" }] as never },
    { type: "task", name: "one", prompt: "" },
    { type: "user", text: "first", attachments: [] },
    { type: "turn_start" },
    { type: "agent_text", text: "one" },
    { type: "turn_end", stop_reason: "end_turn", tokens: null },
    { type: "user", text: "second", attachments: [] },
    { type: "turn_start" },
    { type: "permission", request: 7, title: "Run?", options: [], tool: null },
    { type: "usage", used: 2, size: 10, cost: 3 },
  ];
  const whole = events.map((event, seq) => ({ seq, at: seq, event }));
  const last = [...whole.slice(0, 4), ...whole.slice(8)];
  const [all, part] = [storedThread(whole, null), storedThread(last, null, 4)];
  const ids = (rows: Row[]) => rows.map((row) => [row.kind, row.id]);
  expect(part.rows.map((row) => row.kind)).toEqual(["plan", "user", "permission", "footer"]);
  expect(ids(all.rows)).toEqual(expect.arrayContaining(ids(part.rows)));
  expect(part.rows.at(-1)).toMatchObject({ costBefore: 1 });
  expect(openRequest(part.rows)).toEqual(openRequest(all.rows));
  for (const key of ["config", "cost", "usage", "crew"] as const) expect(part[key]).toEqual(all[key]);

  const visits = (thread: { rows: Row[] }) => thread.rows.filter((row) => row.kind === "divider" && row.text === VISIT);
  expect(visits(storedThread(last, 5, 4))).toEqual([]);
  expect(visits(storedThread(last, 8, 4))).toEqual(visits(storedThread(whole, 8)));
  expect(visits(storedThread(last, 8, 4))).toHaveLength(1);
});

test("a row keeps its id however many frames an earlier record added", () => {
  const document = (_: unknown, ix: number) => ({
    content: { type: "resource", resource: { mimeType: "text/html", text: `<p>${ix}</p>` } },
  });
  const content = Array.from({ length: 110 }, document);
  const events = [
    { type: "user", text: "first", attachments: [] },
    { type: "tool_call", id: "a", title: "show", kind: "other", status: "completed", input: null, content },
    { type: "user", text: "second", attachments: [] },
  ] as Event[];
  const whole = events.map((event, seq) => ({ seq, at: seq, event }));
  const all = storedThread(whole, null);
  expect(all.rows.filter((row) => row.kind === "html")).toHaveLength(110);
  expect(storedThread(whole.slice(2), null, 0).rows).toEqual([all.rows.findLast((row) => row.kind === "user")]);
});

test("live records fold once: those a refetch already holds are skipped, and a turn's bounds set working", () => {
  const record = (seq: number, event: Event) => ({ seq, at: seq, event });
  const stored = storedThread([record(0, { type: "user", text: "go", attachments: [] })], null);
  let live: LiveThread = { thread: stored, seq: 0, working: false };
  live = foldLive(live, [record(0, { type: "user", text: "go", attachments: [] }), record(1, { type: "turn_start" })]);
  expect(live.working).toBe(true);
  live = foldLive(live, [record(2, { type: "agent_text", text: "done" })]);
  live = foldLive(live, [
    record(2, { type: "agent_text", text: "done" }),
    record(3, { type: "turn_end", stop_reason: "end_turn", tokens: null }),
  ]);
  expect(live).toMatchObject({ working: false, ended: 1 });
  // The turns of a replay ended before; one that ends in a later batch may still be of them.
  const end: Event = { type: "turn_end", stop_reason: "end_turn", tokens: null };
  const again = foldLive(live, [record(4, { type: "replay" }), record(5, { type: "turn_start" }), record(6, end)]);
  const more = foldLive(again, [record(7, { type: "turn_start" }), record(8, end)]);
  expect(more.ended).toBe(1);
  // A session server is up after its history: what ends then was shown.
  const next = [record(9, { type: "link", up: true }), record(10, { type: "turn_start" }), record(11, end)];
  expect(foldLive(more, next).ended).toBe(2);
  expect(shown(live.thread.rows).filter((row) => !row.startsWith("footer"))).toEqual(["user: go", "text: done"]);
});

test("a compaction says how many tokens it left once the agent reports them", () => {
  const rows = fold([
    { type: "usage", used: 900, size: 1000, cost: null },
    { type: "compacted" },
    { type: "usage", used: 200, size: 1000, cost: null },
    { type: "usage", used: 300, size: 1000, cost: null },
  ] as Event[]);
  expect(rows).toMatchObject([{ kind: "divider", text: "Context compacted", tokens: { before: 900, after: 200 } }]);
});

test("a report of a bot's work apart is a report that leads to its session", () => {
  const woke = { type: "woke", kind: "report", text: "Done: Fix it\nade://session/s-1\n\nAll\ngreen.", context: true };
  expect(fold([woke, { ...woke, text: "no session" }] as Event[])).toMatchObject([
    { kind: "report", title: "Done: Fix it", session: "s-1", text: "All\ngreen." },
    { kind: "trigger", text: "no session" },
  ]);
});

test("a form's answers stand beside its questions, and a secret's never do", () => {
  const schema = {
    properties: {
      q0: { description: "Which store?", oneOf: [{ const: "a", title: "SQLite" }] },
      q0_typed: { title: "Other" },
      q1: { title: "Tests?", items: { anyOf: [{ const: "u", title: "Unit" }] } },
    },
  };
  expect(answersOf(schema, { content: { q0: "a", q1: ["u", "e2e"] } })).toEqual([
    ["Which store?", "SQLite"],
    ["Tests?", "Unit, e2e"],
  ]);
  expect(answersOf(schema, { content: { q0_typed: "Postgres" } })).toEqual([["Which store?", "Postgres"]]);
  expect(answersOf({ ...schema, "x-ade-secret": {} }, { content: { q0: "hunter2" } })).toEqual([]);
  expect(answersOf({ ...schema, "x-ade-order": ["q1", "q0"] }, { content: { q0: "a", q1: ["u"] } })).toEqual([
    ["Tests?", "Unit"],
    ["Which store?", "SQLite"],
  ]);
});

test("the error of a reached usage limit says when it resets", () => {
  const limits = (reached: boolean, ...windows: [used: number, resets_at: number][]) => ({
    type: "limits",
    limits: { reached, credits: "", windows: windows.map(([used, resets_at]) => ({ window: "5h", used, resets_at })) },
  });
  const error = { type: "error", text: "You've hit your usage limit." };
  const handoff = { type: "handoff", from: "a", to: "b" };
  const resets = (...events: object[]) => {
    const row = fold([...events, error] as Event[]).findLast((shown) => shown.kind === "banner");
    return row?.kind === "banner" ? row.resetsAt : undefined;
  };
  expect(resets(limits(true, [100, 50], [100, 90], [20, 400]))).toBe(90_000);
  expect(resets(limits(true, [40, 50], [80, 90]))).toBe(90_000);
  expect(resets(limits(true, [100, 0]))).toBeUndefined();
  expect(resets(limits(true, [100, 50]), limits(false, [10, 50]))).toBeUndefined();
  expect(resets(limits(true, [100, 50]), handoff)).toBeUndefined();
});
