import { describe, expect, test } from "vitest";
import { approval, bot, job, NOW, rule, session, view } from "./bots-fixture";
import {
  activeWork,
  age,
  ALL_WORK,
  amount,
  askedAbout,
  askedBot,
  byBot,
  columnsIn,
  dayIn,
  dropPatch,
  headline,
  inbox,
  jobsOn,
  lineOf,
  mentionAt,
  NO_FILTER,
  panelItems,
  projectBots,
  readInPass,
  shownBots,
  roomsOf,
  statusOf,
  stepFrom,
  timeIn,
  week,
  type PanelInput,
} from "./bots-model";
import { parseBotPrefs } from "./bots-prefs";
import type { Bot, Job } from "./bots-ipc";
import { TEMPLATES } from "./bots-templates";

const status = (patch: Parameters<typeof view>[0]) => {
  const all = view({ bots: [bot("ada")], ...patch });
  return statusOf(all.bots[0]!, byBot(all).get("ada"));
};

describe("a bot's status", () => {
  test("a question or an error stands before running work, and that before a result", () => {
    const unread = job("1", "ada", { state: "done", unread: true });
    const working = job("2", "ada", { state: "working" });
    const failed = job("3", "ada", { state: "failed", unread: true });
    const waiting = job("4", "ada", { state: "waiting" });
    expect(status({})).toBe("idle");
    expect(status({ jobs: [unread] })).toBe("unread");
    expect(status({ jobs: [unread, working] })).toBe("working");
    expect(status({ jobs: [unread, working, failed] })).toBe("failed");
    expect(status({ jobs: [unread, working, failed, waiting] })).toBe("asks");
  });

  test("an open approval and a proposed rule need the user; a decided one does not", () => {
    expect(status({ approvals: [approval("a", "ada")] })).toBe("asks");
    expect(status({ approvals: [approval("a", "ada", { verdict: "approved" })] })).toBe("idle");
    expect(status({ memories: [rule("m", "ada", "Write short")] })).toBe("asks");
  });

  test("a part's result is its captain's to read, and an archived session is quiet", () => {
    expect(status({ jobs: [job("1", "ada", { state: "done", unread: true, parent: "0" })] })).toBe("idle");
    expect(status({ sessions: [session("s", "ada", { asks: true, archived: true })] })).toBe("idle");
  });
});

describe("a bot's line", () => {
  const line = (patch: Parameters<typeof view>[0], profile: Partial<Bot> = {}) => {
    const all = view({ bots: [bot("ada", { role: "Writes the notes", ...profile })], ...patch });
    const of = byBot(all).get("ada");
    return lineOf(all.bots[0]!, of, statusOf(all.bots[0]!, of));
  };

  test("is its question, then its work, then what it said last, and its role until it said something", () => {
    expect(line({})).toEqual({ text: "Writes the notes", tone: "" });
    expect(line({}, { role: "" }).text).toBe("No messages yet");
    const old = job("1", "ada", { state: "done", report: "Older.", updated: NOW - 9 });
    const said = session("s", "ada", { said: "## **Notes** for `2.4` are [ready](x)\nMore.", updated: NOW });
    expect(line({ jobs: [old], sessions: [said] })).toEqual({ text: "Notes for 2.4 are ready", tone: "" });
    const running = job("2", "ada", { state: "working", title: "Checks main" });
    expect(line({ jobs: [old, running], sessions: [said] })).toEqual({ text: "Checks main", tone: "working" });
    const waits = job("3", "ada", { state: "waiting", session: "q" });
    const asked = session("q", "ada", { asks: true, said: "Which topic?" });
    expect(line({ jobs: [running, waits], sessions: [asked] })).toEqual({ text: "Which topic?", tone: "asks" });
    expect(line({ approvals: [approval("a", "ada")] })).toEqual({ text: "Merge #1", tone: "asks" });
    expect(line({ memories: [rule("m", "ada", "Write short")] })).toEqual({ text: "Proposes a memory", tone: "asks" });
  });

  test("says what failed, and that a paused bot is paused", () => {
    const failed = job("1", "ada", { state: "failed", unread: true, report: "No quota left." });
    expect(line({ jobs: [failed] })).toEqual({ text: "No quota left.", tone: "failed" });
    expect(line({ sessions: [session("s", "ada", { said: "Done." })] }, { state: "paused" }).text).toBe("Paused");
  });

  test("starts with the first words, past rules and code fences", () => {
    expect(headline("---\n```ts\n\n- **Żuk** works")).toBe("Żuk works");
    expect(headline("***\n")).toBe("");
  });
});

