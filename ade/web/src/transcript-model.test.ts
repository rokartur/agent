// What the transcript shows of a thread's rows and what each row offers (CHAT-45, 53, 54, 55, 60, 65, 68, 69).
import { describe, expect, test } from "vitest";
import type { Call, Row, TurnEnd } from "./thread";
import {
  citationOf,
  feedbackPlaces,
  forkTurns,
  lastTurnError,
  openingRow,
  pinMode,
  promptsBefore,
  retryOf,
  runningFrom,
  shownRows,
  sourceOf,
  stepTurn,
  truncation,
  turnStarts,
  turnsThrough,
  visibleText,
  type StreamingMode,
  type ToolCallsMode,
} from "./transcript-model";

let next = 0;
const id = () => next++;
const user = (text: string, rowId = id()): Row => ({ id: rowId, kind: "user", text, attachments: [] });
const text = (body: string, rowId = id()): Row => ({ id: rowId, kind: "text", text: body });
const call = (title: string, status = "completed"): Call => ({
  id: title,
  title,
  kind: "execute",
  status,
  input: null,
  content: [],
  output: null,
});
const tools = (...calls: Call[]): Row => ({ id: id(), kind: "tools", calls });
const ended = (reason = "end_turn"): TurnEnd => ({ at: 9, reason, tokens: null, cost: null });
const footer = (start: number, end: TurnEnd | null = ended()): Row => ({
  id: id(),
  kind: "footer",
  started: 0,
  start,
  costBefore: null,
  compacted: false,
  ended: end,
});
const banner = (body: string, rowId = id()): Row => ({ id: rowId, kind: "banner", text: body, rateLimit: false });

/** Each shown row as `kind: text`, the way thread.test.ts lists a thread. */
const list = (rows: readonly Row[]) =>
  rows.map((row) => {
    if (row.kind === "tools") return `tools: ${row.calls.map((call) => call.title).join(", ")}`;
    if ("text" in row) return `${row.kind}: ${row.text}`;
    return row.kind === "footer" ? `footer: ${row.ended?.reason ?? "running"}` : row.kind;
  });

const show = (rows: Row[], toolCalls: ToolCallsMode, more: { streaming?: StreamingMode; finding?: boolean } = {}) =>
  list(shownRows(rows, { toolCalls, streaming: more.streaming ?? "live", finding: more.finding ?? false }).rows);

test("the open Agent question replaces only its own running tool preview, with the original row indices", () => {
  const ask = { ...call("AskUserQuestion {}", "in_progress"), input: { questions: [{ question: "Which colour?" }] } };
  const form: Row = {
    id: id(),
    kind: "question",
    request: "question-1",
    message: "Which colour?",
    field: "",
    choices: [],
    proposal: false,
    answer: null,
    schema: { properties: { q0: { description: "Which colour?" } } },
  };
  expect(show([form, banner("Provider error")], "zen")).toEqual(["question", "banner: Provider error"]);
  const row = tools(ask);
  const end = footer(1, null);
  const rows = [user("pick"), row, form, end];
  const shown = shownRows(rows, { toolCalls: "all", streaming: "live", finding: false });
  expect(shown.rows.map((item) => item.kind)).toEqual(["user", "footer", "question"]);
  expect(sourceOf(shown, 2)).toBe(2);
  expect(show([tools(call("ls"), ask), form, footer(0, null)], "all")).toEqual([
    "footer: running",
    "tools: ls",
    "question",
  ]);
  expect(show(rows, "failed")).not.toContain("tools: AskUserQuestion {}");
  expect(show([row, { ...form, answer: "answered" }, footer(0, null)], "all")).toContain("tools: AskUserQuestion {}");
  expect(show([row, form], "all")).toContain("tools: AskUserQuestion {}");
  expect(show([tools({ ...ask, status: "failed" }), form, footer(0, null)], "failed")).toContain(
    "tools: AskUserQuestion {}",
  );
  const another = { ...ask, input: { questions: [{ question: "Another?" }] } };
  expect(show([tools(another), form, footer(0, null)], "all")).toContain("tools: AskUserQuestion {}");
});

