import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, test } from "vitest";
import type { Event } from "./ipc";
import { applyRecords, emptyThread, foldLive, storedThread, type LiveThread, type Row } from "./thread";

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