const team = view({
  bots: [
    bot("lone"),
    bot("cap", { captain: true }),
    bot("web", { group: "Site" }),
    bot("api", { group: "Backend" }),
    bot("deploy", { project: "/work/api" }),
    bot("docs", { project: "/work/api", group: "Site" }),
    bot("lead", { project: "/work/api", captain: true }),
    bot("old", { state: "archived" }),
  ],
});
const input = (patch: Partial<PanelInput> = {}): PanelInput => ({
  view: team,
  filter: NO_FILTER,
  collapsed: [],
  projects: true,
  ...patch,
});
const keys = (patch: Partial<PanelInput> = {}) => panelItems(input(patch)).map((item) => item.key);

describe("the panel", () => {
  test("lists the bots without a project, captains first, then by group", () => {
    expect(keys()).toEqual(["cap", "lone", "group:Backend", "api", "group:Site", "web"]);
  });

  test("a project's bots stand in its folder; sorted by attention, the panel gives them a heading of their own", () => {
    expect([...projectBots(team.bots)].map(([project, bots]) => [project, bots.map((one) => one.id)])).toEqual([
      ["/work/api", ["lead", "deploy", "docs"]],
    ]);
    expect([...projectBots(team.bots, "DOC").values()].flat().map((one) => one.id)).toEqual(["docs"]);
    expect(keys({ projects: false }).slice(-4)).toEqual(["project:/work/api", "lead", "deploy", "docs"]);
  });

  test("a search keeps the bots it names", () => {
    expect(keys({ query: " WEB " })).toEqual(["group:Site", "web"]);
    expect(keys({ query: "nobody" }), "the list under it says that nothing was found").toEqual([]);
  });

  test("a drop changes the bot's place, and nothing where it already is", () => {
    const docs = team.bots.find((one) => one.id === "docs")!;
    expect(dropPatch(docs, "project:/work/api")).toBeNull();
    expect(dropPatch(docs, "project:/work/web")).toEqual({ project: "/work/web" });
    expect(dropPatch(docs, "group:Site"), "a group is for bots without a project").toMatchObject({ project: "" });
    expect(dropPatch(docs, "group:"), "out of the project").toEqual({ project: "", group: "" });
    expect(dropPatch(docs, "elsewhere")).toBeNull();
  });

  test("a folded group keeps its row and its bots for the miniatures", () => {
    const items = panelItems(input({ collapsed: ["group:Site"] }));
    expect(items.some((item) => item.key === "web")).toBe(false);
    expect(items.find((item) => item.kind === "group" && item.name === "Site")).toMatchObject({
      collapsed: true,
      bots: [{ id: "web" }],
    });
  });

  test("filters by role, group, project and status", () => {
    const shown = (filter: Partial<typeof NO_FILTER>) =>
      panelItems(input({ projects: false, filter: { ...NO_FILTER, ...filter } }))
        .flatMap((item) => (item.kind === "bot" ? [item.bot] : []))
        .map((one) => one.id);
    expect(shown({ role: "performers" })).toEqual(["lone", "api", "web", "deploy", "docs"]);
    expect(shown({ group: "Site" })).toEqual(["web", "docs"]);
    expect(shown({ project: "/work/api" })).toEqual(["lead", "deploy", "docs"]);
    expect(shown({ status: "working" })).toEqual([]);
    expect(shown({ status: "archived" }), "an archived bot can be found and restored").toEqual(["old"]);
    expect(keys({ filter: { ...NO_FILTER, status: "working" } })).toContain("note:bots");
  });

  test("Unread keeps the bots with a question, an error or a new result, and says when there is none", () => {
    expect(keys({ unread: true }).at(-1)).toBe("note:bots");
    const busy = {
      ...team,
      jobs: [job("a", "web", { state: "done", unread: true }), job("b", "lone", { state: "working" })],
    };
    expect(keys({ view: busy, unread: true })).toEqual(["group:Site", "web"]);
  });

  test("as faces the bots stand side by side in their groups, and one unfolds under its own line", () => {
    const talks = Array.from({ length: 7 }, (_, at) => session(`s${at}`, "cap", { updated: NOW + at }));
    talks.push(session("asks", "cap", { asks: true, updated: 1 }), session("gone", "cap", { archived: true }));
    const all = view({
      bots: [bot("one"), bot("two"), bot("cap", { captain: true }), bot("web", { group: "Site" })],
      sessions: talks,
    });
    const shown = (patch: Partial<PanelInput>) => panelItems(input({ view: all, columns: 2, ...patch }));
    const lines = (patch: Partial<PanelInput>) =>
      shown(patch).map((item) => (item.kind === "faces" ? item.bots.map((one) => one.id).join() : item.key));
    expect(lines({})).toEqual(["cap,one", "two", "group:Site", "web"]);
    expect(lines({ unfolded: "cap" }), "what asks first, then the newest, up to five").toEqual([
      "cap,one",
      "order:cap",
      "talk:asks",
      "talk:s6",
      "talk:s5",
      "talk:s4",
      "talk:s3",
      "talks:cap",
      "two",
      "group:Site",
      "web",
    ]);
    expect(shown({ unfolded: "cap" }).find((item) => item.kind === "talks")).toMatchObject({ count: 8 });
    expect(columnsIn(256)).toBe(3);
    expect(columnsIn(120)).toBe(2);

    const items = shown({ columns: 3, unfolded: "two" });
    const go = (key: string, to: "up" | "down" | "left" | "right") => stepFrom(items, key, to);
    expect(go("cap", "right")).toBe("one");
    expect(go("cap", "left")).toBeUndefined();
    expect(go("two", "down")).toBe("order:two");
    expect(go("order:two", "down")).toBe("group:Site");
    expect(go("web", "down")).toBeUndefined();
    expect(go("web", "up")).toBe("group:Site");
    expect(go("nobody", "up")).toBeUndefined();
  });

  test("a long list of teams makes one row for each bot and group", () => {
    const bots = Array.from({ length: 300 }, (_, at) => bot(`b${at}`, { group: `Team ${at % 60}` }));
    const items = panelItems(input({ view: view({ bots }) }));
    expect(items.filter((item) => item.kind === "bot")).toHaveLength(300);
    expect(new Set(items.map((item) => item.key)).size).toBe(items.length);
  });
});

