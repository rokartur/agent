// Expectations for the sidebar's model, taken from T3 Code 0.1.18 (6517): `threadList.ts` (sections, shelves, paging),
// `threadSettled.ts` (snooze presets and early wake), `threadActionMenu.logic.ts` (row, draft and group menus),
// `projectMonogram.ts`, `contracts/settings.ts` (defaults) and `docs/user/thread-sidebar.md`.
import { describe, expect, it } from "vitest";
import type { Row, SidebarGroup } from "./ipc";
import {
  activeSpace,
  saveSpace,
  DEFAULT_PREFS,
  DEFAULT_SNOOZE_PRESETS,
  INDEFINITE_SNOOZE_UNTIL,
  MAX_SNOOZE_PRESETS,
  SETTLED_INITIAL_COUNT,
  adjacentThread,
  applySavedView,
  allPullRequestsClosed,
  autoSettleCandidates,
  buildItems,
  buildProjectItems,
  customSnoozeUntil,
  draftMenu,
  dropIntent,
  environmentOf,
  filteredHost,
  focusAfterChange,
  groupMenu,
  groupMoves,
  groupUrgency,
  headerMenu,
  isFocusable,
  joinedWake,
  listedAncestor,
  moveFocus,
  navigationEntries,
  navigationSummary,
  newThreadIntent,
  normalizePrefs,
  parentKey,
  partition,
  prefsPatch,
  projectMenu,
  repositoryFolders,
  projectColor,
  projectMonogram,
  resolveSnoozePresets,
  runThreadAction,
  scopeRows,
  sectionOf,
  settleRange,
  snoozeMenuSummary,
  snoozePresetPreviews,
  threadMenu,
  threadRows,
  withoutBotSessions,
  toggleEnvironment,
  traversalOrder,
  undoSummary,
  validateSnoozePresets,
  type HeaderMenuState,
  type Item,
  type MenuNode,
  type SessionView,
  type SidebarPrefs,
  type ThreadActions,
  type ThreadMenuState,
  type ThreadRow,
} from "./sidebar-model";

const NOW = new Date(2026, 11, 16, 10, 0).getTime(); // a Wednesday, 10:00 local time

function row(id: string, patch: Partial<Row> = {}): Row {
  return {
    id,
    title: id.toUpperCase(),
    cwd: "/work/repo",
    project: "/work/repo",
    project_label: "repo",
    monogram: "R",
    ago: "now",
    status: "idle",
    state: "Idle",
    agent: "codex",
    section: "active",
    archived: false,
    coordinator: false,
    nested: false,
    children: 0,
    version: "",
    ...patch,
  };
}

function info(id: string, patch: Partial<SessionView> = {}): SessionView {
  return {
    id,
    updated: NOW - 60_000,
    created: NOW - 3_600_000,
    order: null,
    unread: false,
    titled: true,
    parent: "",
    forked_from: "",
    side: false,
    draft: false,
    attachments: 0,
    links: [],
    host: null,
    branch: null,
    preview: "",
    draft_text: "",
    draft_paths: [],
    sidebar: {},
    ...patch,
  };
}

function thread(id: string, rowPatch: Partial<Row> = {}, infoPatch: Partial<SessionView> = {}): ThreadRow {
  const { children: childCount, ...core } = row(id, rowPatch);
  return { ...core, childCount, draft: false, hiddenProject: false, info: info(id, infoPatch), children: [] };
}

const ids = (rows: { id: string }[]) => rows.map((each) => each.id);
const menuIds = (nodes: MenuNode[]) => nodes.map((node) => node.id);

describe("device preferences", () => {
  it("starts from T3 Code's defaults", () => {
    const prefs = normalizePrefs(undefined);
    expect(prefs).toEqual(DEFAULT_PREFS);
    expect(prefs).toMatchObject({
      workingShelf: true,
      boring: false,
      multiline: false,
      groupsEnabled: false,
      groupTint: false,
      confirmUnpin: false,
      confirmArchive: false,
      confirmDelete: true,
      autoSettleAfterDays: 7,
      autoSettleOnMerge: true,
      autoSettleKeepPullRequests: false,
      projectSort: "updated_at",
      threadSort: "updated_at",
      grouping: "repository",
      hiddenTags: [],
      hideTagged: false,
      hiddenNavigation: [],
      projectScope: [],
      shelves: { working: true, snoozed: false, settled: false },
    });
    expect(prefs.snoozePresets).toEqual(DEFAULT_SNOOZE_PRESETS);
  });

  it("keeps keys it does not know, and unknown row layout tokens, for a newer or older build", () => {
    const raw = {
      sidebarWorkingShelfEnabled: false,
      futureSetting: { nested: [1, 2] },
      sidebarRowLayout: { project: "top", sparkline: "bottom" },
      sidebarRowLayoutSetAt: "2026-12-01T00:00:00.000Z",
    };
    const prefs = normalizePrefs(raw);
    expect(prefs.workingShelf).toBe(false);
    expect(prefs.extra).toEqual({ futureSetting: { nested: [1, 2] } });
    expect(prefs.rowLayout).toEqual({ project: "top", sparkline: "bottom" });
    expect(prefsPatch("rowLayout", prefs.rowLayout)).toEqual({ key: "sidebarRowLayout", value: prefs.rowLayout });
  });

  it("drops values out of range or of the wrong type instead of failing", () => {
    const prefs = normalizePrefs({
      sidebarAutoSettleAfterDays: 500,
      hiddenThreadTags: ["wip", 1, null, "later"],
      sidebarProjectSortOrder: "alphabetical",
      confirmThreadDelete: "yes",
    });
    expect(prefs.autoSettleAfterDays).toBe(7);
    expect(prefs.hiddenTags).toEqual(["wip", "later"]);
    expect(prefs.projectSort).toBe("updated_at");
    expect(prefs.confirmDelete).toBe(true);
    expect(normalizePrefs({ sidebarAutoSettleAfterDays: null }).autoSettleAfterDays).toBeNull();
  });
});

describe("snooze", () => {
  it("lists the default presets soonest first, named by the day gap, then Indefinitely", () => {
    const presets = resolveSnoozePresets(new Date(NOW), DEFAULT_SNOOZE_PRESETS);
    expect(presets.map((preset) => preset.label)).toEqual([
      "In 1 hour",
      "In 3 hours",
      "This evening",
      "Tomorrow",
      "Next week",
      "Indefinitely",
    ]);
    expect(presets.at(-1)!.until).toBe(INDEFINITE_SNOOZE_UNTIL);
    expect(new Date(presets[2]!.until).getHours()).toBe(18);
  });

  it("leaves out a today option whose time has passed and merges two options that wake in the same minute", () => {
    const evening = new Date(2026, 11, 16, 19, 0);
    expect(resolveSnoozePresets(evening, DEFAULT_SNOOZE_PRESETS).map((preset) => preset.label)).not.toContain(
      "This evening",
    );
    const sunday = new Date(2026, 11, 20, 10, 0);
    const labels = resolveSnoozePresets(sunday, DEFAULT_SNOOZE_PRESETS).map((preset) => preset.label);
    expect(labels.filter((label) => label === "Tomorrow")).toHaveLength(1);
    expect(labels).not.toContain("Next week");
  });

  it("refuses a ninth preset, a duration over 30 days and a malformed time", () => {
    const nine = Array.from({ length: MAX_SNOOZE_PRESETS + 1 }, (_, index) => ({
      kind: "after" as const,
      minutes: (index + 1) * 10,
    }));
    expect(validateSnoozePresets(nine)).toBe("Up to 8 options");
    expect(validateSnoozePresets([{ kind: "after", minutes: 43_201 }])).toMatch(/30 days/);
    expect(validateSnoozePresets([{ kind: "at", day: "today", time: "25:00" }])).toMatch(/time/);
    expect(validateSnoozePresets(DEFAULT_SNOOZE_PRESETS)).toBeNull();
  });

  it("takes a custom date, a duration or Indefinitely, and refuses the past", () => {
    const now = new Date(NOW);
    expect(customSnoozeUntil({ kind: "date", date: "2026-12-15", time: "09:00" }, now)).toEqual({
      error: "Choose a valid date and time in the future.",
    });
    expect(customSnoozeUntil({ kind: "duration", amount: 0, unit: "hours" }, now)).toEqual({
      error: "Enter a positive duration.",
    });
    expect(customSnoozeUntil({ kind: "duration", amount: 90, unit: "minutes" }, now)).toEqual({
      until: new Date(NOW + 90 * 60_000).toISOString(),
    });
    expect(customSnoozeUntil({ kind: "date", date: "2026-12-17", time: "08:30" }, now)).toEqual({
      until: new Date(2026, 11, 17, 8, 30).toISOString(),
    });
    expect(customSnoozeUntil({ kind: "indefinite" }, now)).toEqual({ until: INDEFINITE_SNOOZE_UNTIL });
  });
});

describe("snooze options in settings", () => {
  it("says what each option's menu entry is today, or why it adds none", () => {
    const evening = new Date(2026, 11, 16, 19, 0);
    const previews = snoozePresetPreviews(
      [
        { kind: "at", day: "today", time: "18:00" },
        { kind: "after", minutes: 60 },
        { kind: "after", minutes: 60 },
        { kind: "at", day: "today", time: "20:00" },
        { kind: "at", day: "tomorrow", time: "09:00" },
      ],
      evening,
    );
    expect(previews.map((preview) => ("text" in preview ? preview.text : preview.label))).toEqual([
      "Passed for today",
      "In 1 hour",
      "Duplicate of an option above",
      "Same time as an option above",
      "Tomorrow",
    ]);
  });

  it("spells the menu's order, telling apart two entries with one label by their time", () => {
    expect(snoozeMenuSummary(DEFAULT_SNOOZE_PRESETS, new Date(NOW))).toBe(
      "Menu now: In 1 hour · In 3 hours · This evening · Tomorrow · Next week · Indefinitely",
    );
    expect(snoozeMenuSummary([], new Date(NOW))).toBe("Menu now: Indefinitely");
  });
});

