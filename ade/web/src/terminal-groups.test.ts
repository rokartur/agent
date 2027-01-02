import { expect, test } from "vitest";
import type { Tab } from "./ipc";
import {
  followTerminals,
  fromSaved,
  removeTab,
  showTab,
  splitTab,
  stepTerminal,
  terminalOwner,
  toSaved,
  type Group,
  type Node,
  type Workspace,
} from "./layout";
import { onlyTerminals, openTerminal, panesShown, terminalSets } from "./terminal-groups";

const pane = (id: string, active: number, ...terminals: string[]): Group => ({
  kind: "group",
  id,
  active,
  tabs: terminals.map((terminal) => ({ kind: "terminal", terminal })),
});
const split = (...children: Node[]): Node => ({ kind: "split", id: "s", axis: "row", sizes: [1, 1], children });
const mine = (tab: Tab) => tab.kind === "terminal" && terminalOwner(tab.terminal) === "a";
const listed = (node: Node) =>
  terminalSets(node, mine).map(({ axis, rows }) => [axis, ...rows.map((row) => row.tab.terminal)]);

test("panes on screen are one set and each terminal behind them is alone", () => {
  expect(listed(split(pane("x", 1, "a-1", "a-2"), pane("y", 0, "a-3")))).toEqual([
    [undefined, "a-1"],
    ["row", "a-2", "a-3"],
  ]);
});

test("terminals of another thread are left out, and a pane that shows one does not count as a split", () => {
  expect(listed(split(pane("x", 0, "a-1"), pane("y", 0, "b-1", "a-2")))).toEqual([
    [undefined, "a-1"],
    [undefined, "a-2"],
  ]);
});

test("a dock with any other tab keeps its strip", () => {
  expect(onlyTerminals(pane("x", 0, "a-1"))).toBe(true);
  expect(onlyTerminals({ kind: "group", id: "x", active: 0, tabs: [{ kind: "files" }] })).toBe(false);
});

const shell = (terminal: string): Tab => ({ kind: "terminal", terminal });
const beside = (workspace: Workspace, at: string, next: string) =>
  splitTab(
    openTerminal(workspace, next, () => false, `terminal:${at}`),
    `terminal:${next}`,
    "right",
  );
const onScreen = (workspace: Workspace, owns = mine) =>
  panesShown(workspace.bottom!.node, owns).flatMap((group) => {
    const tab = group.tabs[group.active]!;
    return tab.kind === "terminal" ? [tab.terminal] : [];
  });
const empty: Workspace = { center: pane("c", 0), left: null, right: null, bottom: null, panels: {} };
const pair = beside(openTerminal(empty, "a-1", mine), "a-1", "a-2");
const alone = openTerminal(pair, "a-3", mine, "terminal:a-1");

test("New Terminal beside a split is shown alone, and the split comes back whole", () => {
  expect(onScreen(pair)).toEqual(["a-1", "a-2"]);
  expect(onScreen(alone)).toEqual(["a-3"]);
  expect(listed(alone.bottom!.node)).toEqual([
    ["row", "a-1", "a-2"],
    [undefined, "a-3"],
  ]);
  expect(onScreen(showTab(alone, shell("a-2")))).toEqual(["a-1", "a-2"]);
  expect(onScreen(fromSaved(toSaved(alone)))).toEqual(["a-3"]);
});

test("a split of the terminal shown alone does not touch the panes put away", () => {
  const both = beside(alone, "a-3", "a-4");
  expect(onScreen(both)).toEqual(["a-3", "a-4"]);
  expect(onScreen(showTab(both, shell("a-1")))).toEqual(["a-1", "a-2"]);
});

test("the last terminal of a group gives way to the group beside it", () => {
  expect(onScreen(removeTab(alone, "terminal:a-3"))).toEqual(["a-1", "a-2"]);
});

test("the next terminal is looked for in every group of the drawer", () => {
  const [group] = panesShown(alone.bottom!.node, mine);
  expect(stepTerminal(alone, group!, 1, mine)).toEqual(shell("a-1"));
  expect(stepTerminal(alone, group!, -1, mine)).toEqual(shell("a-2"));
});

test("a thread that comes to the front finds a group of its own on screen", () => {
  const other = openTerminal(showTab(alone, shell("a-1")), "b-1", () => true);
  expect(onScreen(other)).toEqual([]);
  expect(onScreen(followTerminals(other, new Set(["a"]), ["terminal:a-3"]))).toEqual(["a-3"]);
});
