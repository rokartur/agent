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
  columns,
  dayIn,
  dropPatch,
  HEIGHT,
  inbox,
  jobsOn,
  mentionAt,
  NO_FILTER,
  panelItems,
  projectBots,
  roomsOf,
  statusOf,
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

const team = view({
  bots: [
    bot("cap", { captain: true }),
    bot("cap2", { captain: true }),
    bot("cap3", { captain: true }),
    bot("cap4", { captain: true }),
    bot("lone"),
    bot("web", { group: "Site" }),
    bot("api", { group: "Backend" }),
    bot("deploy", { project: "/work/api" }),
    bot("docs", { project: "/work/api", group: "Site" }),
    bot("old", { state: "archived" }),
  ],
});
const input = (patch: Partial<PanelInput> = {}): PanelInput => ({
  view: team,
  filter: NO_FILTER,
  work: ALL_WORK,
  collapsed: [],
  projects: true,
  width: 295,
  ...patch,
});
const keys = (patch: Partial<PanelInput> = {}) => panelItems(input(patch)).map((item) => item.key);

describe("the panel", () => {
  test("lists navigation, captains three to a row, then the bots without a project, by group", () => {
    expect(keys()).toEqual([
      "nav:inbox",
      "nav:work",
      "nav:calendar",
      "captains",
      "tiles:cap",
      "tiles:cap4",
      "lone",
      "group:Backend",
      "api",
      "group:Site",
      "web",
    ]);
  });

  test("a project's bots stand in its folder; sorted by attention, the panel gives them a heading of their own", () => {
    expect([...projectBots(team.bots)].map(([project, bots]) => [project, bots.map((one) => one.id)])).toEqual([
      ["/work/api", ["deploy", "docs"]],
    ]);
    expect([...projectBots(team.bots, "DOC").values()].flat().map((one) => one.id)).toEqual(["docs"]);
    expect(keys({ projects: false }).slice(-3)).toEqual(["project:/work/api", "deploy", "docs"]);
  });

  test("a drop changes the bot's place, and nothing where it already is", () => {
    const docs = team.bots.find((one) => one.id === "docs")!;
    expect(dropPatch(docs, "project:/work/api")).toBeNull();
    expect(dropPatch(docs, "project:/work/web")).toEqual({ captain: false, project: "/work/web" });
    expect(dropPatch(docs, "group:Site"), "a group is for bots without a project").toMatchObject({ project: "" });
    expect(dropPatch(docs, "captains")).toEqual({ captain: true });
    expect(dropPatch(docs, "elsewhere")).toBeNull();
  });

  test("fits three 82 px tiles at 295 px, two in the narrowest panel and more in a wide one", () => {
    expect([columns(200), columns(295), columns(420)]).toEqual([2, 3, 4]);
    expect([HEIGHT.nav, HEIGHT.bot, HEIGHT.tiles]).toEqual([36, 55, 92]);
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
        .flatMap((item) => (item.kind === "tiles" ? item.bots : item.kind === "bot" ? [item.bot] : []))
        .map((one) => one.id);
    expect(shown({ role: "performers" })).toEqual(["lone", "api", "web", "deploy", "docs"]);
    expect(shown({ group: "Site" })).toEqual(["web", "docs"]);
    expect(shown({ project: "/work/api" })).toEqual(["deploy", "docs"]);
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
    expect(keys({ view: busy, unread: true }).slice(4)).toEqual(["group:Site", "web"]);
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

  test("the panel's count is the page's list for every filter", () => {
    for (const work of [
      ALL_WORK,
      { ...ALL_WORK, bot: "web" },
      { ...ALL_WORK, state: "queued" as const },
      { ...ALL_WORK, project: "/work/api" },
      { ...ALL_WORK, bot: "nobody" },
    ]) {
      const nav = panelItems(input({ view: all, work })).find((item) => item.key === "nav:work");
      expect(nav).toMatchObject({ count: activeWork(all, work).length });
    }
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