describe("sections", () => {
  it("keeps a pinned thread out of Working, and a grouped one in its group", () => {
    expect(sectionOf(thread("a", { section: "pinned", status: "working" }), NOW, true)).toBe("pinned");
    expect(sectionOf(thread("b", { status: "working" }), NOW, true)).toBe("working");
    expect(sectionOf(thread("b", { status: "waiting" }), NOW, true)).toBe("working");
    expect(sectionOf(thread("b", { status: "working" }), NOW, false)).toBe("active");
    expect(sectionOf(thread("c", { status: "working" }, { sidebar: { group: "g1" } }), NOW, true)).toBe("active");
    expect(sectionOf(thread("d", { status: "needs_you" }), NOW, true)).toBe("active");
  });

  it("BAR-39: wakes on new requests, failures and unread replies, but not on an old unread reply", () => {
    const snoozedAt = new Date(NOW - 1_000).toISOString();
    for (const status of ["needs_you", "failed", "done"] as const) {
      const row = { section: "snoozed", status } as const;
      const before = thread("a", row, { updated: NOW - 1_000, sidebar: { snoozedAt } });
      const after = thread("a", row, { updated: NOW, sidebar: { snoozedAt } });
      expect(sectionOf(before, NOW, false)).toBe("snoozed");
      expect(sectionOf(after, NOW, false)).toBe("active");
    }
    // No time of the snooze: a legacy one, or one Agent just made that the thread's info does not hold yet.
    for (const status of ["needs_you", "failed", "done"] as const) {
      const untimed = thread("b", { section: "snoozed", status }, { updated: NOW });
      expect(sectionOf(untimed, NOW, false)).toBe("snoozed");
    }
  });

  it("wakes a snooze at its time, or earlier when the thread asks for the user after it was snoozed", () => {
    const later = new Date(NOW + 3_600_000).toISOString();
    const earlier = new Date(NOW - 60_000).toISOString();
    const snoozedAt = new Date(NOW - 600_000).toISOString();
    expect(
      sectionOf(thread("a", { section: "snoozed" }, { sidebar: { snoozedUntil: later, snoozedAt } }), NOW, true),
    ).toBe("snoozed");
    expect(sectionOf(thread("a", { section: "snoozed" }, { sidebar: { snoozedUntil: earlier } }), NOW, true)).toBe(
      "active",
    );
    // A question asked before the snooze means "ask me later"; a new one wakes it.
    expect(
      sectionOf(
        thread(
          "a",
          { section: "snoozed", status: "needs_you" },
          { updated: NOW - 900_000, sidebar: { snoozedUntil: later, snoozedAt } },
        ),
        NOW,
        true,
      ),
    ).toBe("snoozed");
    expect(
      sectionOf(
        thread(
          "a",
          { section: "snoozed", status: "failed" },
          { updated: NOW - 1_000, sidebar: { snoozedUntil: later, snoozedAt } },
        ),
        NOW,
        true,
      ),
    ).toBe("active");
    // An ADE snooze from before the time was stored waits until woken by hand.
    expect(sectionOf(thread("a", { section: "snoozed" }), NOW, true)).toBe("snoozed");
  });

  it("reopens a settled thread that runs a turn sent after it was settled", () => {
    const settledAt = new Date(NOW - 600_000).toISOString();
    expect(sectionOf(thread("a", { section: "settled" }, { sidebar: { settledAt } }), NOW, true)).toBe("settled");
    expect(
      sectionOf(
        thread("a", { section: "settled", status: "working" }, { updated: NOW, sidebar: { settledAt } }),
        NOW,
        true,
      ),
    ).toBe("working");
  });

  it("orders snoozed by wake, settled newest first, working by the last send and attention first in Active", () => {
    const rows = [
      thread("s1", { section: "snoozed" }, { sidebar: { snoozedUntil: INDEFINITE_SNOOZE_UNTIL } }),
      thread("s2", { section: "snoozed" }, { sidebar: { snoozedUntil: new Date(NOW + 7_200_000).toISOString() } }),
      thread("s3", { section: "snoozed" }, { sidebar: { snoozedUntil: new Date(NOW + 60_000).toISOString() } }),
      thread("t1", { section: "settled" }, { sidebar: { settledAt: new Date(NOW - 50_000).toISOString() } }),
      thread("t2", { section: "settled" }, { sidebar: { settledAt: new Date(NOW - 5_000).toISOString() } }),
      thread("w1", { status: "working" }, { updated: NOW - 9_000 }),
      thread("w2", { status: "working" }, { updated: NOW - 1_000 }),
      thread("a1", {}, { updated: NOW - 1_000 }),
      thread("a2", { status: "needs_you" }, { updated: NOW - 90_000 }),
      thread("a3", { status: "done" }, { updated: NOW - 5_000 }),
    ];
    const parts = partition(rows, { now: NOW, workingShelf: true, boring: false, threadSort: "updated_at" });
    expect(ids(parts.snoozed)).toEqual(["s3", "s2", "s1"]);
    expect(ids(parts.settled)).toEqual(["t2", "t1"]);
    expect(ids(parts.working)).toEqual(["w2", "w1"]);
    expect(ids(parts.active)).toEqual(["a3", "a2", "a1"]);
    expect(parts.woke).toEqual([]);
    expect(parts.nextWakeAt).toBe(NOW + 60_000);
  });

  it("lists the expired and the early woken snoozes and the reopened settles so the window can store them", () => {
    const rows = [
      thread("x", { section: "snoozed" }, { sidebar: { snoozedUntil: new Date(NOW - 1).toISOString() } }),
      thread(
        "y",
        { section: "settled", status: "working" },
        { updated: NOW, sidebar: { settledAt: new Date(NOW - 9).toISOString() } },
      ),
    ];
    const parts = partition(rows, { now: NOW, workingShelf: true, boring: false, threadSort: "updated_at" });
    expect(parts.woke).toEqual(["x", "y"]);
  });

  it("keeps a discarded draft out of every section while its undo lasts, and lists it to finish later", () => {
    const rows = [
      {
        ...thread(
          "d",
          {},
          { titled: false, draft: true, sidebar: { discardedAt: new Date(NOW - 1000).toISOString() } },
        ),
        draft: true,
      },
      thread("a"),
    ];
    const parts = partition(rows, { now: NOW, workingShelf: true, boring: false, threadSort: "updated_at" });
    expect(ids(parts.drafts)).toEqual([]);
    expect(ids(parts.active)).toEqual(["a"]);
    expect(parts.discarded).toEqual([{ id: "d", at: NOW - 1000 }]);
  });
});

describe("the list's rows", () => {
  const listing = {
    groups: [
      { title: "Drafts", kind: { kind: "drafts" as const }, rows: [row("draft", { title: "New session" })] },
      {
        title: "/work/repo",
        kind: { kind: "project" as const, label: "repo", monogram: "R", pinned: false, hidden: false },
        rows: [row("p"), row("child", { nested: true })],
      },
      {
        title: "/work/hidden",
        kind: { kind: "project" as const, label: "hidden", monogram: "H", pinned: false, hidden: true },
        rows: [row("h", { project: "/work/hidden" })],
      },
    ],
    notices: [],
  };

  it("joins core's groups with the stored state, drafts and nested children kept apart", () => {
    const rows = threadRows(listing.groups, [info("p"), info("child")]);
    expect(ids(rows)).toEqual(["draft", "p", "h"]);
    expect(rows[0]!.draft).toBe(true);
    expect(ids(rows[1]!.children)).toEqual(["child"]);
    expect(rows[2]!.hiddenProject).toBe(true);
    expect(rows[1]!.info?.id).toBe("p");
  });

  it("reads the machine from an attached session's command", () => {
    expect(environmentOf(["agent", "serve"])).toBeNull();
    expect(environmentOf(["agent", "attach", "--on", "studio", "abc"])).toBe("studio");
    // Core's `attach::host` treats `--on local` as this machine.
    expect(environmentOf(["agent", "serve", "--on", "local"])).toBeNull();
    expect(environmentOf(["agent", "serve", "--on=local"])).toBeNull();
  });

  it("starts a new session on the other computer the filter leaves, if the project is there", () => {
    const on = (project: string, host?: string) => ({
      project,
      command: ["agent", "serve", ...(host ? ["--on", host] : [])],
    });
    const sessions = [on("/orchard"), on("/orchard", "mini"), on("/meadow")];
    expect(filteredHost(["local"], sessions, "/orchard")).toBe("mini");
    expect(filteredHost(["local"], sessions, "/meadow")).toBeNull();
    expect(filteredHost(["mini"], sessions, "/orchard")).toBeNull();
    expect(filteredHost([], sessions, "/orchard")).toBeNull();
    expect(filteredHost(["local", "mini"], sessions, "/orchard")).toBeNull();
    expect(filteredHost(["local"], [...sessions, on("/field", "studio")], "/orchard")).toBeNull();
  });
});

