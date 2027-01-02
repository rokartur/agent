import { expect, test } from "vitest";
import { backgroundUpdates, isBrief } from "./background-updates";
import type { Event } from "./ipc";
import { applyRecords, emptyThread, type Row } from "./thread";
import { runningFrom, shownRows } from "./transcript-model";

const WATCH =
  "This message comes from Agent's pull request watch, which the user switched on for this session. It is not the user's own message.\n<forge-data>\n";

const user = (text: string): Event => ({ type: "user", text, attachments: [] });
const work: Event = {
  type: "tool_call",
  id: "a",
  title: "Bash",
  kind: "execute",
  status: "completed",
  input: {},
  content: [],
  locations: [],
};
const turn = (...inside: (string | Event)[]): Event[] => [
  { type: "turn_start" },
  ...inside.map((item): Event => (typeof item === "string" ? { type: "agent_text", text: item } : item)),
  { type: "turn_end", stop_reason: "end_turn", tokens: null },
];
const wake = (task: string, ...inside: (string | Event)[]): Event[] => [
  { type: "woke", kind: `cli:${task}`, text: `Subagent ${task} finished`, context: true },
  ...turn(...inside),
];
const rowsOf = (...events: Event[]) =>
  applyRecords(
    emptyThread,
    events.map((event, seq) => ({ seq, at: seq + 1, event })),
  ).rows;

const replies = (rows: readonly Row[]) => rows.flatMap((row) => (row.kind === "text" ? [row.text] : []));
/** What shows with every finished turn folded, but for the turns in `unfolded`. */
function shown(rows: readonly Row[], { on = true, finding = false, unfolded = -1 } = {}) {
  const heads = rows.filter((row) => row.kind === "footer" && row.ended !== null && row.id !== unfolded);
  const folded = new Set(heads.map((row) => row.id));
  const updates = on ? backgroundUpdates(rows, runningFrom(rows)) : undefined;
  return shownRows(rows, { toolCalls: "all", streaming: "live", finding, folded, updates }).rows;
}

const story = [
  user("Go"),
  ...turn("Started."),
  ...wake("one", work, "One is done."),
  ...wake("two", "Two is done."),
  ...wake("three", "Three is done."),
];

test("a brief update folds once a newer reply replaced it, and the answer to the user stays", () => {
  expect(replies(shown(rowsOf(...story.slice(0, 9))))).toEqual(["Started.", "One is done."]);
  const rows = rowsOf(...story);
  expect(shown(rows).map((row) => row.kind)).toEqual(["user", "footer", "text", "trigger", "text"]);
  expect(replies(shown(rows))).toEqual(["Started.", "Three is done."]);
  // A wake that has not replied yet replaces nothing.
  const next: Event = { type: "woke", kind: "cli:four", text: "Subagent four finished", context: true };
  const running = rowsOf(...story, next, { type: "turn_start" }, { type: "agent_text", text: "Four" });
  expect(replies(shown(running))).toEqual(["Started.", "Three is done.", "Four"]);
});

test("opening the turn or finding shows every entry in its order", () => {
  const rows = rowsOf(...story);
  const head = rows.find((row) => row.kind === "footer")!.id;
  const all = ["Started.", "One is done.", "Two is done.", "Three is done."];
  const opened = shown(rows, { unfolded: head });
  expect(replies(opened)).toEqual(all);
  expect(opened.filter((row) => row.kind === "trigger")).toHaveLength(3);
  expect(replies(shown(rows, { finding: true }))).toEqual(all);
});

test("off, the rows are those without the setting", () => {
  const rows = rowsOf(...story);
  expect(replies(shown(rows, { on: false }))).toEqual(["Three is done."]);
});

test("pull request updates fold under the turn that answered the user", () => {
  const changed = (ci: string) => [user(`${WATCH}Pull request #7 changed:\n- ${ci}`), ...turn(`CI ${ci}.`)];
  const rows = rowsOf(user("Open a PR"), ...turn("Opened."), ...changed("started"), ...changed("failed"));
  expect(replies(shown(rows))).toEqual(["Opened.", "CI failed."]);
  expect(shown(rows).filter((row) => row.kind === "user")).toHaveLength(2);
});

test("long updates, those with an image and those the user replied to stay", () => {
  const long = "x".repeat(400);
  const picture: Event = { type: "agent_image", mime: "image/png", data: "aGk=" };
  const rows = rowsOf(
    user("Go"),
    ...turn("Started."),
    ...wake("one", long),
    ...wake("two", "![chart](a.png)"),
    ...wake("three", "See this.", picture),
    ...wake("four", "Four is done."),
    user("Thanks, next?"),
    ...turn("Next."),
    ...wake("five", "Five is done."),
    ...wake("six", "Six is done."),
  );
  expect(replies(shown(rows))).toEqual([
    "Started.",
    long,
    "![chart](a.png)",
    "See this.",
    "Four is done.",
    "Next.",
    "Six is done.",
  ]);
});

test("the update a steered run was to replace stays, as the user wrote after reading it", () => {
  const rows = rowsOf(
    user("Go"),
    ...turn("Started."),
    ...wake("one", "One is done."),
    ...wake("two", "Looking.", user("Use the other one"), "Switched."),
    ...wake("three", "Three is done."),
  );
  expect(replies(shown(rows))).toEqual(["Started.", "One is done.", "Looking.", "Switched.", "Three is done."]);
});

test("400 characters are counted as the reader sees them, whatever ends the lines", () => {
  const family = "\u{1F468}\u200D\u{1F469}\u200D\u{1F467}";
  expect(isBrief(family.repeat(399))).toBe(true);
  expect(isBrief(family.repeat(400))).toBe(false);
  for (const end of ["\n", "\r\n"]) {
    expect(isBrief(`${`a${end}`.repeat(199)}b`)).toBe(true);
    expect(isBrief(`${`a${end}`.repeat(199)}bc`)).toBe(false);
    expect(isBrief(`${end}${"a".repeat(399)}${end}`)).toBe(true);
  }
});