/** Two finished turns, then one running: work, an intermediate reply, the last reply. */
function thread() {
  const rows: Row[] = [user("one"), footer(1), { id: id(), kind: "thought", text: "hmm" }];
  rows.push(tools(call("ls"), call("cargo build", "failed")), text("first look"), text("answer one"));
  rows.push(user("two"), footer(7), { id: id(), kind: "plan", entries: [] }, tools(call("cat")), text("answer two"));
  rows.push({ id: id(), kind: "permission", request: 1, title: "Allow rm", options: [], tool: null, answer: "Deny" });
  rows.push(user("three"), tools(call("grep", "in_progress"), call("sed")), text("still typing"));
  rows.push(footer(13, null));
  return rows;
}

describe("rows above a /clear (CMD-02)", () => {
  const rows = [user("old", -3), text("old reply", -2), { id: -1, kind: "divider", text: "New session" } as Row];
  rows.push(user("new"), text("new reply"), user("newer"));

  test("count in no prompt index, turn, fork, retry or opening row", () => {
    expect(promptsBefore(rows, 5)).toBe(1);
    expect(turnsThrough(rows, 4)).toBe(1);
    expect(turnStarts(rows)).toEqual([3, 5]);
    expect(openingRow(rows)).toBe(5);
    expect(openingRow(rows.slice(0, 3))).toBeNull();
    expect(forkTurns(rows, 1)).toBeNull();
    expect(forkTurns(rows, 4)).toBe(1);
    expect(retryOf([user("old", -2), banner("failed", -1)], 1)).toBeNull();
  });
});

describe("tool calls in chat (CHAT-53)", () => {
  test("all shows every row, the running turn's head right after its prompt", () => {
    const rows = thread();
    const shown = shownRows(rows, { toolCalls: "all", streaming: "live", finding: false });
    expect(list(shown.rows).slice(12)).toEqual([
      "user: three",
      "footer: running",
      "tools: grep, sed",
      "text: still typing",
    ]);
    expect(shown.rows).toHaveLength(rows.length);
    expect(sourceOf(shown, 4)).toBe(4);
    expect(sourceOf(shown, 13)).toBe(15);
    expect(sourceOf(shown, 14)).toBe(13);
    const done = rows.slice(0, 12);
    expect(shownRows(done, { toolCalls: "all", streaming: "live", finding: false }).rows).toEqual(done);
  });

  test("hide successful keeps a call while it runs and once it fails", () => {
    expect(show(thread(), "failed")).toEqual([
      "user: one",
      "footer: end_turn",
      "thought: hmm",
      "tools: cargo build",
      "text: first look",
      "text: answer one",
      "user: two",
      "footer: end_turn",
      "plan",
      "text: answer two",
      "permission",
      "user: three",
      "footer: running",
      "tools: grep",
      "text: still typing",
    ]);
  });

  test("hide all hides every call; approvals stay", () => {
    expect(show(thread(), "none").filter((row) => row.startsWith("tools") || row === "permission")).toEqual([
      "permission",
    ]);
  });

  test("zen keeps prompts, each finished turn's last reply, approvals and turn rows", () => {
    expect(show(thread(), "zen")).toEqual([
      "user: one",
      "footer: end_turn",
      "text: answer one",
      "user: two",
      "footer: end_turn",
      "text: answer two",
      "permission",
      "user: three",
      "footer: running",
    ]);
  });

  test("find reveals hidden replies, never hidden calls, so every match is drawn", () => {
    const shown = show(thread(), "zen", { finding: true });
    expect(shown).toContain("text: first look");
    expect(shown).toContain("text: still typing");
    expect(shown.some((row) => row.startsWith("tools"))).toBe(false);
  });

  test("a filtered row is the same object while its calls do not change", () => {
    const rows = thread();
    const one = shownRows(rows, { toolCalls: "failed", streaming: "live", finding: false });
    const two = shownRows([...rows], { toolCalls: "failed", streaming: "live", finding: false });
    expect(two.rows[3]).toBe(one.rows[3]);
  });

  test("a folded turn shows its head and its last reply; an answered approval folds, a question stays", () => {
    const rows = thread();
    const head = rows[7].id;
    const shown = shownRows(rows, { toolCalls: "all", streaming: "live", finding: false, folded: new Set([head]) });
    expect(list(shown.rows).slice(6, 10)).toEqual(["user: two", "footer: end_turn", "text: answer two", "user: three"]);
    expect(sourceOf(shown, 8)).toBe(10);

    const asked: Row[] = [user("ask"), footer(1), tools(call("ls")), text("which?"), text("done")];
    asked.splice(4, 0, {
      id: id(),
      kind: "question",
      request: 2,
      message: "Which?",
      schema: null,
      field: "choice",
      choices: [],
      proposal: false,
      answer: "This",
    });
    const folded = new Set([asked[1].id]);
    expect(list(shownRows(asked, { toolCalls: "all", streaming: "live", finding: false, folded }).rows)).toEqual([
      "user: ask",
      "footer: end_turn",
      "question",
      "text: done",
    ]);
  });

  test("EVT-10 a live CLI summary remains even when its turn has no work to fold", () => {
    const head = footer(1);
    if (head.kind !== "footer") throw Error("not a footer");
    expect(show([user("hi"), { ...head, timing: { elapsed: 350, session: 1900 } }, text("hello")], "all")).toEqual([
      "user: hi",
      "footer: end_turn",
      "text: hello",
    ]);
  });

  test("a finished turn with nothing to fold has no head, unless it was stopped (CHAT-57)", () => {
    const shown = (reason: string) => show([user("hi"), footer(1, ended(reason)), text("hello"), user("again")], "all");
    expect(shown("end_turn")).toEqual(["user: hi", "text: hello", "user: again"]);
    expect(shown("error")).toEqual(["user: hi", "text: hello", "user: again"]);
    expect(shown("cancelled")).toEqual(["user: hi", "footer: cancelled", "text: hello", "user: again"]);
    expect(show([user("hi"), footer(1, ended()), text("hello")], "zen")).toContain("footer: end_turn");
  });
});