describe("the flat list a virtual list draws", () => {
  const base = { now: NOW, workingShelf: true, boring: false, threadSort: "updated_at" as const };

  it("lists drafts, Pinned, Needs you, Working and Idle, then the folded Snoozed and Settled shelves", () => {
    const rows = [
      { ...thread("d"), draft: true },
      thread("p", { section: "pinned" }),
      thread("a"),
      thread("n", { status: "needs_you" }),
      thread("u", {}, { unread: true }),
      thread("w", { status: "working" }),
      thread("s", { section: "snoozed" }),
      thread("t", { section: "settled" }),
    ];
    const items = buildItems(partition(rows, base), { ...base, prefs: DEFAULT_PREFS, current: undefined });
    expect(items.map((item) => item.key)).toEqual([
      "row:d",
      "divider:drafts",
      "boundary:pinned",
      "row:p",
      "boundary:needs-you",
      "row:n",
      "row:u",
      "shelf:working",
      "row:w",
      "boundary:active",
      "row:a",
      "spacer",
      "shelf:snoozed",
      "shelf:settled",
    ]);
    const shelves = items.filter((item) => item.kind === "shelf");
    expect(shelves.map((item) => item.kind === "shelf" && [item.shelf, item.count, item.expanded])).toEqual([
      ["working", 1, true],
      ["snoozed", 1, false],
      ["settled", 1, false],
    ]);
  });

  it("keeps the open thread listed under its folded shelf", () => {
    const rows = [thread("a"), thread("t", { section: "settled" })];
    const items = buildItems(partition(rows, base), { ...base, prefs: DEFAULT_PREFS, current: "t" });
    expect(items.map((item) => item.key)).toEqual(["boundary:active", "row:a", "spacer", "shelf:settled", "row:t"]);
  });

  it("pages Settled by 10, then 25 more", () => {
    const rows = Array.from({ length: 12 }, (_, index) =>
      thread(
        `t${index}`,
        { section: "settled" },
        { sidebar: { settledAt: new Date(NOW - index * 1000).toISOString() } },
      ),
    );
    const prefs = { ...DEFAULT_PREFS, shelves: { working: false, snoozed: false, settled: true } };
    const items = buildItems(partition(rows, base), { ...base, prefs, current: undefined });
    expect(items.filter((item) => item.kind === "row")).toHaveLength(SETTLED_INITIAL_COUNT);
    const more = items.find((item) => item.kind === "more");
    expect(more && more.kind === "more" && more.label).toBe("Show 2 more");
    const all = buildItems(partition(rows, base), { ...base, prefs, current: undefined, settledLimit: 35 });
    expect(all.filter((item) => item.kind === "row")).toHaveLength(12);
  });

  it("shows nothing but the empty state when no thread is listed, and Settled always otherwise", () => {
    expect(buildItems(partition([], base), { ...base, prefs: DEFAULT_PREFS, current: undefined })).toEqual([]);
    const only = buildItems(partition([thread("a")], base), { ...base, prefs: DEFAULT_PREFS, current: undefined });
    expect(only.map((item) => item.key)).toEqual(["boundary:active", "row:a", "spacer", "shelf:settled"]);
  });

  it("shows an empty Pinned and Idle to drop on while a row is dragged", () => {
    const rows = [thread("n", { status: "needs_you" })];
    const labels = (dragging: boolean) =>
      buildItems(partition(rows, base), { ...base, prefs: DEFAULT_PREFS, current: undefined, dragging }).flatMap(
        (item) => (item.kind === "boundary" ? [item.label] : []),
      );
    expect(labels(false)).toEqual(["Needs you"]);
    expect(labels(true)).toEqual(["Pinned", "Needs you", "Idle"]);
  });

  it("puts a thread group's members together under its heading, and a folded group shows its most urgent status", () => {
    const prefs = {
      ...DEFAULT_PREFS,
      groupsEnabled: true,
      groups: [{ id: "g1", name: "Launch", icon: null, color: null, collapsed: false }],
    };
    const rows = [
      thread("a", {}, { updated: NOW - 1_000 }),
      thread("g-old", { status: "needs_you" }, { updated: NOW - 90_000, sidebar: { group: "g1" } }),
      thread("b", {}, { updated: NOW - 5_000 }),
      thread("g-new", { status: "working" }, { updated: NOW - 2_000, sidebar: { group: "g1" } }),
    ];
    const items = buildItems(partition(rows, { ...base, groups: prefs.groups }), {
      ...base,
      prefs,
      current: undefined,
    });
    const keys = items.map((item) => item.key);
    expect(keys.indexOf("group:g1")).toBeLessThan(keys.indexOf("row:g-old"));
    expect(keys.indexOf("row:g-new") - keys.indexOf("row:g-old")).toBe(1);
    // The member that needs the user takes the whole group to Needs you.
    expect(keys.indexOf("row:g-new")).toBeLessThan(keys.indexOf("boundary:active"));
    expect(groupUrgency(rows.filter((each) => each.info?.sidebar.group === "g1"))).toBe("needs_you");
    const folded = { ...prefs, groups: [{ ...prefs.groups[0]!, collapsed: true }] };
    const foldedItems = buildItems(partition(rows, { ...base, groups: folded.groups }), {
      ...base,
      prefs: folded,
      current: undefined,
    });
    expect(foldedItems.some((item) => item.key === "row:g-old")).toBe(false);
    // Turning thread groups off lists the members as plain rows and keeps their group.
    const off = buildItems(partition(rows, base), {
      ...base,
      prefs: { ...prefs, groupsEnabled: false },
      current: undefined,
    });
    expect(off.some((item) => item.kind === "group")).toBe(false);
    expect(off.filter((item) => item.kind === "row")).toHaveLength(4);
  });

  // T3's `planDrop`: unpinned members of a pinned group follow its pinned members and hold no place of their own.
  it("lists a group a pinned member takes to Pinned where its pinned members are, the unpinned ones after them", () => {
    const groups = [{ id: "g", name: "Launch", icon: null, color: null, collapsed: false }];
    const prefs = { ...DEFAULT_PREFS, groupsEnabled: true, groups };
    const rows = [
      thread("p", { section: "pinned" }, { order: 5 }),
      thread("q1", { section: "pinned" }, { order: 10, sidebar: { group: "g" } }),
      // Never dragged, so it has no place: by its age alone it would come first.
      thread("q2", {}, { sidebar: { group: "g" } }),
      thread("a"),
    ];
    const parts = partition(rows, { ...base, groups });
    expect(ids(parts.pinned)).toEqual(["p", "q1", "q2"]);
    const keys = buildItems(parts, { ...base, prefs, current: undefined }).map((item) => item.key);
    expect(keys.slice(1, 5)).toEqual(["row:p", "group:g", "row:q1", "row:q2"]);
  });

  it("in the boring sidebar lists Active by project folder, six per folder, without a Working shelf", () => {
    const boring = { ...base, boring: true };
    const rows = [
      thread("p", { section: "pinned" }),
      ...Array.from({ length: 8 }, (_, index) =>
        thread(`r${index}`, { status: index === 0 ? "working" : "idle" }, { updated: NOW - index }),
      ),
      thread("o", { project: "/work/other", project_label: "other" }),
      thread("s", { section: "snoozed" }),
    ];
    const prefs = { ...DEFAULT_PREFS, boring: true };
    const items = buildItems(partition(rows, boring), { ...boring, prefs, current: undefined });
    const keys = items.map((item) => item.key);
    expect(keys[1]).toBe("row:p");
    expect(keys).toContain("folder:/work/repo");
    expect(keys).toContain("folder:/work/other");
    expect(keys).not.toContain("shelf:working");
    const more = items.find((item) => item.kind === "more" && item.target === "/work/repo");
    expect(more && more.kind === "more" && more.label).toBe("Show 2 more");
    expect(keys.indexOf("shelf:snoozed")).toBeGreaterThan(keys.indexOf("folder:/work/other"));
  });

  it("hides tagged threads from the list but not from a search", () => {
    const prefs = { ...DEFAULT_PREFS, hideTagged: true, hiddenTags: ["bot"] };
    const rows = [thread("a"), thread("b", {}, { sidebar: { tags: ["bot"] } })];
    const items = buildItems(partition(rows, base), { ...base, prefs, current: undefined });
    expect(items.map((item) => item.key)).toEqual(["boundary:active", "row:a", "spacer", "shelf:settled"]);
    const searched = buildItems(partition(rows, base), { ...base, prefs, current: undefined, query: "b" });
    expect(searched.map((item) => item.key)).toContain("row:b");
  });
});

// T3's `thread.next` and `thread.previous` (`Sidebar.tsx`): `resolveAdjacentThreadId` (`Sidebar.logic.ts`) over
// `orderedRowKeys`, the listed drafts and then `orderedThreadKeys`.
describe("thread.next and thread.previous", () => {
  const base = { now: NOW, workingShelf: true, boring: false, threadSort: "updated_at" as const };
  const rows = [
    { ...thread("d"), draft: true },
    thread("p", { section: "pinned" }),
    thread("a"),
    thread("b"),
    thread("w", { status: "working" }),
    thread("s", { section: "snoozed" }),
    thread("t", { section: "settled" }),
  ];
  const opened = { ...DEFAULT_PREFS, shelves: { working: true, snoozed: true, settled: true } };

  it("walks the drafts, Pinned, Active and the open shelves in the list's order, round at both ends", () => {
    const items = buildItems(partition(rows, base), { ...base, prefs: opened, current: "a" });
    const order = traversalOrder(items, false);
    expect(order).toEqual(["d", "p", "w", "a", "b", "s", "t"]);
    expect(adjacentThread(order, "a", "next")).toBe("b");
    expect(adjacentThread(order, "a", "previous")).toBe("w");
    expect(adjacentThread(order, "t", "next")).toBe("d");
    expect(adjacentThread(order, "d", "previous")).toBe("t");
  });

  it("goes to the first row, or the last going back, from a thread the list leaves out", () => {
    const order = ["d", "p", "a"];
    expect(adjacentThread(order, "gone", "next")).toBe("d");
    expect(adjacentThread(order, "gone", "previous")).toBe("a");
    expect(adjacentThread(order, null, "next")).toBe("d");
    expect(adjacentThread(order, null, "previous")).toBe("a");
    // The only listed thread has no other to go to, so the key does nothing.
    expect(adjacentThread(["a"], "a", "next")).toBeNull();
    expect(adjacentThread(["a"], "x", "previous")).toBe("a");
    expect(adjacentThread([], null, "next")).toBeNull();
  });

  it("skips what a folded shelf, group or folder hides, but not the open thread it keeps", () => {
    const shelves = { working: false, snoozed: false, settled: false };
    const folded = buildItems(partition(rows, base), { ...base, prefs: { ...DEFAULT_PREFS, shelves }, current: "s" });
    expect(traversalOrder(folded, false)).toEqual(["d", "p", "a", "b", "s"]);

    const prefs = {
      ...DEFAULT_PREFS,
      groupsEnabled: true,
      groups: [{ id: "g1", name: "Launch", icon: null, color: null, collapsed: true }],
    };
    const members = [
      thread("a"),
      thread("g1a", {}, { sidebar: { group: "g1" } }),
      thread("g1b", {}, { sidebar: { group: "g1" } }),
    ];
    const grouped = buildItems(partition(members, { ...base, groups: prefs.groups }), {
      ...base,
      prefs,
      current: "g1b",
    });
    expect(traversalOrder(grouped, false)).toEqual(["a", "g1b"]);

    const boring = { ...base, boring: true };
    const inFolders = [
      thread("a", {}, { updated: NOW - 1_000 }),
      thread("o1", { project: "/work/other", project_label: "other" }),
      thread("o2", { project: "/work/other", project_label: "other" }),
    ];
    const closed = { ...DEFAULT_PREFS, boring: true, collapsedFolders: ["/work/other"] };
    const folders = buildItems(partition(inFolders, boring), { ...boring, prefs: closed, current: "o2" });
    expect(traversalOrder(folders, false)).toEqual(["a", "o2"]);
  });

  it("walks a crew the list shows after its coordinator", () => {
    const coordinator = { ...thread("c", { coordinator: true }), children: [thread("c1", { nested: true })] };
    const items = buildItems(partition([coordinator, thread("z")], base), {
      ...base,
      prefs: DEFAULT_PREFS,
      current: undefined,
    });
    expect(traversalOrder(items, false)).toEqual(["c", "c1", "z"]);
  });

  it("leaves the drafts out while a search is open, as T3's search hides them", () => {
    const items = buildItems(partition(rows, base), { ...base, prefs: opened, current: "a" });
    expect(traversalOrder(items, true)).toEqual(["p", "w", "a", "b", "s", "t"]);
  });

  it("starts a crew member the list folds away from its coordinator's row", () => {
    const order = ["d", "p", "a"];
    const parents = new Map([
      ["kid", "a"],
      ["grandkid", "kid"],
    ]);
    const parentOf = (id: string) => parents.get(id);
    expect(listedAncestor(order, "grandkid", parentOf)).toBe("a");
    expect(adjacentThread(order, listedAncestor(order, "grandkid", parentOf), "previous")).toBe("p");
    expect(listedAncestor(order, "a", parentOf)).toBe("a");
    expect(listedAncestor(order, "lost", parentOf)).toBe("lost");
    expect(listedAncestor(order, undefined, parentOf)).toBeNull();
    // Core's empty parent ends the walk, and so does a loop.
    expect(listedAncestor(order, "top", () => "")).toBe("top");
    const loop = new Map([
      ["x", "y"],
      ["y", "x"],
    ]);
    expect(listedAncestor(order, "x", (id) => loop.get(id))).toBe("x");
  });
});