test("group conversations come newest first and are found by a member's name", () => {
  const room = (id: string, members: string[], at: number) => ({
    id,
    name: `Room ${id}`,
    members,
    created: at,
    messages: [],
  });
  const all = view({ bots: [bot("ada"), bot("lin")], rooms: [room("1", ["ada"], 1), room("2", ["ada", "lin"], 2)] });
  expect(roomsOf(all).map((one) => one.id)).toEqual(["2", "1"]);
  expect(roomsOf(all, "LIN").map((one) => one.id)).toEqual(["2"]);
  expect(roomsOf(all, "room 1").map((one) => one.id)).toEqual(["1"]);
});

describe("the inbox", () => {
  test("holds one entry for each thing that waits, the newest first", () => {
    const entries = inbox(
      view({
        bots: [bot("ada")],
        jobs: [
          job("ask", "ada", { state: "waiting", session: "b-ask-ada", updated: NOW + 4 }),
          job("idea", "ada", { state: "suggested", updated: NOW + 3 }),
          job("bad", "ada", { state: "failed", unread: true, updated: NOW + 2 }),
          job("good", "ada", { state: "done", unread: true, updated: NOW + 1 }),
          job("read", "ada", { state: "done" }),
          job("part", "ada", { state: "done", unread: true, parent: "good" }),
        ],
        // The session of the waiting job must not show a second time.
        sessions: [session("b-ask-ada", "ada", { asks: true }), session("b1", "ada", { unread: true, updated: NOW })],
        approvals: [approval("a", "ada", { at: NOW + 9 }), approval("b", "ada", { verdict: "refused" })],
        memories: [rule("m", "ada", "Write short")],
      }),
    );
    expect(entries.map((entry) => [entry.key, entry.kind])).toEqual([
      ["approval:a", "approval"],
      ["job:ask", "question"],
      ["job:idea", "suggestion"],
      ["job:bad", "error"],
      ["job:good", "result"],
      ["memory:m", "rule"],
      ["session:b1", "message"],
    ]);
  });
});

