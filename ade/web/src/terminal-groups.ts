import type { Tab } from "./ipc";
import {
  addTerminal,
  addTerminalGroup,
  groupOf,
  groups,
  insertAdjacent,
  shownTerminals,
  terminalGroups,
  type Group,
  type Node,
  type Workspace,
} from "./layout";

export type TerminalTab = Extract<Tab, { kind: "terminal" }>;
export type TerminalRow = { tab: TerminalTab; group: Group; index: number };
/** Terminals shown side by side ("row") or stacked ("column"); one without an axis has the drawer for itself. */
export type TerminalSet = { axis?: "row" | "column"; rows: TerminalRow[] };
export type Owns = (tab: Tab) => boolean;

/** T3 Code's limit for one drawer. */
export const MOST_PANES = 4;

/** Whether `node` holds terminals alone, so the drawer lists them instead of a strip of tabs. */
export const onlyTerminals = (node: Node) =>
  groups(node).every((group) => group.tabs.every((tab) => tab.kind === "terminal"));

export function showsOwn(group: Group, owns: Owns) {
  const tab = group.tabs[group.active];
  return !!tab && owns(tab);
}

/** The panes of the thread in front that are on screen. */
export const panesShown = (node: Node, owns: Owns) =>
  groups(shownTerminals(node)).filter((group) => showsOwn(group, owns));

export const panesFull = (node: Node, owns: Owns) => panesShown(node, owns).length >= MOST_PANES;

/** A new terminal has the drawer for itself beside panes that share it. Else it goes behind `beside`, or to the drawer. */
export function openTerminal(workspace: Workspace, terminal: string, owns: Owns, beside?: string): Workspace {
  const drawer = workspace.bottom?.node;
  const inDrawer = beside === undefined || groupOf(workspace, beside)?.region === "bottom";
  if (inDrawer && drawer && onlyTerminals(drawer) && panesShown(drawer, owns).length > 1)
    return addTerminalGroup(workspace, terminal);
  return beside === undefined
    ? addTerminal(workspace, terminal)
    : insertAdjacent(workspace, beside, { kind: "terminal", terminal });
}

/** The terminals of the thread in front, as the drawer lists them: panes that share it as one set, each other alone. */
export const terminalSets = (node: Node, owns: Owns) => terminalGroups(node).flatMap((group) => setsIn(group, owns));

function setsIn(node: Node, owns: Owns): TerminalSet[] {
  const split = groups(node).filter((group) => showsOwn(group, owns)).length > 1;
  const front: TerminalSet = { axis: split && node.kind === "split" ? node.axis : undefined, rows: [] };
  const sets: TerminalSet[] = [];
  for (const group of groups(node))
    group.tabs.forEach((tab, index) => {
      if (tab.kind !== "terminal" || !owns(tab)) return;
      const row = { tab, group, index };
      if (index !== group.active) return void sets.push({ rows: [row] });
      if (!front.rows.length) sets.push(front);
      front.rows.push(row);
    });
  return sets;
}