describe("menus", () => {
  const presets = resolveSnoozePresets(new Date(NOW), DEFAULT_SNOOZE_PRESETS);
  const idle: ThreadMenuState = {
    canOperate: true,
    isPinned: false,
    isSettled: false,
    isSnoozed: false,
    canSnoozeNow: true,
    isRunning: false,
    hasCompletedRun: true,
    isUnread: false,
    isArchived: false,
    branch: "feature/x",
    grouped: undefined,
    canMoveWorkspace: true,
    canTurnIntoProject: false,
    canContinueElsewhere: false,
    canPopout: false,
    canOpenInLane: true,
    supportsTitleRegeneration: false,
    isRegeneratingTitle: false,
    confirmsDelete: true,
    presets,
  };

  it("only offers force stop on a running, writable, locally owned agent", () => {
    const active = { ...idle, isRunning: true, canForceStop: true };
    expect(menuIds(threadMenu(active))).toContain("force-stop");
    for (const change of [{ isRunning: false }, { canForceStop: false }, { canOperate: false }, { isArchived: true }]) {
      expect(menuIds(threadMenu({ ...active, ...change }))).not.toContain("force-stop");
    }
  });

  it("lists the row menu in T3's four groups, with one Organize entry shown directly", () => {
    const menu = threadMenu(idle);
    expect(menuIds(menu)).toEqual([
      "pin",
      "snooze",
      "settle",
      "mark-unread",
      "rename",
      "move-workspace",
      "open-in-lane",
      "copy-thread",
      "copy",
      "archive",
      "delete",
    ]);
    expect(menu.filter((node) => node.separatorBefore).map((node) => node.id)).toEqual([
      "rename",
      "open-in-lane",
      "archive",
    ]);
    const snooze = menu.find((node) => node.id === "snooze")!;
    expect(snooze.children!.map((node) => node.label)).toEqual([...presets.map((preset) => preset.label), "Custom…"]);
    expect(snooze.children!.at(-1)!.separatorBefore).toBe(true);
    expect(menu.find((node) => node.id === "copy")!.children!.map((node) => node.label)).toEqual([
      "Thread ID",
      "Branch",
      "Path",
    ]);
    expect(menu.find((node) => node.id === "delete")).toMatchObject({ label: "Delete…", destructive: true });
    expect(menu.find((node) => node.id === "copy-thread")!.label).toBe("Copy link");
  });

  it("names the way back for a pinned, settled or snoozed thread and blocks archive and moves while it runs", () => {
    const pinned = threadMenu({ ...idle, isPinned: true, isSettled: true, isSnoozed: true });
    expect(pinned.slice(0, 3).map((node) => node.label)).toEqual(["Unpin", "Wake", "Un-settle"]);
    const running = threadMenu({ ...idle, isRunning: true, hasCompletedRun: true });
    expect(menuIds(running)).not.toContain("mark-unread");
    expect(running.find((node) => node.id === "archive")!.disabled).toBe(true);
    expect(running.find((node) => node.id === "move-workspace")!.disabled).toBe(true);
    const noBranch = threadMenu({ ...idle, branch: null, confirmsDelete: false });
    expect(noBranch.find((node) => node.id === "copy")!.children!.map((node) => node.id)).toEqual([
      "copy-thread-id",
      "copy-branch",
      "copy-path",
    ]);
    expect(
      noBranch.find((node) => node.id === "copy")!.children!.find((node) => node.id === "copy-branch")?.disabled,
    ).toBe(true);
    expect(noBranch.find((node) => node.id === "delete")!.label).toBe("Delete");
  });

  it("gathers groups, moves and Turn into project under Organize, and marks an unread thread read", () => {
    const menu = threadMenu({ ...idle, grouped: true, canTurnIntoProject: true, isUnread: true });
    const organize = menu.find((node) => node.id === "organize")!;
    expect(organize.label).toBe("Organize");
    expect(organize.children!.map((node) => node.label)).toEqual([
      "Move to group…",
      "Remove from group",
      "Move to project…",
      "Turn into project",
    ]);
    expect(menuIds(menu)).toContain("mark-read");
    expect(menuIds(menu)).not.toContain("mark-unread");
  });

  it("locks what changes the thread for a read-only client but keeps copying and read markers", () => {
    const menu = threadMenu({ ...idle, canOperate: false, grouped: false });
    const enabled = menu.filter((node) => !node.disabled).map((node) => node.id);
    expect(enabled).toEqual(["mark-unread", "open-in-lane", "copy-thread", "copy"]);
  });

  it("offers an archived thread only its way back, Delete and copying", () => {
    expect(menuIds(threadMenu({ ...idle, isArchived: true }))).toEqual(["unarchive", "copy-thread", "copy", "delete"]);
  });

  // The open thread's title menu: T3's `buildThreadActionMenuItems`, opened by `chat/ChatHeader.tsx`.
  const header: HeaderMenuState = {
    canOperate: true,
    canFind: true,
    canPopout: true,
    canRename: true,
    groups: undefined,
    grouped: false,
    branch: "feature/x",
    isPinned: false,
    isSettled: false,
    autoSettleEnabled: true,
    isSnoozed: false,
    canSnoozeNow: true,
    isRunning: false,
    hasCompletedRun: true,
    isUnread: false,
    isArchived: false,
    supportsTitleRegeneration: false,
    isRegeneratingTitle: false,
    canMoveWorkspace: true,
    canContinueElsewhere: true,
    canTurnIntoProject: true,
    hasProject: true,
    presets,
  };

  it("offers title generation only on supported threads and blocks overlapping writes", () => {
    for (const nodes of [headerMenu(header), threadMenu(idle)]) {
      expect(nodes.some(({ id }) => id === "regenerate-title")).toBe(false);
    }
    for (const isRunning of [false, true]) {
      for (const isRegeneratingTitle of [false, true]) {
        const flags = { supportsTitleRegeneration: true, isRegeneratingTitle, isRunning };
        for (const nodes of [headerMenu({ ...header, ...flags }), threadMenu({ ...idle, ...flags })]) {
          expect(nodes.find(({ id }) => id === "regenerate-title")).toMatchObject({
            disabled: isRunning || isRegeneratingTitle,
            label: isRegeneratingTitle ? "Regenerating…" : "Regenerate title",
          });
          expect(nodes.find(({ id }) => id === "rename")?.disabled).toBe(isRegeneratingTitle);
        }
      }
    }
  });

  it("lists the title menu as T3's header does: Find, New thread on the branch and Auto-settle, no fork or guest link", () => {
    const menu = headerMenu(header);
    expect(menu.map((node) => node.label)).toEqual([
      "Find in thread",
      "Pop out into window",
      "New thread on feature/x",
      "Pin thread",
      "Settle thread",
      "Snooze",
      "Rename thread",
      "Mark unread",
      "Move to project…",
      "Continue on another machine…",
      "Turn into project",
      "Auto-settle behavior",
      "Copy link",
      "Copy other",
      "Project settings",
      "Archive thread",
      "Delete",
    ]);
    expect(menu.filter((node) => node.separatorBefore).map((node) => node.id)).toEqual([
      "rename",
      "copy-thread",
      "archive",
    ]);
    expect(menu.find((node) => node.id === "snooze")!.children!.map((node) => node.id)).toEqual([
      ...presets.map((preset) => `snooze:${preset.id}`),
      "snooze:custom",
    ]);
    expect(menu.find((node) => node.id === "auto-settle")!.children).toEqual([
      { id: "auto-settle:enabled", label: "Follow settings", checked: true },
      { id: "auto-settle:disabled", label: "Never", checked: false },
    ]);
    expect(menu.find((node) => node.id === "copy")!.children!.map((node) => node.label)).toEqual([
      "Thread ID",
      "Branch",
      "Path",
    ]);
    // T3's header always says Delete; it asks first only while the confirm setting is on.
    expect(menu.find((node) => node.id === "delete")).toMatchObject({ label: "Delete", destructive: true });
  });

  it("follows the thread in its title menu: the way back, a running turn, no branch, project or rename", () => {
    const back = headerMenu({
      ...header,
      isPoppedOut: true,
      isPinned: true,
      isSettled: true,
      isSnoozed: true,
      autoSettleEnabled: false,
    });
    expect(back.slice(0, 2).map((node) => node.label)).toEqual(["Return to main window", "Find in thread"]);
    expect(back.slice(3, 6).map((node) => node.label)).toEqual(["Unpin thread", "Un-settle thread", "Wake thread"]);
    expect(back.find((node) => node.id === "auto-settle")!.children!.map((node) => node.checked)).toEqual([
      false,
      true,
    ]);
    const bare = headerMenu({
      ...header,
      canFind: false,
      canPopout: false,
      branch: null,
      canRename: false,
      canSnoozeNow: false,
      hasCompletedRun: false,
      canMoveWorkspace: false,
      canContinueElsewhere: false,
      canTurnIntoProject: false,
      hasProject: false,
    });
    expect(menuIds(bare)).toEqual([
      "pin",
      "settle",
      "snooze",
      "rename",
      "auto-settle",
      "copy-thread",
      "copy",
      "archive",
      "delete",
    ]);
    expect(bare.filter((node) => node.disabled).map((node) => node.id)).toEqual(["snooze", "rename"]);
    expect(bare.find((node) => node.id === "copy")!.children!.map((node) => node.id)).toEqual([
      "copy-thread-id",
      "copy-branch",
      "copy-path",
    ]);
    expect(menuIds(headerMenu({ ...header, isUnread: true }))).toContain("mark-read");
    expect(menuIds(headerMenu({ ...header, isUnread: true, isRunning: true }))).not.toContain("mark-read");
    const running = headerMenu({ ...header, isRunning: true });
    expect(menuIds(running)).not.toContain("mark-unread");
    expect(running.filter((node) => node.disabled).map((node) => node.id)).toEqual([
      "move-workspace",
      "turn-into-project",
      "archive",
    ]);
    const archived = headerMenu({ ...header, isArchived: true });
    expect(archived.find((node) => node.id === "unarchive")).toEqual({
      id: "unarchive",
      label: "Unarchive",
      separatorBefore: true,
    });
    expect(menuIds(archived)).not.toContain("archive");
  });

  it("lists the groups a thread can join in its title menu, and the group dialog when there are none", () => {
    const none = headerMenu({ ...header, groups: [] });
    expect(none.slice(5, 7)).toEqual([
      { id: "snooze", label: "Snooze", disabled: false, children: expect.any(Array) },
      { id: "group", label: "Add to group…" },
    ]);
    const some = headerMenu({ ...header, groups: [{ id: "g2", name: "Two" }], grouped: true });
    expect(menuIds(some).slice(5, 9)).toEqual(["snooze", "groups", "ungroup", "rename"]);
    expect(some.find((node) => node.id === "groups")).toEqual({
      id: "groups",
      label: "Move to group",
      children: [
        { id: "group:g2", label: "Two" },
        { id: "group", label: "New group…", separatorBefore: true },
      ],
    });
    expect(some.find((node) => node.id === "ungroup")!.label).toBe("Remove from group");
  });

  it("locks the title menu for a read-only client but keeps navigation, copying and triage it may do", () => {
    const locked = headerMenu({ ...header, canOperate: false, groups: [] });
    expect(locked.filter((node) => !node.disabled).map((node) => node.id)).toEqual([
      "find",
      "popout",
      "new-thread-on-branch",
      "mark-unread",
      "copy-thread",
      "copy",
      "project-settings",
    ]);
    expect(locked.find((node) => node.id === "auto-settle")!.children!.every((node) => node.disabled)).toBe(true);
    const triage = headerMenu({ ...header, canOperate: false, canTriage: true });
    expect(triage.filter((node) => !node.disabled).map((node) => node.id)).toContain("settle");
    expect(triage.find((node) => node.id === "snooze")!.disabled).toBeFalsy();
  });

  it("shows the keys that run an entry on the open thread beside it in the title menu", () => {
    const keys: Record<string, string> = { "thread.pin": "⌘⇧P", "thread.settle": "⌘⇧S", "thread.popout": "⌘⇧O" };
    const menu = headerMenu({ ...header, shortcutLabel: (command) => keys[command] ?? null });
    expect(menu.filter((node) => node.detail).map((node) => [node.id, node.detail])).toEqual([
      ["popout", "⌘⇧O"],
      ["pin", "⌘⇧P"],
      ["settle", "⌘⇧S"],
    ]);
  });

  it("runs every entry of the title and row menus with the sidebar's action for it (BAR-17, BAR-36)", () => {
    const row = thread("t1", { cwd: "/work/repo/t1" });
    const calls: unknown[][] = [];
    const record =
      (name: string) =>
      (...args: unknown[]) =>
        void calls.push([name, ...args]);
    const on: ThreadActions = {
      pin: record("pin"),
      unpin: record("unpin"),
      settle: record("settle"),
      unsettle: record("unsettle"),
      snooze: record("snooze"),
      customSnooze: record("customSnooze"),
      wake: record("wake"),
      dismissWoke: record("dismissWoke"),
      markRead: record("markRead"),
      rename: record("rename"),
      regenerateTitle: record("regenerateTitle"),
      find: record("find"),
      newThreadOnBranch: record("newThreadOnBranch"),
      group: record("group"),
      joinGroup: record("joinGroup"),
      ungroup: record("ungroup"),
      autoSettle: record("autoSettle"),
      moveWorkspace: record("moveWorkspace"),
      turnIntoProject: record("turnIntoProject"),
      handOff: record("handOff"),
      popOut: record("popOut"),
      openInLane: record("openInLane"),
      copy: record("copy"),
      link: (id) => `agent://threads/${id}`,
      branchOf: () => "feature/x",
      archive: record("archive"),
      unarchive: record("unarchive"),
      remove: record("remove"),
      discard: record("discard"),
      projectSettings: record("projectSettings"),
    };
    const ids = ["t1"];
    const expected: Record<string, unknown[]> = {
      find: ["find", row],
      popout: ["popOut", row],
      "new-thread-on-branch": ["newThreadOnBranch", row],
      pin: ["pin", ids],
      unpin: ["unpin", ids],
      settle: ["settle", ids],
      unsettle: ["unsettle", ids],
      ...Object.fromEntries(presets.map((preset) => [`snooze:${preset.id}`, ["snooze", ids, preset.id]])),
      "snooze:custom": ["customSnooze", ids],
      unsnooze: ["wake", ids],
      "dismiss-woke": ["dismissWoke", ids],
      "group:g2": ["joinGroup", ids, "g2"],
      group: ["group", ids],
      ungroup: ["ungroup", ids],
      rename: ["rename", row],
      "regenerate-title": ["regenerateTitle", row],
      "mark-unread": ["markRead", ids, true],
      "mark-read": ["markRead", ids, false],
      "move-workspace": ["moveWorkspace", row],
      "continue-elsewhere": ["handOff", row],
      "turn-into-project": ["turnIntoProject", row],
      "auto-settle:enabled": ["autoSettle", ids, true],
      "auto-settle:disabled": ["autoSettle", ids, false],
      "open-in-lane": ["openInLane", row],
      "copy-thread": ["copy", "agent://threads/t1"],
      "copy-thread-id": ["copy", "t1"],
      "copy-branch": ["copy", "feature/x"],
      "copy-path": ["copy", "/work/repo/t1"],
      "project-settings": ["projectSettings", row],
      archive: ["archive", ids],
      unarchive: ["unarchive", ids],
      delete: ["remove", ids],
      discard: ["discard", row],
    };
    const leaves = (nodes: MenuNode[]): string[] =>
      nodes.flatMap((node) => (node.children?.length ? leaves(node.children) : [node.id]));
    const grouped = { ...header, groups: [{ id: "g2", name: "Two" }], grouped: true };
    const menus = [
      headerMenu({ ...grouped, supportsTitleRegeneration: true }),
      headerMenu({ ...grouped, isPinned: true, isSettled: true, isSnoozed: true, isArchived: true }),
      threadMenu({ ...idle, isUnread: true, isArchived: false, canPopout: true, canContinueElsewhere: true }),
      draftMenu({ hasPath: true, hasBranch: true, hasProject: true }),
      [{ id: "dismiss-woke", label: "Dismiss Woke notification" }],
    ];
    const listed = new Set(menus.flatMap(leaves));
    expect([...listed].sort()).toEqual(Object.keys(expected).sort());
    for (const choice of listed) {
      calls.length = 0;
      runThreadAction(choice, ids, row, on);
      expect(calls, choice).toEqual([expected[choice]]);
    }
    // An entry the sidebar does not know does nothing.
    calls.length = 0;
    runThreadAction("share-guest", ids, row, on);
    expect(calls).toEqual([]);
  });

  it("disables a draft's Copy without a path or branch and puts Discard draft last", () => {
    expect(draftMenu({ hasPath: false, hasBranch: false, hasProject: false })).toEqual([
      { id: "copy", label: "Copy", disabled: true, children: [] },
      { id: "discard", label: "Discard draft", destructive: true, separatorBefore: true },
    ]);
    expect(menuIds(draftMenu({ hasPath: true, hasBranch: true, hasProject: true }))).toEqual([
      "copy",
      "project-settings",
      "discard",
    ]);
  });

  it("keeps ADE's project actions beside T3's in a project's menu", () => {
    expect(projectMenu({ pinned: false, hidden: false, hasSettings: true }).map((node) => node.label)).toEqual([
      "New session",
      "New session in a worktree",
      "Copy path",
      "Pin project",
      "Project settings",
      "Sleep project",
      "Hide project",
    ]);
    expect(projectMenu({ pinned: true, hidden: true, hasSettings: false }).map((node) => node.label)).toEqual([
      "New session",
      "New session in a worktree",
      "Copy path",
      "Unpin project",
      "Sleep project",
      "Show project",
    ]);
  });

  it("lists a group's actions as T3 does", () => {
    const repo = { project: "/work/repo", label: "repo" };
    const menu = groupMenu({
      section: "active",
      settled: false,
      snoozed: false,
      canEdit: true,
      destinations: [repo],
      presets,
    });
    expect(menu.map((node) => node.label)).toEqual([
      "New thread in group",
      "Pin group",
      "Settle group",
      "Snooze group",
      "Edit group",
      "Ungroup threads",
    ]);
    expect(menu.filter((node) => node.separatorBefore).map((node) => node.label)).toEqual(["Pin group", "Edit group"]);
    const parked = groupMenu({
      section: "pinned",
      settled: true,
      snoozed: true,
      canEdit: true,
      destinations: [repo, { project: "/work/other", label: "other" }],
      presets,
    });
    expect(parked[0]!.children!.map((node) => node.label)).toEqual(["repo", "other"]);
    expect(parked.map((node) => node.label)).toEqual([
      "New thread in group",
      "Unpin group",
      "Reopen group",
      "Wake group",
      "Edit group",
      "Ungroup threads",
    ]);
  });
});

