import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, test } from "vitest";
import type { Event } from "./ipc";
import {
  answerLabel,
  applyRecords,
  diffLines,
  emptyThread,
  findMatches,
  foldLive,
  mentions,
  promptComments,
  singleChoice,
  storedThread,
  type Row,
} from "./thread";
import { finishedBlocks, splitBlocks } from "./thread-view";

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

/** Each row as one line, the way the gpui tests list a thread. */
const shown = (rows: Row[]) =>
  rows.map((row) => {
    switch (row.kind) {
      case "user":
      case "text":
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

const call = (id: string, more: Partial<Extract<Event, { type: "tool_call" }>> = {}): Event => ({
  type: "tool_call",
  id,
  title: id,
  kind: "execute",
  status: "pending",
  input: {},
  content: [],
  locations: [],
  ...more,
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

test("the visit line sits before the first shown event after the seen one, and not at all with none", () => {
  const events: Event[] = [
    { type: "user", text: "one", attachments: [] },
    { type: "agent_text", text: "a" },
    { type: "usage", used: 1, size: 2, cost: null },
    { type: "user", text: "two", attachments: [] },
  ];
  const records = events.map((event, seq) => ({ seq, at: seq, event }));
  expect(shown(storedThread(records, 1).rows)).toEqual([
    "user: one",
    "text: a",
    "divider: New since your last visit",
    "user: two",
  ]);
  expect(shown(storedThread(records, 3).rows)).not.toContain("divider: New since your last visit");
  expect(shown(storedThread(records, null).rows)).toHaveLength(3);
});

test("find lists each match by its row and its place in the row, in either case", () => {
  const rows = fold([
    { type: "user", text: "Fix the Build", attachments: [] },
    call("cargo build"),
    { type: "agent_text", text: "The build passes; build again later." },
  ]);
  expect(findMatches(rows, "BUILD")).toEqual([
    { row: 0, nth: 0 },
    { row: 1, nth: 0 },
    { row: 2, nth: 0 },
    { row: 2, nth: 1 },
  ]);
  expect(findMatches(rows, "")).toEqual([]);
});

test("rows a record leaves alone stay the same objects, so their view skips the render", () => {
  const first = applyRecords(emptyThread, [
    { at: 0, event: { type: "user", text: "hi", attachments: [] } },
    { at: 0, event: { type: "agent_text", text: "a" } },
  ]);
  const next = applyRecords(first, [{ at: 1, event: { type: "agent_text", text: "b" } }]);
  expect(next.rows[0]).toBe(first.rows[0]);
  expect(next.rows[1]).not.toBe(first.rows[1]);
  expect(next.rows[1].kind === "text" && next.rows[1].text).toBe("ab");
  expect(first.rows[1].kind === "text" && first.rows[1].text).toBe("a");
});

test("the turn row sits under the reply while it runs and heads the turn once it ends", () => {
  const events: Event[] = [
    { type: "user", text: "go", attachments: [] },
    { type: "turn_start" },
    { type: "agent_text", text: "working on it" },
  ];
  expect(shown(fold(events))).toEqual(["user: go", "text: working on it", "footer: running"]);
  const ended = fold([...events, { type: "turn_end", stop_reason: "end_turn", tokens: null }], (ix) => ix * 1000);
  expect(shown(ended)).toEqual(["user: go", "footer: end_turn", "text: working on it"]);
  const footer = ended[1];
  expect(footer.kind === "footer" && footer.ended!.at - footer.started).toBe(2000);
});

test("the worktree steps share one line until the first prompt", () => {
  const notice = (text: string): Event => ({ type: "notice", text });
  const rows = fold([
    notice("Creating the worktree"),
    notice("Running setup"),
    { type: "user", text: "go", attachments: [] },
    notice("Compacting"),
    notice("Compacted"),
  ]);
  expect(shown(rows)).toEqual(["note: Running setup", "user: go", "note: Compacting", "note: Compacted"]);
});

test("a recorded subagent shows as one card whose steps hold its calls", () => {
  const rows = fold([
    call("agent", { kind: "subagent", title: "Count files in directory" }),
    call("ls", { title: "ls /tmp/ade-m9-sub", parent: "agent" }),
    call("back", { title: "SubagentHandback", kind: "other", input: { message: "2 files" }, parent: "agent" }),
    { type: "tool_update", id: "agent", status: "completed", title: null, content: null, output: null, input: null },
  ]);
  expect(rows.map((row) => row.kind)).toEqual(["subagent"]);
  const card = rows[0];
  if (card.kind !== "subagent") throw new Error("a subagent card");
  expect(card.call.status).toBe("completed");
  expect(card.steps.map((step) => step.title)).toEqual(["ls /tmp/ade-m9-sub", "SubagentHandback"]);
});

test("a late input reaches its call, and the agent's own mode change gets a divider", () => {
  const mode = {
    id: "mode",
    name: "Mode",
    category: "mode",
    current: "plan",
    via_mode: true,
    choices: ["plan", "ask"].map((value) => ({ value, name: value, description: "" })),
  };
  const rows = fold([
    { type: "config", options: [mode] },
    call("t1"),
    { type: "tool_update", id: "t1", status: null, title: null, content: null, output: null, input: { command: "ls" } },
    { type: "mode", id: "ask" },
  ]);
  const tools = rows[0];
  expect(tools.kind === "tools" && tools.calls[0].input).toEqual({ command: "ls" });
  expect(shown(rows).slice(1)).toEqual(["divider: Mode: ask"]);
});

test("the agent's replay replaces the prompts ADE typed into a TUI", () => {
  const rows = fold([
    { type: "user", text: "typed", attachments: [] },
    { type: "replay" },
    { type: "user", text: "replayed", attachments: [] },
    { type: "started", agent_session: "s", resumed: true, version: "" },
  ]);
  expect(shown(rows)).toEqual(["user: replayed", "divider: Resumed the agent's session"]);
});

test("an HTML render shows as one frame row, though the call's update repeats it", () => {
  const html = (text: string) => ({
    type: "resource",
    resource: { uri: "ui://app", mimeType: "text/html;profile=mcp-app", text },
  });
  const content = [{ type: "content", content: html("<p>app</p>") }];
  const rows = fold([
    call("t1", { content }),
    { type: "tool_update", id: "t1", status: "completed", title: null, content, output: null, input: null },
    call("t2", {
      content: [{ type: "content", content: { type: "resource", resource: { mimeType: "text/plain", text: "a" } } }],
    }),
  ]);
  expect(rows.filter((row) => row.kind === "html").map((row) => row.kind === "html" && row.html)).toEqual([
    "<p>app</p>",
  ]);
});

test("an answer marks its permission with the name of the picked option", () => {
  const options = [{ id: "acceptForSession", name: "Allow this command for the session", kind: "allow_always" }];
  const picked = (optionId: string) => ({ outcome: { outcome: "selected", optionId } });
  expect(answerLabel(picked("acceptForSession"), options)).toBe("Allow this command for the session");
  expect(answerLabel(picked("allow_once"), options)).toBe("allow once");
  const request = { id: 7 };
  const rows = fold([
    { type: "permission", request, title: "Run ls", options, tool: {} },
    { type: "answered", request, answer: picked("acceptForSession") },
  ]);
  expect(rows[0].kind === "permission" && rows[0].answer).toBe("Allow this command for the session");
});

test("a plan question is one choice with titles", () => {
  const schema = {
    properties: {
      plan: {
        oneOf: [
          { const: "yes", title: "Implement" },
          { const: "no", title: "Keep planning" },
        ],
      },
    },
  };
  expect(singleChoice(schema)).toEqual([
    "plan",
    [
      ["yes", "Implement"],
      ["no", "Keep planning"],
    ],
  ]);
  expect(singleChoice({ properties: { a: { enum: ["x"] }, b: { enum: ["y"] } } })).toBeNull();
});

test("a diff preview keeps the changed lines and two around them", () => {
  const old = "1\n2\n3\n4\n5\n6\n7\n";
  expect(diffLines(old, "1\n2\n3\nfour\n5\n6\n7\n")).toEqual([
    [" ", "2"],
    [" ", "3"],
    ["-", "4"],
    ["+", "four"],
    [" ", "5"],
    [" ", "6"],
  ]);
  expect(diffLines(old, old)).toEqual([]);
});

test("mentions are files, skills and session links", () => {
  const found = mentions(
    "look at @src/main.rs, and @ade/Cargo.toml @opus with $review-pr, see ade://session/abc. Costs $5",
  );
  expect(found).toEqual([
    { kind: "file", value: "src/main.rs" },
    { kind: "file", value: "ade/Cargo.toml" },
    { kind: "skill", value: "review-pr" },
    { kind: "session", value: "abc" },
  ]);
});

test("a prompt from diff comments reads back as its comments, a typed one as none", () => {
  const prompt =
    "Review comments on your changes. Address each one:\n\n- a.rs (removed line 1): why: gone?\n- b.rs:3: name it\n  - and\n  test it";
  expect(promptComments(prompt)).toEqual([
    ["a.rs (removed line 1)", "why: gone?"],
    ["b.rs:3", "name it\n- and\ntest it"],
  ]);
  expect(promptComments("fix the build")).toBeNull();
});

test("live records fold once: those a refetch already holds are skipped, and a turn's bounds set working", () => {
  const record = (seq: number, event: Event) => ({ seq, at: seq, event });
  const stored = storedThread([record(0, { type: "user", text: "go", attachments: [] })], null);
  let live = { thread: stored, seq: 0, working: false };
  live = foldLive(live, [record(0, { type: "user", text: "go", attachments: [] }), record(1, { type: "turn_start" })]);
  expect(live.working).toBe(true);
  live = foldLive(live, [record(2, { type: "agent_text", text: "done" })]);
  live = foldLive(live, [
    record(2, { type: "agent_text", text: "done" }),
    record(3, { type: "turn_end", stop_reason: "end_turn", tokens: null }),
  ]);
  expect(live.working).toBe(false);
  expect(shown(live.thread.rows).filter((row) => !row.startsWith("footer"))).toEqual(["user: go", "text: done"]);
});

test("the last usage report is the context window the composer's meter shows", () => {
  const thread = applyRecords(emptyThread, [
    { at: 0, event: { type: "usage", used: 1_000, size: 200_000, cost: 0.5 } },
    { at: 1, event: { type: "usage", used: 9_000, size: 200_000, cost: null } },
  ]);
  expect([thread.usage, thread.cost]).toEqual([{ used: 9_000, size: 200_000 }, 0.5]);
});

describe("markdown blocks", () => {
  test("a blank line ends a block, except inside a fence, a list or before an indented line", () => {
    const text = "One\n\n```\na\n\nb\n```\n\n- x\n\n- y\n\n  more\n\nTwo";
    expect(splitBlocks(text)).toEqual(["One", "```\na\n\nb\n```", "- x\n\n- y\n\n  more", "Two"]);
  });

  test("the last block is the one still streaming", () => {
    expect(splitBlocks("Done\n\nStill wri")).toEqual(["Done", "Still wri"]);
  });

  test("finished blocks gather in groups of 8 and, with the open one, give back the text", () => {
    const text = Array.from({ length: 11 }, (_, n) => `block ${n}`).join("\n\n");
    const { finished, tail } = finishedBlocks(text);
    expect(finished.map(([key]) => key)).toEqual(["group 0", "block 8", "block 9"]);
    expect(tail).toBe("block 10");
    expect([...finished.map(([, block]) => block), tail].join("\n\n")).toBe(text);
  });
});