describe("active work", () => {
  const jobs = [
    job("root", "cap", { state: "working", tokens: 100, created: NOW }),
    job("one", "web", { state: "done", parent: "root", tokens: 40, created: NOW + 1 }),
    job("two", "deploy", { state: "queued", parent: "root", after: ["three"], created: NOW + 2 }),
    job("three", "web", { state: "working", parent: "root", tokens: 5, created: NOW + 3 }),
    job("idea", "web", { state: "suggested" }),
  ];
  const all = { ...team, jobs, sessions: [session("b1", "lone", { running: true }), session("b2", "lone")] };

  test("puts a captain's parts under it, with their progress and tokens", () => {
    const entries = activeWork(all);
    expect(entries.map((entry) => [entry.key, entry.depth])).toEqual([
      ["job:root", 0],
      ["job:two", 1],
      ["job:three", 1],
      ["session:b1", 0],
    ]);
    expect(entries[0]).toMatchObject({ tokens: 145, parts: { done: 1, all: 3 } });
    expect(entries[1]).toMatchObject({ why: "Waits for Job three.", project: "/work/api" });
  });

  test("filters by bot, state and project", () => {
    const shown = (filter: Partial<typeof ALL_WORK>) =>
      activeWork(all, { ...ALL_WORK, ...filter }).map((entry) => entry.key);
    expect(shown({ bot: "web" })).toEqual(["job:three"]);
    expect(shown({ state: "queued" })).toEqual(["job:two"]);
    expect(shown({ project: "/work/api" })).toEqual(["job:two"]);
    expect(shown({ bot: "nobody" })).toEqual([]);
  });

  test("a job about a session belongs to that session's project", () => {
    const asked = view({
      bots: [bot("ada", { project: "/work/api" })],
      jobs: [job("1", "ada", { state: "working", session: "s", about: "x" }), job("2", "ada", { state: "queued" })],
      sessions: [session("s", "ada", { project: "/work/site" })],
    });
    expect(activeWork(asked).map((entry) => [entry.key, entry.project])).toEqual([
      ["job:1", "/work/site"],
      ["job:2", "/work/api"],
    ]);
  });

  test("a session that waits in a job is one entry", () => {
    const waiting = view({
      bots: [bot("ada")],
      jobs: [job("1", "ada", { state: "waiting", session: "s" })],
      sessions: [session("s", "ada", { asks: true })],
    });
    expect(activeWork(waiting).map((entry) => entry.key)).toEqual(["job:1"]);
  });
});

test("an issue's number means nothing without its repository", () => {
  const links = (repo: string) => [{ repo, kind: "issue" as const, number: 12 }];
  const all = view({
    jobs: [
      job("a", "ada", { links: links("github.com/acme/site") }),
      job("b", "ada", { links: links("github.com/acme/api") }),
    ],
  });
  expect(jobsOn(all, "github.com/Acme/Site", "issue", 12).map((one) => one.id)).toEqual(["a"]);
  expect(jobsOn(all, "github.com/acme/site", "pr", 12)).toEqual([]);
  expect(jobsOn(undefined, "github.com/acme/site", "issue", 12)).toEqual([]);
});

test("a mention starts at an @ that is not in a word", () => {
  expect(mentionAt("ask @ad", 7)).toEqual({ from: 4, query: "ad" });
  expect(mentionAt("@", 1)).toEqual({ from: 0, query: "" });
  expect(mentionAt("me@home", 7)).toBeNull();
  expect(mentionAt("@ada\nnext", 9)).toBeNull();
});

test("the week and its days follow the zone, over a clock change too", () => {
  // Warsaw leaves summer time on 2026-10-25, so that day has 25 hours.
  const from = Date.UTC(2026, 9, 23, 22, 30);
  expect(week(from, "Europe/Warsaw")).toEqual([
    "2026-10-24",
    "2026-10-25",
    "2026-10-26",
    "2026-10-27",
    "2026-10-28",
    "2026-10-29",
    "2026-10-30",
  ]);
  expect(week(from, "UTC")[0]).toBe("2026-10-23");
  // Seven days of 24 hours from 23:30 on March 7 in New York are 00:30 on March 15.
  const late = Date.UTC(2026, 2, 8, 4, 30);
  expect([0, 1].map((ahead) => week(late, "America/New_York", ahead)[0])).toEqual(["2026-03-07", "2026-03-14"]);
  expect(dayIn(from, "America/New_York")).toBe("2026-10-23");
  // 09:00 in Warsaw before and after the change.
  for (const at of [Date.UTC(2026, 9, 24, 7), Date.UTC(2026, 9, 26, 8)])
    expect(timeIn(at, "Europe/Warsaw")).toMatch(/^0?9:00/);
});

test("ages and token counts are short", () => {
  const minute = 60_000;
  expect([0, 9, 20 * 60, 3 * 1440, 40 * 1440].map((minutes) => age(NOW - minutes * minute, NOW))).toEqual([
    "now",
    "9m",
    "20h",
    "3d",
    "5w",
  ]);
  expect(age(0, NOW)).toBe("");
  expect([999, 1234, 45_600, 999_960, 1_250_000].map(amount)).toEqual(["999", "1.2k", "46k", "1M", "1.3M"]);
});