describe("filters, navigation and views", () => {
  it("lists Settings always and the optional entries the device keeps", () => {
    expect(navigationEntries(DEFAULT_PREFS)).toEqual(["settings", "pullRequests", "issues", "usage"]);
    const prefs = { ...DEFAULT_PREFS, hiddenNavigation: ["issues" as const] };
    expect(navigationEntries(prefs)).toEqual(["settings", "pullRequests", "usage"]);
    expect(navigationSummary(prefs)).toBe("2 of 3 on");
  });

  it("loads a saved view without a filter whose value is gone, and says so", () => {
    const result = applySavedView(
      { status: "Needs you", agent: "codex", project: "/gone" },
      {
        agents: ["codex"],
        projects: ["/work/repo"],
      },
    );
    expect(result.filter).toEqual({ status: "Needs you", agent: "codex", project: null });
    expect(result.message).toBe("The view's project filter is no longer available, so the view loaded without it.");
  });

  it("scopes the list to the chosen projects and to the shown machines", () => {
    const rows = [thread("a"), thread("b", { project: "/work/other" }), thread("c", {}, { host: "studio" })];
    expect(ids(scopeRows(rows, { ...DEFAULT_PREFS, projectScope: ["/work/repo"] }))).toEqual(["a", "c"]);
    expect(ids(scopeRows(rows, { ...DEFAULT_PREFS, hiddenEnvironments: ["studio"] }))).toEqual(["a", "b"]);
  });

  it("switches to All projects when the last machine of the chosen project is hidden, and back when it shows again", () => {
    const machines = { "/work/repo": ["local"], "/work/other": ["local", "studio"] };
    const prefs = { ...DEFAULT_PREFS, projectScope: ["/work/repo"] };
    const hidden = toggleEnvironment(prefs, "local", false, machines);
    expect(hidden.projectScope).toEqual([]);
    expect(hidden.rememberedScope).toEqual(["/work/repo"]);
    expect(hidden.hiddenEnvironments).toEqual(["local"]);
    const shown = toggleEnvironment(hidden, "local", true, machines);
    expect(shown.projectScope).toEqual(["/work/repo"]);
    expect(shown.rememberedScope).toEqual([]);
  });
});

