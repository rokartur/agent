import { describe, expect, test } from "vitest";
import {
  ACTIONS,
  applies,
  clipLine,
  inGroups,
  lineOpening,
  listLines,
  markLetters,
  markRanges,
  markText,
  markTokens,
  matchThread,
  NEW_HERE,
  NEW_IN,
  projectRows,
  recentSessions,
  searchEntries,
  splitRoot,
  submenuOf,
  suggestions,
  threadEntry,
  threadMenuEntries,
  type Entry,
} from "./palette-model";

const entry = (label: string, more: Partial<Entry> = {}): Entry => ({ id: label, label, group: ACTIONS, ...more });
const labels = (entries: Entry[]) => entries.map(({ label }) => label);
const marked = (parts: { text: string; hit: boolean }[]) =>
  parts.map(({ text, hit }) => (hit ? `[${text}]` : text)).join("");

test("an untyped palette lists T3 Code's actions in its order, and keeps the others for typing", () => {
  const all = ["ade::OpenSettings", "ade::Tools", "thread:pin", "thread:settle", NEW_IN, "theme-picker", NEW_HERE];
  const { root, rest } = splitRoot(all.map((id) => entry(id)));
  expect(root.map(({ id }) => id)).toEqual([
    NEW_HERE,
    NEW_IN,
    "thread:pin",
    "thread:settle",
    "theme-picker",
    "ade::OpenSettings",
  ]);
  expect(rest.map(({ id }) => id)).toEqual(["ade::Tools"]);
});

test("the recent threads leave out the open one, drafts, private sessions and side conversations", () => {
  const session = { pristine: false, private: false, side_parent: undefined as string | undefined };
  const kept = Array.from({ length: 13 }, (_, id) => ({ ...session, id: String(id) }));
  const recent = recentSessions(
    [
      { ...session, id: "draft", pristine: true },
      { ...session, id: "private", private: true },
      { ...session, id: "side", side_parent: "1" },
      { ...session, id: "open" },
      ...kept,
    ],
    "open",
  );
  expect(recent).toEqual(kept.slice(0, 12));
});

describe("a searched thread", () => {
  const session = {
    id: "1",
    title: "Inventory",
    folder: "store",
    branch: "main",
    project: "/p",
    pull_requests: ["241"],
    remote_host: undefined,
  };
  const place = { project: "Store", host: "", branch: "main" };
  const row = threadEntry(session, place);

  test("is found by its place, and by the number of its pull request, which the row then shows", () => {
    expect(matchThread(session, row, "store")).toMatchObject({ group: "Threads", pr: undefined });
    expect(matchThread(session, row, "#241")).toMatchObject({ group: "Threads", pr: "241" });
    expect(matchThread(session, row, "peach")).toBeNull();
  });

  test("is under In messages with the line that holds the text, its author and its time", () => {
    const message = { line: "a ripe peach", user: true, time: "5m ago" };
    expect(matchThread(session, { ...row, time: "just now" }, '"ripe peach"', message)).toMatchObject({
      group: "In messages",
      hit: "a ripe peach",
      said: true,
      time: "5m ago",
    });
    const long = matchThread(session, row, "peach", { line: "word ".repeat(30) + "peach", user: false })!;
    expect(long.hit).toMatch(/^….{24}peach$/);
  });
});

test("the search puts the group of the best match first, messages last, and a > keeps the actions only", () => {
  const all = [
    entry("Open settings", { keywords: ["theme"] }),
    entry("Change theme"),
    entry("Theme work", { group: "Threads", pinned: true }),
    entry("Other", { group: "In messages", hit: "the theme", pinned: true }),
  ];
  expect(labels(searchEntries(all, "theme"))).toEqual(["Theme work", "Change theme", "Open settings", "Other"]);
  expect(labels(searchEntries(all, "> theme"))).toEqual(["Change theme", "Open settings"]);
  expect(labels(searchEntries(all, "change them"))).toEqual(["Change theme", "Theme work", "Other"]);
});

test("a submenu's rows are suggested under the name of what opens them", () => {
  const pick = entry("New thread in...", { id: NEW_IN, submenu: [entry("ade", { jumps: true })] });
  const theme = entry("Change theme", { submenu: [entry("Grove", { submenu: [entry("Dark")] })] });
  const found = suggestions([pick, theme]);
  expect(labels(found)).toEqual(["New thread in ade", "Change theme: Grove"]);
  expect(found[0]).toMatchObject({ group: "Suggestions", jumps: undefined });
  expect(submenuOf([pick, theme], "Grove")?.submenu).toHaveLength(1);
});

test("New thread in... lists the pinned projects, then No project after the next one", () => {
  const project = (label: string, pinned = false) => entry(label, { pin: { pinned, toggle: () => {} } });
  const rows = projectRows([project("a"), project("b", true), project("c")], entry("No project"));
  expect(labels(rows)).toEqual(["b", "a", "No project", "c"]);
});