describe("response streaming (CHAT-45)", () => {
  test("live shows every chunk, paragraph the finished blocks, turn nothing until the turn ends", () => {
    const reply = "Done.\n\n```ts\nconst a = 1;\n```\n\nStill wri";
    expect(visibleText(reply, "live", true)).toBe(reply);
    expect(visibleText(reply, "paragraph", true)).toBe("Done.\n\n```ts\nconst a = 1;\n```");
    expect(visibleText(reply, "turn", true)).toBe("");
    expect(visibleText(reply, "turn", false)).toBe(reply);
    expect(visibleText(reply, "paragraph", false)).toBe(reply);
  });

  test("turn hides the running turn's replies, not the finished turns'", () => {
    expect(show(thread(), "all", { streaming: "turn" })).not.toContain("text: still typing");
    expect(show(thread(), "all", { streaming: "turn" })).toContain("text: answer two");
  });

  test("a change during a turn applies from the next turn", () => {
    let pin = pinMode({ turn: null, mode: "live" }, 4, "paragraph");
    expect(pin.mode).toBe("paragraph");
    pin = pinMode(pin, 4, "turn");
    expect(pin.mode).toBe("paragraph");
    expect(pinMode(pin, 9, "turn").mode).toBe("turn");
  });

  test("the running turn starts after its prompt, or at its start for a woken turn", () => {
    const rows = thread();
    expect(runningFrom(rows)).toBe(13);
    expect(runningFrom(rows.slice(0, 12))).toBe(12);
    const woken = [user("one"), footer(1), text("a"), { id: id(), kind: "note", text: "woke" } as Row, footer(4, null)];
    expect(runningFrom(woken)).toBe(4);
  });
});

describe("turns (CHAT-55, CHAT-60)", () => {
  test("a thread opens at its last prompt, or at the end with none", () => {
    expect(openingRow(thread())).toBe(12);
    expect(openingRow([text("hello")])).toBeNull();
  });

  test("previous and next step from the row at the top of the view", () => {
    const starts = turnStarts(thread());
    expect(starts).toEqual([0, 6, 12]);
    expect(stepTurn(starts, 6, -1)).toBe(0);
    expect(stepTurn(starts, 8, -1)).toBe(6);
    expect(stepTurn(starts, 0, -1)).toBeNull();
    expect(stepTurn(starts, 6, 1)).toBe(12);
    expect(stepTurn(starts, 12, 1)).toBeNull();
  });
});