describe("gestures and keys", () => {
  const base = { now: NOW, workingShelf: true, boring: false, threadSort: "updated_at" as const };

  it("does nothing when a row drops on its own place, and files it by the section it lands in", () => {
    const rows = [thread("p", { section: "pinned" }), thread("a"), thread("b")];
    const items = buildItems(partition(rows, base), {
      ...base,
      prefs: DEFAULT_PREFS,
      current: undefined,
      dragging: true,
    });
    expect(dropIntent(items, "a", "a")).toBeNull();
    expect(dropIntent(items, "a", "p")).toEqual({ kind: "reorder", target: "p", section: "pinned" });
    expect(dropIntent(items, "p", "b")).toEqual({ kind: "reorder", target: "b", section: "active" });
    expect(dropIntent(items, "a", "shelf:settled")).toEqual({ kind: "file", section: "settled" });
  });

  // T3's `resolveSidebarDropTarget` (`Sidebar.logic.ts`): the group a dropped thread ends in is the one it lands in.
  it("joins a group where a row lands on its heading or a member, and leaves it for the loose rows (BAR-60)", () => {
    const groups = [{ id: "g1", name: "Launch", icon: null, color: null, collapsed: false }];
    const prefs = { ...DEFAULT_PREFS, groupsEnabled: true, groups };
    const rows = [
      thread("a"),
      thread("m1", {}, { sidebar: { group: "g1" } }),
      thread("m2", {}, { sidebar: { group: "g1" } }),
      thread("b"),
      thread("c"),
    ];
    const items = buildItems(partition(rows, { ...base, groups }), {
      ...base,
      prefs,
      current: undefined,
      dragging: true,
    });
    expect(dropIntent(items, "a", "group:g1")).toEqual({ kind: "group", group: "g1" });
    expect(dropIntent(items, "c", "m2")).toEqual({ kind: "group", group: "g1" });
    // Among the loose rows it leaves its group.
    expect(dropIntent(items, "m1", "a")).toEqual({ kind: "reorder", target: "a", section: "active", ungroup: true });
    expect(dropIntent(items, "m2", "c")).toEqual({ kind: "reorder", target: "c", section: "active", ungroup: true });
    // Right under its own group it stays in it, and among its members it only moves.
    expect(dropIntent(items, "m1", "b")).toEqual({ kind: "reorder", target: "b", section: "active" });
    expect(dropIntent(items, "m2", "m1")).toEqual({ kind: "reorder", target: "m1", section: "active" });
  });

  // T3's `resolveSidebarDropTarget`: a dragged heading carries its members as one block and stays in its section.
  it("moves a group's heading with its members above the row it lands on, within its section (BAR-60)", () => {
    const groups = [
      { id: "g1", name: "Launch", icon: null, color: null, collapsed: false },
      { id: "g2", name: "Docs", icon: null, color: null, collapsed: false },
    ];
    const prefs = { ...DEFAULT_PREFS, groupsEnabled: true, groups };
    const rows = [
      thread("p", { section: "pinned" }),
      thread("a"),
      thread("m1", {}, { sidebar: { group: "g1" } }),
      thread("m2", {}, { sidebar: { group: "g1" } }),
      thread("b"),
      thread("n1", {}, { sidebar: { group: "g2" } }),
      thread("c"),
    ];
    const items = buildItems(partition(rows, { ...base, groups }), {
      ...base,
      prefs,
      current: undefined,
      dragging: true,
    });
    const move = (target: string) => ({
      kind: "move-group",
      group: "g1",
      target,
      section: "active",
      members: ["m1", "m2"],
    });
    expect(dropIntent(items, "group:g1", "c")).toEqual(move("c"));
    expect(dropIntent(items, "group:g1", "a")).toEqual(move("a"));
    // On another group it goes above that group's heading, not into it.
    expect(dropIntent(items, "group:g1", "group:g2")).toEqual(move("n1"));
    expect(dropIntent(items, "group:g1", "n1")).toEqual(move("n1"));
    // Onto itself, just under its own block, or into another section or a shelf, it stays where it is.
    expect(dropIntent(items, "group:g1", "group:g1")).toBeNull();
    expect(dropIntent(items, "group:g1", "m2")).toBeNull();
    expect(dropIntent(items, "group:g1", "b")).toBeNull();
    expect(dropIntent(items, "group:g1", "p")).toBeNull();
    expect(dropIntent(items, "group:g1", "shelf:settled")).toBeNull();
    // In Pinned only the pinned members hold a place: the unpinned ones follow them.
    const pinnedRows = [
      thread("p", { section: "pinned" }, { order: 1 }),
      thread("q1", { section: "pinned" }, { order: 2, sidebar: { group: "g2" } }),
      thread("q2", {}, { sidebar: { group: "g2" } }),
    ];
    const pinnedItems = buildItems(partition(pinnedRows, { ...base, groups }), {
      ...base,
      prefs,
      current: undefined,
      dragging: true,
    });
    expect(dropIntent(pinnedItems, "group:g2", "p")).toEqual({
      kind: "move-group",
      group: "g2",
      target: "p",
      section: "pinned",
      members: ["q1"],
    });
  });

  // Core files a drop just above its target, so members dropped each above the target would tie on that place.
  it("moves a group's members from the last up, each above the next, so they keep their order (BAR-60)", () => {
    expect(groupMoves(["m1", "m2", "m3"], "t")).toEqual([
      ["m3", "t"],
      ["m2", "m3"],
      ["m1", "m2"],
    ]);
    expect(groupMoves([], "t")).toEqual([]);
  });

  // T3's server on `thread.group.set` (`Orchestrator.ts`): a join never hides a request or a failure.
  it("puts a thread that joins a group asleep to the last member to sleep until the latest wake (BAR-60)", () => {
    const soon = new Date(NOW + 3_600_000).toISOString();
    const later = new Date(NOW + 7_200_000).toISOString();
    const asleep = (id: string, until: string) =>
      thread(
        id,
        { section: "snoozed" },
        { sidebar: { group: "g1", snoozedUntil: until, snoozedAt: new Date(NOW - 1000).toISOString() } },
      );
    const members = [asleep("m1", soon), asleep("m2", later)];
    expect(joinedWake(thread("a"), members, "g1", NOW)).toBe(later);
    // A settled member does not count, nor a crew member core draws on its parent's rail.
    const settled = thread("s", { section: "settled" }, { sidebar: { group: "g1" } });
    const crew = thread("k", { nested: true }, { sidebar: { group: "g1" } });
    expect(joinedWake(thread("a"), [...members, settled, crew], "g1", NOW)).toBe(later);
    // One member awake, woken by a request since its snooze too, or none listed: the thread joins as it is.
    const awake = thread("m3", {}, { sidebar: { group: "g1" } });
    const raised = thread(
      "m4",
      { section: "snoozed", status: "needs_you" },
      { updated: NOW, sidebar: { group: "g1", snoozedUntil: later, snoozedAt: new Date(NOW - 5000).toISOString() } },
    );
    expect(joinedWake(thread("a"), [...members, awake], "g1", NOW)).toBeNull();
    expect(joinedWake(thread("a"), [...members, raised], "g1", NOW)).toBeNull();
    expect(joinedWake(thread("a"), [], "g1", NOW)).toBeNull();
    // Nor for a thread that asks for the user, failed, is pinned, settled, archived or snoozed, or is in it already.
    for (const row of [
      thread("q", { status: "needs_you" }),
      thread("f", { status: "failed" }),
      thread("p", { section: "pinned" }),
      thread("t", { section: "settled" }),
      thread("x", { archived: true }),
      thread("z", { section: "snoozed" }, { sidebar: { snoozedUntil: soon } }),
      asleep("m1", soon),
    ])
      expect(joinedWake(row, members, "g1", NOW)).toBeNull();
    // A snooze that is over does not keep it out.
    const woken = thread("w", { section: "snoozed" }, { sidebar: { snoozedUntil: new Date(NOW - 1).toISOString() } });
    expect(joinedWake(woken, members, "g1", NOW)).toBe(later);
  });

  it("BAR-57: moving a folder works in both directions and respects the pin boundary", () => {
    const boring = { ...base, boring: true };
    const projects = ["/one", "/two", "/three"];
    const rows = projects.map((project, i) => thread(String(i), { project, project_label: project.slice(1) }));
    const items = buildItems(partition(rows, boring), {
      ...boring,
      prefs: { ...DEFAULT_PREFS, boring: true, projectSort: "manual", projectOrder: projects },
      current: undefined,
    });
    expect(dropIntent(items, "folder:/one", "folder:/three")).toEqual({
      kind: "move-folder",
      order: ["/two", "/three", "/one"],
    });
    expect(dropIntent(items, "folder:/three", "folder:/one")).toEqual({
      kind: "move-folder",
      order: ["/three", "/one", "/two"],
    });
    expect(dropIntent(items, "folder:/one", "folder:/one")).toBeNull();
    expect(dropIntent(items, "folder:/one", "row:1")).toBeNull();
    const pinned = items.map((item) =>
      item.kind === "folder" && item.project === "/one" ? { ...item, pinned: true } : item,
    );
    expect(dropIntent(pinned, "folder:/three", "folder:/one")).toBeNull();
    expect(dropIntent(pinned, "folder:/one", "folder:/three")).toBeNull();
  });

  it("asks to move a row dropped on another project folder, and ignores its own folder", () => {
    const boring = { ...base, boring: true };
    const rows = [thread("a"), thread("o", { project: "/work/other", project_label: "other" })];
    const items = buildItems(partition(rows, boring), {
      ...boring,
      prefs: { ...DEFAULT_PREFS, boring: true },
      current: undefined,
    });
    expect(dropIntent(items, "a", "folder:/work/repo")).toBeNull();
    expect(dropIntent(items, "a", "folder:/work/other")).toEqual({ kind: "move", project: "/work/other" });
  });

  it("picks every row between where a settle drag starts and where it is", () => {
    const order = ["a", "b", "c", "d"];
    expect(settleRange(order, "b", "d")).toEqual(["b", "c", "d"]);
    expect(settleRange(order, "c", "a")).toEqual(["a", "b", "c"]);
    expect(settleRange(order, "c", "zz")).toEqual(["c"]);
  });

  it("moves focus with Up and Down over rows and headings and skips the spacer", () => {
    const rows = [thread("a"), thread("t", { section: "settled" })];
    const items = buildItems(partition(rows, base), { ...base, prefs: DEFAULT_PREFS, current: undefined });
    const index = (key: string) => items.findIndex((item) => item.key === key);
    expect(moveFocus(items, index("row:a"), 1)).toBe(index("shelf:settled"));
    expect(moveFocus(items, index("shelf:settled"), -1)).toBe(index("row:a"));
    expect(moveFocus(items, index("shelf:settled"), 1)).toBe(index("shelf:settled"));
  });

  it("hands focus to the same row where it is still listed, else to the row now in its place (BAR-44)", () => {
    const rows = [thread("a"), thread("b"), thread("c"), thread("t", { section: "settled" })];
    const before = buildItems(partition(rows, base), { ...base, prefs: DEFAULT_PREFS, current: undefined });
    const place = (items: typeof before, key: string) =>
      items.filter((item) => isFocusable(item)).findIndex((item) => item.key === key);
    // b is settled, and Settled is folded: the row now where b was takes focus.
    const settled = [
      thread("a"),
      thread("c"),
      thread("b", { section: "settled" }),
      thread("t", { section: "settled" }),
    ];
    const after = buildItems(partition(settled, base), { ...base, prefs: DEFAULT_PREFS, current: undefined });
    expect(after[focusAfterChange(after, "row:b", place(before, "row:b"))]?.key).toBe("row:c");
    // Still listed, it keeps focus wherever it went.
    const pinned = [thread("b", { section: "pinned" }), thread("a"), thread("c")];
    const top = buildItems(partition(pinned, base), { ...base, prefs: DEFAULT_PREFS, current: undefined });
    expect(top[focusAfterChange(top, "row:c", place(before, "row:c"))]?.key).toBe("row:c");
    // The last row leaving gives focus to the one before it, and an empty list to nothing.
    expect(after[focusAfterChange(after, "row:gone", 99)]?.key).toBe(after.filter(isFocusable).at(-1)?.key);
    expect(focusAfterChange([], "row:b", 1)).toBe(-1);
    // A nested row that leaves hands focus to the row it was listed under.
    const parent = thread("p");
    parent.children.push(thread("k"));
    const nested = buildItems(partition([parent, thread("a")], base), {
      ...base,
      prefs: DEFAULT_PREFS,
      current: undefined,
    });
    const child = nested.findIndex((item) => item.key === "row:k");
    expect(parentKey(nested, child)).toBe("row:p");
    expect(
      parentKey(
        nested,
        nested.findIndex((item) => item.key === "row:a"),
      ),
    ).toBeUndefined();
    const moved = buildItems(partition([thread("p"), thread("a"), thread("k", { section: "settled" })], base), {
      ...base,
      prefs: DEFAULT_PREFS,
      current: undefined,
    });
    expect(moved[focusAfterChange(moved, "row:k", place(nested, "row:k"), "row:p")]?.key).toBe("row:p");
  });

  it("BAR-34: only whole days from 1 to 90 override the default seven days", () => {
    for (const value of [1, 90, 14])
      expect(normalizePrefs({ sidebarAutoSettleAfterDays: value }).autoSettleAfterDays).toBe(value);
    for (const value of [0, 91, 1.5])
      expect(normalizePrefs({ sidebarAutoSettleAfterDays: value }).autoSettleAfterDays).toBe(7);
  });

  it("BAR-35: only the last closed PR settles a thread, even with inactivity disabled", () => {
    const merged = { kind: "pr", number: 1, state: "MERGED", error: "" };
    const other = { ...merged, number: 2, state: "closed" };
    expect(allPullRequestsClosed([1, 2], [merged, other])).toBe(true);
    for (const links of [
      [merged],
      [merged, { ...other, state: "OPEN" }],
      [merged, { ...other, error: "offline" }],
      [merged, { ...other, kind: "issue" }],
    ]) {
      expect(allPullRequestsClosed([1, 2], links)).toBe(false);
    }
    const rows = [
      thread(
        "linked",
        {},
        {
          updated: 1,
          links: [
            ["pr", 1],
            ["pr", 2],
          ],
        },
      ),
    ];
    const keep = { ...DEFAULT_PREFS, autoSettleKeepPullRequests: true };
    expect(autoSettleCandidates(rows, keep, NOW)).toEqual([]);
    expect(autoSettleCandidates(rows, { ...keep, autoSettleAfterDays: null }, NOW, 0, ["linked"])).toEqual(["linked"]);
    expect(autoSettleCandidates(rows, { ...keep, autoSettleOnMerge: false }, NOW, 0, ["linked"])).toEqual([]);
  });

  it("collects the idle threads auto-settle would settle, and none it must leave", () => {
    const old = NOW - 8 * 86_400_000;
    const rows = [
      thread("idle", {}, { updated: old }),
      thread("recent", {}, { updated: NOW - 86_400_000 }),
      thread("pinned", { section: "pinned" }, { updated: old }),
      thread("asks", { status: "needs_you" }, { updated: old }),
      thread("watch", { status: "waiting" }, { updated: old }),
      thread("running", { status: "working" }, { updated: old }),
      thread("starting", { status: "starting" }, { updated: old }),
      thread("never", {}, { updated: old, sidebar: { autoSettle: "never" } }),
    ];
    expect(autoSettleCandidates(rows, DEFAULT_PREFS, NOW)).toEqual(["idle"]);
    expect(autoSettleCandidates(rows, { ...DEFAULT_PREFS, autoSettleAfterDays: null }, NOW)).toEqual([]);
  });

  it("counts a thread idle since before the device first ran auto-settle from that first run (ADE)", () => {
    const day = 86_400_000;
    const rows = [thread("ancient", {}, { updated: 1 }), thread("recent", {}, { updated: NOW - 9 * day })];
    // Auto-settle first ran on this device 2 days ago: nothing has been idle 7 days since.
    expect(autoSettleCandidates(rows, DEFAULT_PREFS, NOW, NOW - 2 * day)).toEqual([]);
    // 8 days after that first run both have been idle long enough.
    expect(autoSettleCandidates(rows, DEFAULT_PREFS, NOW + 6 * day, NOW - 2 * day)).toEqual(["ancient", "recent"]);
    // Without a first run, as T3 does.
    expect(autoSettleCandidates(rows, DEFAULT_PREFS, NOW)).toEqual(["ancient", "recent"]);
  });

  it("words the undo notice as T3 does", () => {
    expect(undoSummary("Settled", 1)).toBe("Settled,");
    expect(undoSummary("Archived", 3)).toBe("Archived 3,");
    expect(undoSummary("Unarchived", 1)).toBe("Unarchived,");
  });

  it("asks for the project unless Shift reuses it or there is no choice (WIN-27, BAR-14)", () => {
    expect(newThreadIntent("a", 0)).toBe("here");
    expect(newThreadIntent("a", 1)).toBe("here");
    expect(newThreadIntent("a", 2)).toBe("choose");
    expect(newThreadIntent("a", 2, true)).toBe("here");
    expect(newThreadIntent(undefined, 1)).toBe("choose");
    expect(newThreadIntent(undefined, 2)).toBe("choose");
    expect(newThreadIntent(undefined, 0)).toBe("here");
  });

  it("makes a project's monogram from its name", () => {
    expect(projectMonogram("colours-demo")).toBe("CD");
    expect(projectMonogram("agent")).toBe("AT");
    expect(projectMonogram("t3code")).toBe("T3");
    expect(projectMonogram("東京")).toBe("東");
    expect(projectMonogram("")).toBe("PR");
  });

  it("colours a project's monogram from its name, as T3 Code's projectIdentity hashes it", () => {
    expect(projectColor("colours-demo")).toBe("blue");
    expect(projectColor("Colours-Demo ")).toBe("blue");
    expect(projectColor("repo")).toBe("indigo");
    expect(projectColor("agent")).toBe("rose");
    // A name with nothing in it hashes as "project".
    expect(projectColor("")).toBe(projectColor("project"));
  });
});

