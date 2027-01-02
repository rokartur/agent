import { expect, test } from "vitest";
import type { Event } from "./ipc";
import { applyRecords, emptyThread, type Call, type Row } from "./thread";
import { activeAgents, shownRows } from "./transcript-model";

const call = (id: string, status = "completed", kind = "execute"): Call => ({
  id,
  title: id,
  kind,
  status,
  input: {},
  content: [],
  output: null,
});
const tools = (id: number, ...calls: Call[]): Row => ({ kind: "tools", id, calls });
const thought = (id: number, text = "Hm"): Row => ({ kind: "thought", id, text });
const footer = (id: number, start: number, ended = true): Row => ({
  kind: "footer",
  id,
  start,
  started: 0,
  costBefore: null,
  compacted: false,
  ended: ended ? { at: 1, reason: "end_turn", tokens: null, cost: null } : null,
});
const prompt: Row = { kind: "user", id: 0, text: "Go", attachments: [] };
const options = { toolCalls: "all", streaming: "live", finding: false } as const;

test("thoughts and calls that follow each other are one group until find opens", () => {
  const rows = [prompt, footer(1, 1), thought(2), tools(3, call("a")), tools(4, call("b")), { ...thought(5) }];
  const { rows: shown, source } = shownRows(rows, options);
  expect(shown.map((row) => row.kind)).toEqual(["user", "footer", "tools"]);
  expect(shown[2]).toMatchObject({ id: 2, parts: [{ text: "Hm" }, { id: "a" }, { id: "b" }, { text: "Hm" }] });
  expect(source).toEqual([0, 1, 2]);
  expect(shownRows(rows, options).rows[2]).toBe(shown[2]);
  expect(shownRows(rows, { ...options, finding: true }).rows).toHaveLength(rows.length);
});

test("a proposed plan and a finished turn's calls stay apart from what runs", () => {
  const plan = { ...call("p", "completed", "switch_mode"), input: { plan: "# Do it" } };
  const rows = [prompt, footer(1, 1), tools(2, call("a")), tools(3, plan), tools(4, call("b")), footer(5, 5, false)];
  expect(shownRows(rows, options).rows.map((row) => row.id)).toEqual([0, 1, 2, 3, 4, 5, -Infinity]);
});

test("subagents that follow each other are one list, and the turn waits on those that run", () => {
  const agent = (id: number, status: string): Row => ({
    kind: "subagent",
    id,
    call: call(`s${id}`, status),
    steps: [],
  });
  const rows = [prompt, agent(1, "completed"), agent(2, "in_progress"), agent(3, "in_progress"), footer(4, 1, false)];
  const { rows: shown, live } = shownRows(rows, options);
  expect(shown.map((row) => row.kind)).toEqual(["user", "footer", "subagent", "thinking"]);
  expect(shown[2]).toMatchObject({ id: 1, more: [{ id: 2 }, { id: 3 }] });
  expect(live).toMatchObject({ kind: "thinking", subagents: 2 });
  expect(activeAgents(rows, 4, 1)).toBe(2);
});

test("only the call an approval asks about stays live", () => {
  const permission: Row = { kind: "permission", id: 3, request: 1, title: "npm", options: [], tool: {}, answer: null };
  const asking = { ...options, asking: true };
  const held = shownRows([prompt, tools(2, call("a", "pending")), permission, footer(4, 1, false)], asking);
  expect(held.live).toMatchObject({ kind: "tools", id: 2 });
  const done = shownRows([prompt, tools(2, call("a")), permission, footer(4, 1, false)], asking);
  expect(done.live).toBeNull();
});

test("a folded turn keeps the calls that failed after its last reply", () => {
  const reply: Row = { kind: "text", id: 4, text: "Done." };
  const folded = { ...options, folded: new Set([1]) };
  const rows = [prompt, footer(1, 1), tools(2, call("a", "failed")), reply, tools(5, call("b"), call("c", "failed"))];
  const { rows: shown } = shownRows(rows, folded);
  expect(shown.map((row) => row.id)).toEqual([0, 1, 4, 5]);
  expect(shown[3]).toMatchObject({ calls: [{ id: "c" }] });
  const bare = shownRows([prompt, footer(1, 1), reply, tools(5, call("c", "failed"))], folded);
  expect(bare.rows.map((row) => row.id)).toEqual([0, 4, 5]);
});

test("a folded turn keeps only its latest compaction", () => {
  const compacted = (id: number): Row => ({ kind: "divider", id, text: "Context compacted" });
  const reply: Row = { kind: "text", id: 6, text: "Done." };
  const folded = { ...options, folded: new Set([1]) };
  const ids = (rows: Row[], how: Parameters<typeof shownRows>[1]) => shownRows(rows, how).rows.map((row) => row.id);
  const worked = [prompt, footer(1, 1), tools(2, call("a")), compacted(3), tools(4, call("b")), compacted(5), reply];
  expect(ids(worked, folded)).toEqual([0, 1, 5, 6]);
  expect(ids(worked, options)).toEqual([0, 1, 2, 3, 4, 5, 6]);
  expect(ids([prompt, footer(1, 1), compacted(3), compacted(5), reply], folded)).toEqual([0, 3, 5, 6]);
});

const at = 0;
const records = (...events: Event[]) =>
  applyRecords(
    emptyThread,
    events.map((event) => ({ at, event })),
  ).rows;
const asks: Event = {
  type: "permission",
  request: 7,
  title: "Run it",
  options: [
    { id: "yes", name: "Allow", kind: "allow_once" },
    { id: "no", name: "Reject", kind: "reject_once" },
  ],
  tool: { toolCallId: "a" },
};

test("an answered approval shows as its call, which says when it was refused", () => {
  const rows = records(
    { type: "user", text: "Go", attachments: [] },
    { type: "turn_start" },
    {
      type: "tool_call",
      id: "a",
      title: "rm",
      kind: "execute",
      status: "pending",
      input: {},
      content: [],
      locations: [],
    },
    asks,
    { type: "answered", request: 7, answer: { outcome: { outcome: "selected", optionId: "no" } } },
  );
  const calls = rows.flatMap((row) => (row.kind === "tools" ? row.calls : []));
  expect(calls).toMatchObject([{ id: "a", declined: true }]);
  expect(shownRows(rows, options).rows.map((row) => row.kind)).not.toContain("permission");
  const alone = records({ type: "user", text: "Go", attachments: [] }, asks);
  expect(shownRows(alone, options).rows.map((row) => row.kind)).toContain("permission");
});
