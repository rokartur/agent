import { expect, test } from "vitest";
import { firstActions, NEW_IN, recentSessions, sessionItem, type Entry } from "./palette-model";

const entry = (id: string, more: Partial<Entry> = {}): Entry => ({ id, label: id, group: "Global commands", ...more });

test("an untyped palette offers its first actions in their order, without what cannot be done now", () => {
  const all = [
    entry("ade::OpenSettings"),
    entry("ade::QuickOpen", { reason: "Open a project first." }),
    entry("ade::Tools"),
    entry(NEW_IN),
    entry("ade::NewSession"),
  ];
  const first = firstActions(all, "New session in ade");
  expect(first.map((entry) => [entry.id, entry.label, entry.group])).toEqual([
    ["ade::NewSession", "New session in ade", "Actions"],
    [NEW_IN, NEW_IN, "Actions"],
    ["ade::OpenSettings", "ade::OpenSettings", "Actions"],
  ]);
});

test("the recent threads leave out drafts, private sessions and side conversations", () => {
  const session = { pristine: false, private: false, side_parent: undefined as string | undefined };
  const kept = Array.from({ length: 13 }, (_, id) => ({ ...session, id }));
  const recent = recentSessions([
    { ...session, id: 100, pristine: true },
    { ...session, id: 101, private: true },
    { ...session, id: 102, side_parent: "1" },
    ...kept,
  ]);
  expect(recent.map((session) => session.id)).toEqual(kept.slice(0, 12).map((session) => session.id));
});

test("a session found by its text shows the line under its name", () => {
  const session = {
    id: "1",
    title: "Inventory",
    folder: "store",
    branch: "main",
    project: "/p",
    remote_host: undefined,
  };
  const found = sessionItem(session, "peach", "Store", "a ripe peach");
  expect(found).toMatchObject({ group: "Threads", under: true, description: "Store · main · a ripe peach" });
});