describe("Group by project (ADE)", () => {
  const groups: SidebarGroup[] = [
    {
      title: "Drafts",
      kind: { kind: "drafts" },
      rows: [row("d", { title: "New session", project: "/work/site", project_label: "site" })],
    },
    {
      title: "/work/repo",
      kind: { kind: "project", label: "repo", monogram: "R", pinned: true, hidden: false },
      rows: [
        row("a", { section: "pinned" }),
        row("b", { section: "settled" }),
        row("c", { children: 1 }),
        row("c1", { nested: true }),
        row("s", { section: "snoozed" }),
      ],
    },
    {
      title: "/work/site",
      kind: { kind: "project", label: "site", monogram: "S", pinned: false, hidden: false },
      rows: [],
    },
    {
      title: "/work/old",
      kind: { kind: "project", label: "old", monogram: "O", pinned: false, hidden: true },
      rows: [row("h", { project: "/work/old", project_label: "old" })],
    },
    { title: "Archived", kind: { kind: "archived" }, rows: [row("z", { archived: true })] },
  ];
  const infos = ["d", "a", "b", "c", "c1", "s", "h", "z"].map((id) =>
    info(id, id === "s" ? { sidebar: { snoozedUntil: INDEFINITE_SNOOZE_UNTIL } } : {}),
  );
  const keys = (items: Item[]) => items.map((item) => item.key);

  it("leaves out a discarded draft while its undo lasts", () => {
    const discarded = info("d", { sidebar: { discardedAt: new Date(NOW - 1000).toISOString() } });
    const list = (views: SessionView[]) =>
      keys(buildProjectItems(groups, views, { prefs: DEFAULT_PREFS, current: undefined, now: NOW }));
    expect(list(infos)).toContain("row:d");
    expect(list([discarded, ...infos.slice(1)])).not.toContain("row:d");
  });

  it("leaves a bot's sessions out of No project alone, and keeps a pinned one and what is no bot's own", () => {
    const loose: SidebarGroup = {
      title: "/home/me/.agents/app/scratch",
      kind: { kind: "project", label: "No project", monogram: null, pinned: false, hidden: false },
      rows: [
        row("mine"),
        row("kept", { section: "pinned" }),
        row("bots", { children: 2 }),
        row("bots-1", { nested: true }),
        row("started", { nested: true }),
        row("last", { children: 1 }),
        row("under", { nested: true }),
      ],
    };
    const ofBots = new Set(["a", "kept", "bots", "bots-1"]);
    const [repo, left] = withoutBotSessions([groups[1]!, loose], ofBots);
    expect(repo, "a project lists its bots' sessions").toBe(groups[1]);
    expect(ids(left!.rows)).toEqual(["mine", "kept", "started", "last", "under"]);
    expect(ids(threadRows([left!], [])), "what a bot's session started is not put under the row before it").toEqual([
      "mine",
      "kept",
      "started",
      "last",
    ]);
    expect(withoutBotSessions([{ ...loose, rows: [row("bots")] }], ofBots), "no folder without a row").toEqual([]);
  });

  it("lists core's folders in core's order with every row of every section, drafts first and the archive last", () => {
    const items = buildProjectItems(groups, infos, { prefs: DEFAULT_PREFS, current: undefined, now: NOW });
    expect(keys(items)).toEqual([
      "row:d",
      "divider:drafts",
      "folder:/work/repo",
      "row:a",
      "row:b",
      "row:c",
      "row:c1",
      "row:s",
      "folder:/work/site",
      "folder:/work/old",
      "row:h",
      "spacer",
      "shelf:archived",
      "row:z",
    ]);
    const folder = items.find((item) => item.key === "folder:/work/repo");
    expect(folder).toMatchObject({
      kind: "folder",
      label: "repo",
      pinned: true,
      hidden: false,
      count: 5,
      collapsed: false,
    });
    expect(items.find((item) => item.key === "folder:/work/old")).toMatchObject({ hidden: true, count: 1 });
    const section = (id: string) => items.find((item) => item.key === `row:${id}`);
    expect(section("a")).toMatchObject({ section: "pinned", folder: "/work/repo", depth: 0 });
    expect(section("b")).toMatchObject({ section: "settled" });
    expect(section("c1")).toMatchObject({ depth: 1 });
    expect(section("s")).toMatchObject({ section: "snoozed" });
    expect(section("z")).toMatchObject({ section: "archived" });
    expect(section("d")).toMatchObject({ section: "drafts" });
  });

  it("folds a folder to its open thread and keeps its count", () => {
    const prefs = { ...DEFAULT_PREFS, collapsedFolders: ["/work/repo"] };
    const items = buildProjectItems(groups, infos, { prefs, current: "b", now: NOW });
    expect(keys(items).slice(2, 5)).toEqual(["folder:/work/repo", "row:b", "folder:/work/site"]);
    expect(items[2]).toMatchObject({ collapsed: true, count: 5, urgency: null });
  });

  it("a project's bots stand before its sessions, a folded one hides them, and one with bots alone has its folder", () => {
    const bots = new Map([
      ["/work/repo", [{ id: "docs" }, { id: "tests" }]],
      ["/work/beacon", [{ id: "lone" }]],
    ]);
    const listed = (prefs: Partial<typeof DEFAULT_PREFS>) =>
      keys(
        buildProjectItems([groups[1]!], infos, {
          prefs: { ...DEFAULT_PREFS, ...prefs },
          current: undefined,
          now: NOW,
          bots,
        }),
      );
    const open = listed({});
    expect(open.slice(0, 4)).toEqual(["folder:/work/repo", "bot:docs", "bot:tests", "row:a"]);
    expect(open.slice(-2)).toEqual(["folder:/work/beacon", "bot:lone"]);
    expect(listed({ collapsedFolders: ["/work/repo", "/work/beacon"] })).toEqual([
      "folder:/work/repo",
      "folder:/work/beacon",
    ]);
    const folder = buildProjectItems([], infos, { prefs: DEFAULT_PREFS, current: undefined, now: NOW, bots })[0];
    expect(folder, "the count holds the bots too").toMatchObject({ project: "/work/repo", count: 2 });
    expect(listed({ projectScope: ["/work/repo"] }), "a list of one project shows no other's bots").not.toContain(
      "folder:/work/beacon",
    );
  });

  it("a drop on a row of another folder asks to move the thread there", () => {
    const items = buildProjectItems(
      [
        groups[1]!,
        {
          title: "/work/site",
          kind: { kind: "project", label: "site", monogram: "S", pinned: false, hidden: false },
          rows: [row("x", { project: "/work/site", project_label: "site" })],
        },
      ],
      [...infos, info("x")],
      { prefs: DEFAULT_PREFS, current: undefined, now: NOW },
    );
    expect(dropIntent(items, "a", "x")).toEqual({ kind: "move", project: "/work/site" });
    expect(dropIntent(items, "a", "folder:/work/site")).toEqual({ kind: "move", project: "/work/site" });
    expect(dropIntent(items, "c", "a")).toEqual({ kind: "reorder", target: "a", section: "pinned" });
  });
});

