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
  openRequest,
  outputDiff,
  promptComments,
  singleChoice,
  storedThread,
  type LiveThread,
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

test("a full server replay clears stale status and configuration as well as messages", () => {
  const live = foldLive({ thread: emptyThread, seq: -1, working: false }, [
    { seq: 0, at: 1, event: { type: "turn_start" } },
    { seq: 1, at: 2, event: { type: "usage", cost: 9, used: 23, size: 50 } },
    {
      seq: 2,
      at: 3,
      event: {
        type: "commands",
        transcript: null,
        commands: [{ name: "test", description: "", hint: "", wait_for_turn: null }],
      },
    },
    { seq: 3, at: 4, event: { type: "replay" } },
  ]);
  expect(live.working).toBe(false);
  expect(live.thread).toMatchObject({ rows: [], cost: null, usage: null, commands: [], failed: false });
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

const update = (id: string, more: Partial<Extract<Event, { type: "tool_update" }>>): Event => ({
  type: "tool_update",
  id,
  status: null,
  title: null,
  content: null,
  output: null,
  input: null,
  ...more,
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

test("a send_to_user call shows its message as the agent's words, and keeps it after the turn and on a rejoin", () => {
  const events: Event[] = [
    { type: "user", text: "go", attachments: [] },
    { type: "turn_start" },
    call("ls"),
    call("s1", { title: "mcp__ade__send_to_user", input: { message: "**Halfway** there" } }),
    update("s1", { status: "completed" }),
    { type: "agent_text", text: "done" },
  ];
  expect(shown(fold(events))).toEqual([
    "user: go",
    "tools: ls (pending)",
    "sent: **Halfway** there",
    "text: done",
    "footer: running",
  ]);
  const ended: Event[] = [...events, { type: "turn_end", stop_reason: "end_turn", tokens: null }];
  const records = ended.map((event, seq) => ({ seq, at: seq, event }));
  expect(shown(storedThread(records, null).rows)).toEqual([
    "user: go",
    "footer: end_turn",
    "tools: ls (pending)",
    "sent: **Halfway** there",
    "text: done",
  ]);
  expect(findMatches(fold(ended), "halfway")).toEqual([{ row: 3, nth: 0 }]);
});

test("a send_to_user message that comes late fills its row; a failed send is a failed call", () => {
  const late = fold([
    call("s1", { title: "send_to_user", input: null }),
    update("s1", { input: { message: "late" } }),
    call("s2", { title: "t3-code.send_to_user", input: { message: "lost" } }),
    update("s2", { status: "failed" }),
    call("s3", { title: "send_to_user_draft", input: { message: "not a send" } }),
  ]);
  expect(shown(late)).toEqual(["sent: late", "tools: t3-code.send_to_user (failed), send_to_user_draft (pending)"]);
});

test("the transient compaction status ends with success, failure, or cancellation and keeps unrelated rows", () => {
  const start: Event[] = [
    { type: "user", text: "Compacting context...", attachments: [] },
    { type: "turn_start" },
    { type: "notice", text: "Compacting context..." },
    { type: "notice", text: "Another notice." },
  ];
  expect(shown(fold(start))).toContain("note: Compacting context...");
  const done = shown(fold([...start, { type: "compacted" }]));
  expect(done).toEqual([
    "user: Compacting context...",
    "note: Another notice.",
    "divider: Compacted the conversation",
    "footer: running",
  ]);
  for (const reason of ["error", "cancelled", "end_turn"]) {
    const ended = shown(fold([...start, { type: "turn_end", stop_reason: reason, tokens: null }]));
    expect(ended).toEqual(["user: Compacting context...", `footer: ${reason}`, "note: Another notice."]);
  }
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

test("/clear puts New session where another handoff names its agents, and an app's note shows nothing", () => {
  const rows = fold([
    { type: "app_context", call: "c1", text: "Row 2 is picked" },
    { type: "handoff", from: "Codex", to: "Codex" },
    { type: "handoff", from: "Codex", to: "Codex", fresh: true },
  ]);
  expect(shown(rows)).toEqual(["divider: Handed off from Codex to Codex", "divider: New session"]);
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

test("interactive resources keep the result of their own call, even when two tools return the same document", () => {
  const resource = { uri: "ui://server/chart", mimeType: "text/html;profile=mcp-app", text: "<p>Chart</p>" };
  const content = [{ type: "content", content: { type: "resource", resource } }];
  const rows = fold([
    call("one", { input: { filter: 1 }, content }),
    { type: "tool_update", id: "one", status: "completed", title: null, content: null, output: "42", input: null },
    call("two", { input: { filter: 2 }, content }),
    { type: "tool_update", id: "two", status: "failed", title: null, content, output: "offline", input: null },
  ]);
  const apps = rows.flatMap((row) => (row.kind === "html" && row.app ? [row.app] : []));
  expect(apps).toMatchObject([
    { key: "one:ui://server/chart", input: { filter: 1 }, result: { content: [{ type: "text", text: "42" }] } },
    {
      key: "two:ui://server/chart",
      input: { filter: 2 },
      result: { content: [{ type: "text", text: "offline" }], isError: true },
    },
  ]);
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

test("an edit's output is a diff only when every row has a mark and an anchor", () => {
  const output = " ...\n aBcD│2\n-eFgH│3\n+iJkL│three\n ...\n\n[1 error in pears.ts]\n- fix it";
  expect(outputDiff(output)).toEqual([
    [" ", "..."],
    [" ", "2"],
    ["-", "3"],
    ["+", "three"],
    [" ", "..."],
  ]);
  expect(outputDiff("-aBcD│a\u2028b\n+eFgH│a\rb")).toEqual([
    ["-", "a\u2028b"],
    ["+", "a\rb"],
  ]);
  for (const other of ["", "- one\n- two", " aBcD│2", "+aBcD│2\nWrote 1 line"]) expect(outputDiff(other)).toEqual([]);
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

test("the rows of a replay are told from the ones after it, also when the window opens in the middle of one", () => {
  const user = (text: string): Event => ({ type: "user", text, attachments: [] });
  const events = (list: Event[]) => list.map((event, seq) => ({ seq, at: seq, event }));
  const replayed = (list: Event[], stored = 0) => {
    const records = events(list);
    const before = storedThread(records.slice(0, stored), null);
    const { thread } = foldLive({ thread: before, seq: stored - 1, working: false }, records.slice(stored));
    const prompts = thread.rows.filter((row) => row.kind === "user");
    return prompts.map((row) => row.id < (thread.replayedTo ?? 0));
  };
  const start: Event = { type: "started", agent_session: "s", resumed: false, version: "" };
  // A session server names the session first and is up once its history is sent.
  const served = [{ type: "replay" } as Event, start, user("old"), user("older"), { type: "link", up: true } as Event];
  expect(replayed(served.slice(0, 4))).toEqual([true, true]);
  for (const stored of [0, 3]) expect(replayed([...served, user("new")], stored)).toEqual([true, true, false]);
  // An agent that loads its session starts after the history.
  expect(replayed([{ type: "replay" }, user("old"), { ...start, resumed: true }, user("new")])).toEqual([true, false]);
  expect(replayed([start, user("new")])).toEqual([false]);
});

test("a whole turn that comes at once has the usage limits read again", () => {
  // The view reads them again when this number or `working` changes, and here nobody sees it work.
  const turn: Event[] = [{ type: "turn_start" }, { type: "turn_end", stop_reason: "end_turn", tokens: null }];
  const before = { thread: emptyThread, seq: -1, working: false };
  const after = foldLive(
    before,
    turn.map((event, seq) => ({ seq, at: seq, event })),
  );
  expect(after.working).toBe(false);
  expect(after.thread.limitsRevision).not.toBe(before.thread.limitsRevision);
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

  test("a <details> section is one block, its blank lines and all", () => {
    const text = "Intro\n\n<details>\n<summary>Log</summary>\n\nline 1\n\nline 2\n\n</details>\n\nAfter";
    expect(splitBlocks(text)).toEqual([
      "Intro",
      "<details>\n<summary>Log</summary>\n\nline 1\n\nline 2\n\n</details>",
      "After",
    ]);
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

test("cancelled questions stay closed when a new terminal turn arrives", () => {
  const request = {
    type: "question",
    request: "q1",
    message: "Ready?",
    schema: { properties: { ready: { type: "boolean" } } },
  } as const;
  const rows = fold([
    { type: "turn_start" },
    request,
    { type: "turn_end", stop_reason: "cancelled", tokens: null },
    { type: "turn_start" },
  ]);
  expect(openRequest(rows)).toBeUndefined();
  const next = openRequest(fold([{ type: "turn_start" }, request]));
  expect(next?.kind === "question" && next.schema).toEqual(request.schema);
});

test("link loss is visible until the server confirms the reconnection", () => {
  const lost = applyRecords(emptyThread, [{ at: 1, event: { type: "link", up: false } }]);
  expect(lost.offline).toBe(true);
  expect(applyRecords(lost, [{ at: 2, event: { type: "link", up: true } }]).offline).toBe(false);
});

describe("the turn each row is in (feedback cards, T3 Code's FeedbackRequestCard)", () => {
  test("a prompt's seq names its turn; a turn_start names only a turn no prompt began", () => {
    const records: { at: number; seq: number; event: Event }[] = [
      { at: 100, seq: 1, event: { type: "user", text: "Build", attachments: [] } as Event },
      { at: 101, seq: 2, event: { type: "turn_start" } as Event },
      { at: 102, seq: 3, event: { type: "turn_end", stop_reason: "end_turn", tokens: null } as Event },
      { at: 103, seq: 4, event: { type: "turn_start" } as Event },
    ];
    const rows = applyRecords(emptyThread, records).rows;
    const prompt = rows.find((row) => row.kind === "user");
    expect(prompt).toMatchObject({ seq: 1, at: 100 });
    const footers = rows.filter((row) => row.kind === "footer");
    expect(footers.map((row) => row.kind === "footer" && row.turn)).toEqual([undefined, 4]);
  });
});

test("only successful ADE visual calls recover flattened CLI content", () => {
  const html = "<h1>Test</h1>";
  const title = "mcp__ade-visual__html_render preview";
  const input = { html };
  const flattened = [{ type: "content", content: { type: "text", text: html } }];
  for (const event of [
    call("pending", { title, input }),
    call("failed", { title, input, status: "failed" }),
    call("other", { title: "other", input, status: "completed", content: flattened }),
  ]) {
    expect(fold([event]).some((row) => row.kind === "html")).toBe(false);
  }
  expect(
    fold([
      call("render", { title, input }),
      {
        type: "tool_update",
        id: "render",
        status: "completed",
        title: null,
        content: flattened,
        output: null,
        input: null,
      },
    ]).filter((row) => row.kind === "html"),
  ).toMatchObject([{ html }]);
});

test("ACP permission cards follow the exact parent tool or step in this turn only", () => {
  const permission = (request: string, tool: Extract<Event, { type: "permission" }>["tool"]): Event => ({
    type: "permission",
    request,
    tool,
    title: "Check",
    options: [],
  });
  const rows = fold([
    { type: "turn_start" },
    call("one", { kind: "subagent", title: "A" }),
    call("step", { parent: "one" }),
    call("two", { kind: "subagent", title: "B" }),
    permission("step-request", { toolCallId: "step" }),
    permission("direct", { _meta: { claudeCode: { parentToolUseId: "two" } } }),
    permission("unknown", { toolCallId: "missing" }),
    { type: "turn_end", stop_reason: "end_turn", tokens: null },
    { type: "turn_start" },
    permission("next", { toolCallId: "step" }),
  ]);
  expect(rows.filter((row) => row.kind === "permission").map((row) => row.subagent)).toEqual([
    "A",
    "B",
    undefined,
    undefined,
  ]);
});