describe("actions on a reply (CHAT-54, CHAT-65, CHAT-69)", () => {
  test("a fork holds the prompts up to and including the reply's turn; a running reply has none", () => {
    const rows = thread();
    expect(forkTurns(rows, 5)).toBe(1);
    expect(forkTurns(rows, 10)).toBe(2);
    expect(forkTurns(rows, 14)).toBeNull();
    expect(forkTurns(rows, 2)).toBeNull();
    expect(forkTurns([text("before any prompt")], 0)).toBeNull();
  });

  test("an error row retries the last turn's prompt once the turn is over", () => {
    const rows = [user("one"), footer(1, ended("error")), banner("Provider error")];
    expect(retryOf(rows, 2)).toEqual({ prompt: "one", nth: 0, attachments: [] });
    const withFiles: Row = { id: id(), kind: "user", text: "same", attachments: ["memory://prompt-file"] };
    const repeated = [user("same"), withFiles, footer(2, ended("error")), banner("Provider error")];
    expect(retryOf(repeated, 3)).toEqual({ prompt: "same", nth: 1, attachments: ["memory://prompt-file"] });
    expect(retryOf([...repeated, user("same")], 3)).toBeNull();
    expect(retryOf([...rows, user("two")], 2)).toBeNull();
    expect(retryOf([...rows, footer(3, null)], 2)).toBeNull();
    expect(retryOf([banner("before")], 0)).toBeNull();
    expect(lastTurnError(rows)).toBe(rows[2]);
    expect(lastTurnError([...rows, user("two")])).toBeNull();
    expect(lastTurnError([user("x"), { ...banner("slow down"), rateLimit: true } as Row])).toBeNull();
  });

  test("a citation quotes each line and names its row and turns", () => {
    const rows = thread();
    expect(citationOf("s", rows, 10, "answer\n\ntwo")).toEqual({
      session: "s",
      row: rows[10].id,
      turns: 2,
      text: "answer\n\ntwo",
      markdown: "> answer\n>\n> two",
    });
  });
});

test("a record Rust cut to fit names the size it cut (CHAT-51)", () => {
  expect(truncation({ command: "ls", content: [{ text: "x".repeat(10) + "…[truncated 12.3 MB]" }] })).toBe("12.3 MB");
  expect(truncation({ command: "echo '[truncated 1 MB]'" })).toBeNull();
  expect(truncation(null)).toBeNull();
});

describe("feedback cards (T3 Code's FeedbackRequestCard rows)", () => {
  const prompt = (body: string, seq: number): Row => ({ ...user(body), seq }) as Row;

  test("a card follows the last shown row of the turn it names; one of a turn no longer shown goes last", () => {
    const rows: Row[] = [prompt("one", 1), footer(1), tools(call("ls")), text("answer one"), prompt("two", 9)];
    rows.push(text("answer two"));
    const folded = new Set([rows[1].id]);
    const shown = shownRows(rows, { toolCalls: "all", streaming: "live", finding: false, folded });
    const cards = [
      { id: "a", turn: 1 },
      { id: "b", turn: 9 },
      { id: "c", turn: 4 },
    ];
    const places = feedbackPlaces(rows, shown, cards);
    expect(list(shown.rows)).toEqual([
      "user: one",
      "footer: end_turn",
      "text: answer one",
      "user: two",
      "text: answer two",
    ]);
    expect([...places.after]).toEqual([
      [2, [cards[0]]],
      [4, [cards[1]]],
    ]);
    expect(places.end).toEqual([cards[2]]);
  });

  test("a turn no prompt began is named by its turn_start, while it runs and once it ends", () => {
    const trigger = (start: number, seq: number, end: TurnEnd | null): Row =>
      ({ ...footer(start, end), turn: seq }) as Row;
    const rows: Row[] = [prompt("one", 1), text("answer one"), trigger(2, 5, ended()), text("woke")];
    const card = { id: "a", turn: 5 };
    // Zen shows the turn's head and its last reply.
    const done = feedbackPlaces(rows, shownRows(rows, { toolCalls: "zen", streaming: "live", finding: false }), [card]);
    expect([...done.after]).toEqual([[2, [card]]]);

    const live: Row[] = [prompt("one", 1), text("answer one"), text("woke"), trigger(2, 5, null)];
    const shown = shownRows(live, { toolCalls: "all", streaming: "live", finding: false });
    expect(list(shown.rows)).toEqual(["user: one", "text: answer one", "footer: running", "text: woke"]);
    expect([...feedbackPlaces(live, shown, [card]).after]).toEqual([[3, [card]]]);
  });
});