it("BAR-11 groups matching checkouts without redirecting thread actions to the representative", () => {
  const groups: SidebarGroup[] = ["a", "b", "c", "d"].map((id) => ({
    title: "/" + id,
    kind: { kind: "project", label: id, monogram: null, pinned: false, hidden: false },
    rows: [row(id, { project: "/" + id })],
  }));
  const infos = [info("a", { host: "studio" }), info("b"), info("c"), info("d")];
  const key = "example.org/team/project";
  const hints = new Map([
    ["a", { key, relative: "src" }],
    ["b", { key, relative: "src" }],
    ["c", { key, relative: "web" }],
  ]);
  const prefs: SidebarPrefs = {
    ...DEFAULT_PREFS,
    grouping: "separate",
    groupingOverrides: { [key]: "repository_path" },
  };
  const aliases = repositoryFolders(groups, infos, hints, prefs);
  expect([...aliases]).toEqual([["a", "/b"]]);
  const items = buildProjectItems(groups, infos, { prefs, aliases, current: "a", now: NOW });
  expect(items.filter((item) => item.kind === "folder").map((item) => item.project)).toEqual(["/b", "/c", "/d"]);
  expect(items.find((item) => item.kind === "row" && item.row.id === "a")).toMatchObject({
    folder: "/b",
    row: { project: "/a" },
  });
  expect(repositoryFolders(groups, infos, hints, { ...prefs, groupingOverrides: {} }).size).toBe(0);
  expect(repositoryFolders(groups, infos, hints, DEFAULT_PREFS).size).toBe(2);
  expect(
    repositoryFolders(groups, infos, hints, { ...DEFAULT_PREFS, groupingOverrides: { [key]: "separate" } }).size,
  ).toBe(0);
});

describe("spaces", () => {
  const spaces = [
    { name: "Work", projects: ["/a", "/b"] },
    { name: "Home", projects: ["/c"] },
  ];
  it("keeps valid spaces and drops ones without a name or projects", () => {
    const projectSpaces = [spaces[0], { name: " ", projects: ["/x"] }, { name: "Empty", projects: [] }, null, 4];
    expect(normalizePrefs({ projectSpaces }).spaces).toEqual([spaces[0]]);
    expect(prefsPatch("spaces", spaces).key).toBe("projectSpaces");
  });
  it("finds the space the scope is, in any order, and none for a part of it", () => {
    expect(activeSpace(spaces, ["/b", "/a"])?.name).toBe("Work");
    expect(activeSpace(spaces, ["/a"])).toBeUndefined();
    expect(activeSpace(spaces, [])).toBeUndefined();
  });
  it("saves a new space last and replaces one of the same name in place", () => {
    expect(saveSpace(spaces, " Lab ", ["/d"]).map((space) => space.name)).toEqual(["Work", "Home", "Lab"]);
    expect(saveSpace(spaces, "work", ["/d"])).toEqual([{ name: "work", projects: ["/d"] }, spaces[1]]);
    expect(saveSpace(spaces, "  ", ["/d"])).toBe(spaces);
  });
});

describe("bots in the menus", () => {
  it("a project makes a bot of its own only while bots are on", () => {
    const project = { pinned: false, hidden: false, hasSettings: true };
    expect(projectMenu(project).some((item) => item.id === "new-bot")).toBe(false);
    expect(projectMenu({ ...project, bots: true })[2]).toEqual({ id: "new-bot", label: "New bot…" });
  });
});
