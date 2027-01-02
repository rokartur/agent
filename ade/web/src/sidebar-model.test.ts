// Expectations for the sidebar's model, taken from T3 Code 0.1.18 (6517): `threadList.ts` (sections, shelves, paging),
// `threadSettled.ts` (snooze presets and early wake), `threadActionMenu.logic.ts` (row, draft and group menus),
// `projectMonogram.ts`, `contracts/settings.ts` (defaults) and `docs/user/thread-sidebar.md`.
import { describe, expect, it } from "vitest";
import type { Row, SidebarGroup } from "./ipc";
import {
  autoSettleCandidates,
  buildProjectItems,
  normalizePrefs,
  prefsPatch,
  pullsToCheck,
  sectionOf,
  snoozeWakeLabel,
  type SessionView,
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

describe("device preferences", () => {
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
});

describe("sections", () => {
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

  it("keeps a settled thread open while the work its new turn left behind runs", () => {
    const sidebar = { settledAt: new Date(NOW - 1_000).toISOString() };
    const waits = { section: "settled", status: "waiting" } as const;
    expect(sectionOf(thread("a", waits, { updated: NOW, sidebar }), NOW, true)).toBe("working");
    expect(sectionOf(thread("b", waits, { updated: NOW - 2_000, sidebar }), NOW, true)).toBe("settled");
  });
});

describe("group by project", () => {
  it("lists a settled thread in the Settled shelf, not in its project's folder", () => {
    const groups: SidebarGroup[] = [
      {
        title: "/work/repo",
        kind: { kind: "project", label: "repo", monogram: "R", pinned: false, hidden: false },
        rows: [row("open"), row("older", { section: "settled" }), row("newer", { section: "settled" })],
      },
      { title: "Archived", kind: { kind: "archived" }, rows: [row("gone", { section: "settled", archived: true })] },
    ];
    const infos = [
      info("open"),
      info("older", { sidebar: { settledAt: new Date(NOW - 2_000).toISOString() } }),
      info("newer", { sidebar: { settledAt: new Date(NOW - 1_000).toISOString() } }),
      info("gone"),
    ];
    const keys = (settled: boolean, current?: string) =>
      buildProjectItems(groups, infos, {
        prefs: { ...normalizePrefs({}), shelves: { working: true, snoozed: false, settled } },
        current,
        now: NOW,
      }).map((item) => item.key);
    const folder = ["folder:/work/repo", "row:open", "spacer", "shelf:settled"];
    expect(keys(false)).toEqual([...folder, "shelf:archived", "row:gone"]);
    expect(keys(false, "older")).toEqual([...folder, "row:older", "shelf:archived", "row:gone"]);
    expect(keys(true)).toEqual([...folder, "row:newer", "row:older", "shelf:archived", "row:gone"]);
  });
});

describe("automatic settlement", () => {
  const links: SessionView["links"] = [
    ["pr", 7],
    ["issue", 4],
    ["pr", 8],
  ];

  it("checks only idle, local, eligible threads and keys the read by the checkout, turn and exact PRs", () => {
    const rows = [
      thread("ok", { version: "first", cwd: "/trees/one" }, { links }),
      thread("current", {}, { links }),
      thread("remote", {}, { links, host: "elsewhere" }),
      thread("opted-out", {}, { links, sidebar: { autoSettle: "never" } }),
      thread("archived", { archived: true }, { links }),
      thread("pinned", { section: "pinned" }, { links }),
      thread("issue", {}, { links: [["issue", 7]] }),
      { ...thread("draft", {}, { links }), draft: true },
      ...(["waiting", "working", "needs_you", "starting"] as const).map((status) =>
        thread(status, { status }, { links }),
      ),
    ];
    expect(pullsToCheck(rows, "current")).toEqual([
      { id: "ok", project: "/work/repo", cwd: "/trees/one", version: "first", numbers: [7, 8] },
    ]);
  });

  it("rechecks the row after a read and keeps the separate inactivity rule", () => {
    const prefs = normalizePrefs({});
    const choices = [
      thread("ready", {}, { links }),
      thread("busy", { status: "working" }, { links }),
      thread("unlinked"),
      thread("unreadable", {}, { links }),
      thread("old", {}, { updated: NOW - 10 * 86_400_000 }),
    ];
    expect(autoSettleCandidates(choices, prefs, NOW, 0, ["ready", "busy", "unlinked"])).toEqual(["ready", "old"]);
  });
});

it("writes a snooze's end in the language and clock chosen in the app", () => {
  const polish = { formattingLocale: "pl", time: () => "09:00" };
  const now = new Date(2026, 0, 7, 12).getTime();
  expect(snoozeWakeLabel(new Date(2026, 0, 8, 9).toISOString(), now, polish)).toBe("Until czw. 09:00");
});