describe("results the user sees, whatever folds or hides the calls", () => {
  const page = (): Call => ({
    id: "page",
    title: 'Page {"title":"Plan"}',
    kind: "other",
    status: "completed",
    input: { title: "Plan", html: "<h1>Plan</h1>" },
    content: [],
    output: null,
  });
  const cards = (row: Row) =>
    row.kind === "tools" ? `cards: ${(row.cards ?? []).map((call) => call.title).join()}` : "";

  test("a folded turn keeps a Page's card, its MCP app, its frame, its image and its report", () => {
    const sent = page();
    const rows: Row[] = [user("show"), footer(1), tools(call("ls"), sent)];
    rows.push({ id: id(), kind: "html", html: "<p>app</p>", app: { key: "k" } as never });
    rows.push(
      { id: id(), kind: "html", html: "<p>frame</p>" },
      { id: id(), kind: "image", mime: "image/png", data: "" },
    );
    rows.push({ id: id(), kind: "report", session: "s", title: "child", text: "done" }, text("shown"));
    const shown = shownRows(rows, {
      toolCalls: "all",
      streaming: "live",
      finding: false,
      folded: new Set([rows[1].id]),
    });
    expect(list(shown.rows)).toEqual([
      "user: show",
      "footer: end_turn",
      "tools: ",
      "html",
      "html",
      "image",
      "report: done",
      "text: shown",
    ]);
    const result = shown.rows[2];
    expect(result.kind === "tools" && result.calls).toEqual([]);
    expect(cards(result)).toBe('cards: Page {"title":"Plan"}');
    // The same copy while the row does not change, so the card does not draw again.
    const again = shownRows([...rows], {
      toolCalls: "all",
      streaming: "live",
      finding: false,
      folded: new Set([rows[1].id]),
    });
    expect(again.rows[2]).toBe(result);
    // Opened, the turn shows the call itself, with its card.
    expect(list(shownRows(rows, { toolCalls: "all", streaming: "live", finding: false }).rows)[2]).toBe(
      'tools: ls, Page {"title":"Plan"}',
    );
  });

  test("every mode keeps a Page's card where it hides the call", () => {
    const rows: Row[] = [user("show"), tools(call("cargo", "failed"), page()), text("done")];
    for (const mode of ["none", "zen"] as const) {
      const shown = shownRows(rows, { toolCalls: mode, streaming: "live", finding: false });
      expect(list(shown.rows)).toEqual(["user: show", "tools: ", "text: done"]);
      expect(cards(shown.rows[1])).toBe('cards: Page {"title":"Plan"}');
    }
    const failed = shownRows(rows, { toolCalls: "failed", streaming: "live", finding: false });
    expect(list(failed.rows)[1]).toBe("tools: cargo");
    expect(cards(failed.rows[1])).toBe('cards: Page {"title":"Plan"}');
    // A row with no result has nothing to keep.
    expect(show([user("ls"), tools(call("ls")), text("done")], "none")).toEqual(["user: ls", "text: done"]);
  });

  test("a folded turn and every mode keep the card of a Home Screen widget the agent set (MOB-07)", () => {
    const set = (status: string): Call => ({
      id: "widget",
      title: 'WidgetSet {"title":"Release"}',
      kind: "other",
      status,
      input: { title: "Release", elements: [{ type: "text", text: "Tag it" }] },
      content: [{ type: "content", content: { type: "text", text: '{"widget":{"id":"w1","title":"Release"}}' } }],
      output: null,
    });
    const rows: Row[] = [user("widget"), footer(1), tools(call("ls"), set("completed"))];
    const folded = shownRows(rows, {
      toolCalls: "all",
      streaming: "live",
      finding: false,
      folded: new Set([rows[1].id]),
    });
    expect(list(folded.rows)).toEqual(["user: widget", "footer: end_turn", "tools: "]);
    expect(cards(folded.rows[2])).toBe('cards: WidgetSet {"title":"Release"}');
    for (const mode of ["none", "zen"] as const) {
      const shown = shownRows([user("widget"), tools(call("ls"), set("completed")), text("done")], {
        toolCalls: mode,
        streaming: "live",
        finding: false,
      });
      expect(cards(shown.rows[1])).toBe('cards: WidgetSet {"title":"Release"}');
    }
    // A call that failed saved no widget: nothing of it stays.
    expect(show([user("widget"), tools(set("failed")), text("done")], "none")).toEqual(["user: widget", "text: done"]);
  });
});

test("shell replies remain visible among folded tool calls, including zen mode", () => {
  const head = footer(0);
  const result = { ...call("Bash echo pears"), id: "user-bash-123" };
  const work = tools(call("Bash echo apples"), result);
  for (const toolCalls of ["all", "zen"] as const) {
    const shown = shownRows([head, work], { toolCalls, streaming: "live", finding: false, folded: new Set([head.id]) });
    expect(shown.rows.find((row) => row.kind === "tools")).toMatchObject({ cards: [result], calls: [] });
  }
});
