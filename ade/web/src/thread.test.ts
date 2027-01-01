import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, test } from "vitest";
import type { Event } from "./ipc";
import {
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