test("the searched text is marked wherever it is, and a file's letters where they were matched", () => {
  expect(marked(markText("Rate the rate", "rate"))).toBe("[Rate] the [rate]");
  expect(marked(markText("none", ""))).toBe("none");
  expect(marked(markLetters("src/rate-limit.ts", "rate"))).toBe("src/[rate]-limit.ts");
  expect(marked(markLetters("rate-limit.ts", "rlt"))).toBe("[r]ate-[l]imi[t].ts");
  expect(marked(markLetters("rate.ts", "xyz"))).toBe("rate.ts");
});

test("a long line is cut to a piece around its first match, and the matches move with it", () => {
  expect(clipLine("let rate = 1", [[4, 8]])).toEqual({ text: "let rate = 1", marks: [[4, 8]] });
  const cut = clipLine("x".repeat(400) + "rate" + "y".repeat(250) + "rate" + "z".repeat(400) + "rate", [
    [400, 404],
    [654, 658],
    [1058, 1062],
  ]);
  expect(cut.text).toHaveLength(300);
  expect(marked(markRanges(cut.text, cut.marks))).toBe(`${"x".repeat(40)}[rate]${"y".repeat(250)}[rate]zz`);
});

test("a match keeps the colors of the tokens it covers", () => {
  const tokens = ["const", " ", "rateLimit", " = 3"].map((content) => ({ content }));
  const runs = markTokens(markText("const rateLimit = 3", "t rate"), tokens);
  expect(runs.map(({ text, hit, token }) => [text, hit, token.content])).toEqual([
    ["cons", false, "const"],
    ["t", true, "const"],
    [" ", true, " "],
    ["rate", true, "rateLimit"],
    ["Limit", false, "rateLimit"],
    [" = 3", false, " = 3"],
  ]);
});

test("the thread's title menu becomes actions, without what stands elsewhere and with what cannot run now", () => {
  const ran: string[] = [];
  const entries = threadMenuEntries(
    [
      { id: "find", label: "Find in thread" },
      { id: "pin", label: "Pin thread" },
      { id: "delete", label: "Delete", disabled: true },
      { id: "snooze", label: "Snooze", children: [{ id: "snooze:custom", label: "Pick a time" }] },
    ],
    { run: (id) => ran.push(id), keysOf: () => ["P"], label: (text) => text },
  );
  expect(entries).toMatchObject([
    { label: "Pin thread", keys: ["P"], disabled: undefined },
    { label: "Delete", disabled: true },
    { label: "Snooze", submenu: [{ label: "Pick a time", group: "Snooze" }] },
  ]);
  entries[2]!.submenu![0]!.select!();
  expect(ran).toEqual(["snooze:custom"]);
});

test("what a dimmed submenu holds is suggested dimmed too", () => {
  const snooze = entry("Snooze", { disabled: true, submenu: [entry("Tomorrow")] });
  expect(suggestions([snooze])).toMatchObject([{ label: "Snooze: Tomorrow", disabled: true }]);
});

test("a command that has nothing to act on is not offered", () => {
  const nothing = { project: false, thread: false, draft: false };
  expect(applies("ade::QuickOpen", nothing)).toBe(false);
  expect(applies("ade::FindInThread", nothing)).toBe(false);
  expect(applies("desktop::CopyPromptLink", { ...nothing, thread: true })).toBe(false);
  expect(applies("desktop::CopyPromptLink", { ...nothing, draft: true })).toBe(true);
  expect(applies("ade::OpenSettings", nothing)).toBe(true);
});

test("the rows come group after group, so the arrows walk them as they are drawn", () => {
  const found = [
    entry("a", { group: "Threads" }),
    entry("b", { group: "In messages" }),
    entry("c", { group: "Threads" }),
  ];
  expect(labels(inGroups(found))).toEqual(["a", "c", "b"]);
});

test("a heading stands over each group, and a dimmed row has a place but no arrow or number reaches it", () => {
  const { lines, groups } = listLines([
    entry("a"),
    entry("b", { disabled: true }),
    entry("c"),
    entry("d", { group: "Threads" }),
  ]);
  expect(lines.map(({ entry, position, index, number }) => [entry?.label, position, index, number])).toEqual([
    [undefined, undefined, undefined, undefined],
    ["a", 1, 0, 1],
    ["b", 2, undefined, undefined],
    ["c", 3, 1, 2],
    [undefined, undefined, undefined, undefined],
    ["d", 4, 2, 3],
  ]);
  expect(groups).toEqual([
    { name: ACTIONS, from: 0, to: 3 },
    { name: "Threads", from: 4, to: 5 },
  ]);
});

test("where some rows are marked for the numbers, only those get one", () => {
  const { lines } = listLines([entry("a", { jumps: true }), entry("none"), entry("b", { jumps: true })]);
  expect(lines.map(({ number }) => number)).toEqual([undefined, 1, undefined, 2]);
});

test("a member of an object or a type is colored inside one", () => {
  expect(lineOpening("  limit: number;", "ts")).toBe("interface _ {\n");
  expect(lineOpening("  readonly limit?: number;", "ts")).toBe("interface _ {\n");
  expect(lineOpening("  limit: 100,", "jsx")).toBe("_({\n");
  expect(lineOpening("const limit = 1;", "ts")).toBe("");
  expect(lineOpening("limit: 100", "yaml")).toBe("");
});