test("damaged panel preferences fall back to the defaults", () => {
  const defaults = parseBotPrefs(null);
  expect(defaults).toMatchObject({ collapsed: [], zone: "" });
  expect(parseBotPrefs("{")).toEqual(defaults);
  expect(parseBotPrefs("[]")).toEqual(defaults);
  expect(parseBotPrefs('{"collapsed":["Site",3],"filter":{"group":"Site"}}')).toEqual({
    ...defaults,
    collapsed: ["Site"],
    filter: { ...defaults.filter, group: "Site" },
  });
});

test("an import's progress counts the pass that runs", () => {
  const one = (phase: string, read: Record<string, Record<string, number>>, partial = {}) =>
    ({ analysis: { phase, read, partial }, conversations: [{ messages: 3 }] }) as unknown as Parameters<
      typeof readInPass
    >[0];
  const whole = { a: { 0: 5, 1: 5, 2: 5 } };
  expect(readInPass(one("reading", { a: { 0: 5 } }))).toEqual({ read: 1, all: 3 });
  expect(readInPass(one("checking", { ...whole, "check:a": { 0: 5, 1: 5 } }))).toEqual({ read: 2, all: 3 });
  expect(readInPass(one("reading", whole, { a: ["1"] })), "one is read in part").toEqual({ read: 2, all: 3 });
  expect(readInPass(one("summing", whole))).toEqual({ read: 3, all: 3 });
});

test("a hidden project takes its bots with it", () => {
  const all = view({ bots: [bot("a", { project: "/work/old" }), bot("b", { project: "/work/new" }), bot("c")] });
  expect(shownBots(all, NO_FILTER, undefined, false, new Set(["/work/old"])).map((one) => one.id)).toEqual(["b", "c"]);
});

describe("the bots of a session", () => {
  const bots = [bot("a", { name: "Ana" }), bot("b", { name: "Ana QA" }), bot("c", { name: "Żuk" })];

  test("takes a message that starts with a bot's name to that bot, the longest name first", () => {
    expect(askedBot("@ana check this", bots)).toMatchObject({ bot: { id: "a" }, text: "check this" });
    expect(askedBot("  @Ana QA: test it\nall", bots)).toMatchObject({ bot: { id: "b" }, text: "test it\nall" });
    expect(askedBot("@żuk", bots)).toMatchObject({ bot: { id: "c" }, text: "" });
  });

  test("leaves a file, another word and a name later in the message to the session", () => {
    for (const text of ["@ana.md is wrong", "@anabel", "ask @ana", "ana, look", "@ ana"])
      expect(askedBot(text, bots)).toBeNull();
  });

  test("shows what was asked about a session until its answer is put away", () => {
    const all = view({
      jobs: [
        job("3", "a", { about: "s", state: "done", unread: true, created: NOW + 2 }),
        job("1", "a", { about: "s", state: "working", created: NOW + 1 }),
        job("2", "a", { about: "s", state: "done", unread: false }),
        job("4", "a", { about: "other", state: "working" }),
        job("5", "a", { state: "working" }),
      ],
    });
    expect(askedAbout(all, "s").map((one) => one.id)).toEqual(["1", "3"]);
    expect(askedAbout(undefined, "s")).toEqual([]);
  });

  test("says why a bot's limits hold a job back", () => {
    const why = (patch: Partial<Bot>, jobs: Job[]) =>
      activeWork(
        view({ bots: [bot("a", patch)], jobs: [...jobs, job("q", "a", { state: "queued" })] }),
        undefined,
        NOW,
      ).find((entry) => entry.key === "job:q")!.why;
    const running = [job("1", "a", { state: "working", session: "s1" })];
    expect(why({ at_once: 1 }, running)).toBe("a does one job at once.");
    expect(why({ at_once: 2 }, running)).toBe("Starts when the bot is free.");
    const used = (updated: number) => [job("1", "a", { state: "done", tokens: 5_000, updated })];
    expect(why({ daily_tokens: 5_000 }, used(NOW - 1))).toContain("used its 5k tokens for 24 hours");
    expect(why({ daily_tokens: 5_000 }, used(NOW - 25 * 60 * 60 * 1000))).toBe("Starts when the bot is free.");
  });

  test("offers roles whose names a bot may have, and that grant nothing", () => {
    expect(new Set(TEMPLATES.map((one) => one.name)).size).toBe(TEMPLATES.length);
    for (const one of TEMPLATES) {
      expect(one.name.length).toBeLessThanOrEqual(60);
      expect(Object.keys(one)).not.toEqual(expect.arrayContaining(["access"]));
      expect(Object.keys(one)).not.toEqual(expect.arrayContaining(["mode"]));
    }
  });
});
