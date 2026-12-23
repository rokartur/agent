// The window's panes as the page edits them: the saved layout's tree with an id on each group and split, so a drag or
// a resize names its target across edits. Each edit returns a new workspace and leaves its input as it was.
import type { Layout, Node as SavedNode, Tab } from "./ipc";

export type Group = { kind: "group"; id: string; tabs: Tab[]; active: number };
export type Split = { kind: "split"; id: string; axis: "row" | "column"; sizes: number[]; children: Node[] };
export type Node = Group | Split;
export type Dock = { node: Node; size: number; open: boolean };
export type Region = "center" | "left" | "right" | "bottom";
export type Workspace = { center: Node; left: Dock | null; right: Dock | null; bottom: Dock | null };
/** Where a dragged tab lands in a group: among its tabs, or in a new group on one side of it. */
export type Zone = "center" | "left" | "right" | "top" | "bottom";

export const DOCKS = ["left", "right", "bottom"] as const;
/** A new split's share for each side: integers, as the saved layout keeps them, that halve a few times evenly. */
const SHARE = 1024;

let lastId = 0;
const nextId = () => `n${++lastId}`;

/** A tab's identity in the window: one chat, diff, files and overview; a terminal or a lane per id. */
export function tabKey(tab: Tab) {
  if (tab.kind === "file") return "file:" + tab.id;
  if (tab.kind === "browser" && tab.instance) return "browser:" + tab.instance;
  if (tab.kind === "terminal") return `terminal:${tab.terminal}`;
  if ("session" in tab) return `${tab.kind}:${tab.session}`;
  return tab.kind;
}

/** What starts the instance of a tab an agent opened: the rest is the id of its native view. */
const AGENT = "agent-";
export const agentTab = (id: string, profile: string): Tab => ({ kind: "browser", instance: AGENT + id, profile });
/** The native view of a tab an agent opened; undefined for any other tab. */
export const agentTabId = (tab: Tab) =>
  tab.kind === "browser" && tab.instance?.startsWith(AGENT) ? tab.instance.slice(AGENT.length) : undefined;

/** The workspace with exactly `tabs` of agents: a new one waits in the right panel, which stays as it is. */
export function followAgents(workspace: Workspace, tabs: readonly Tab[]): Workspace {
  const kept = new Set(tabs.map(tabKey));
  let next = workspace;
  for (const tab of allTabs(workspace))
    if (agentTabId(tab) && !kept.has(tabKey(tab))) next = removeTab(next, tabKey(tab));
  for (const tab of tabs) {
    if (contains(next, tabKey(tab))) continue;
    if (!next.right) next = setDock(next, "right", {});
    const first = groups(next.right!.node)[0]!;
    next = edit(next, (group) => (group.id === first.id ? { ...group, tabs: [...group.tabs, tab] } : group));
  }
  return next;
}

/** Whether the tab `key` is the one its group shows, in an open dock or the center. */
export const inFront = (workspace: Workspace, key: string) =>
  shownGroups(workspace).some((group) => group.tabs[group.active] && tabKey(group.tabs[group.active]!) === key);

export function fromSaved(layout: Layout): Workspace {
  const node = (saved: SavedNode): Node =>
    saved.kind === "tabs"
      ? { kind: "group", id: nextId(), tabs: saved.tabs, active: saved.active }
      : { kind: "split", id: nextId(), axis: saved.axis, sizes: saved.sizes, children: saved.children.map(node) };
  const dock = (saved: Layout["right"]): Dock | null =>
    saved && { node: node(saved.node), size: saved.size, open: saved.open };
  return {
    center: node(layout.center),
    left: dock(layout.left),
    right: dock(layout.right),
    bottom: dock(layout.bottom),
  };
}

export function toSaved(shown: Workspace): Layout {
  // An agent's tab ends with the app.
  const workspace = followAgents(shown, []);
  const save = (node: Node): SavedNode =>
    node.kind === "group"
      ? { kind: "tabs", tabs: node.tabs, active: node.active }
      : { kind: "split", axis: node.axis, sizes: node.sizes, children: node.children.map(save) };
  const dock = (dock: Dock | null) => dock && { node: save(dock.node), size: dock.size, open: dock.open };
  return {
    center: save(workspace.center),
    left: dock(workspace.left),
    right: dock(workspace.right),
    bottom: dock(workspace.bottom),
  };
}

/** A resize may queue many edits. A pop-out or quit needs the last one confirmed,
 * including writes the debounce timer already handed to IPC. */
export function createLayoutWriter(save: (layout: Layout) => Promise<unknown>) {
  let latest: Workspace | undefined;
  let committed: Workspace | undefined;
  let pending = Promise.resolve();
  const drain = async () => {
    while (latest && latest !== committed) {
      const current = latest;
      await save(toSaved(current));
      committed = current;
    }
  };
  return {
    stage(workspace: Workspace) {
      latest = workspace;
    },
    flush() {
      pending = pending.then(drain, drain);
      return pending;
    },
  };
}

/** Every tab of the window, in the center and in each dock. */
export function allTabs(workspace: Workspace) {
  const roots = [workspace.center, workspace.left?.node, workspace.right?.node, workspace.bottom?.node];
  return roots.flatMap((root) => (root ? groups(root).flatMap((group) => group.tabs) : []));
}

/** The groups of `node`, left to right and top to bottom. */
export function groups(node: Node): Group[] {
  return node.kind === "group" ? [node] : node.children.flatMap(groups);
}

function roots(workspace: Workspace): { region: Region; node: Node }[] {
  const docks = DOCKS.flatMap((region) => (workspace[region] ? [{ region, node: workspace[region].node }] : []));
  return [{ region: "center" as const, node: workspace.center }, ...docks];
}

/** The group holding the tab `key`, and the region it is in. */
export function groupOf(workspace: Workspace, key: string) {
  for (const { region, node } of roots(workspace)) {
    const group = groups(node).find((group) => group.tabs.some((tab) => tabKey(tab) === key));
    if (group) return { region, group };
  }
  return null;
}

export function contains(workspace: Workspace, key: string) {
  return groupOf(workspace, key) !== null;
}

/** Shows the tab at `index` of group `id`. */
export function activate(workspace: Workspace, id: string, index: number): Workspace {
  return edit(workspace, (group) => (group.id === id ? { ...group, active: index } : group));
}

/** The workspace without the tab `key`; a group it empties goes, except the one group a dock always has. */
export function removeTab(workspace: Workspace, key: string): Workspace {
  const removed = edit(workspace, (group) => {
    const at = group.tabs.findIndex((tab) => tabKey(tab) === key);
    if (at < 0) return group;
    const tabs = group.tabs.filter((_, index) => index !== at);
    const active = Math.max(0, Math.min(at < group.active ? group.active - 1 : group.active, tabs.length - 1));
    return { ...group, tabs, active };
  });
  return prune(removed);
}

/** Moves the tab `key` into group `id`: among its tabs at `index` (the end by default), or beside it on `zone`'s side. */
export function moveTab(workspace: Workspace, key: string, id: string, zone: Zone, index?: number): Workspace {
  const from = groupOf(workspace, key);
  if (!from) return workspace;
  const tab = from.group.tabs.find((tab) => tabKey(tab) === key)!;
  // A tab alone in its group has no side of its own to move to.
  if (from.group.id === id && zone !== "center" && from.group.tabs.length === 1) return workspace;
  // Removing first keeps the target's id; a group the removal empties is the source, never the target.
  const reorder = from.group.id === id && zone === "center";
  let moved = reorder ? workspace : removeTab(workspace, key);
  if (zone === "center") {
    moved = edit(moved, (group) => {
      if (group.id !== id) return group;
      const tabs = group.tabs.filter((existing) => tabKey(existing) !== key);
      const at = Math.min(index ?? tabs.length, tabs.length);
      tabs.splice(at, 0, tab);
      return { ...group, tabs, active: at };
    });
    return prune(moved);
  }
  const fresh: Group = { kind: "group", id: nextId(), tabs: [tab], active: 0 };
  return prune(splitBeside(moved, id, zone, fresh));
}

/** A new group with the tab `key` on `side` of its own group; a tab alone in its group stays. */
export function splitTab(workspace: Workspace, key: string, side: "right" | "bottom"): Workspace {
  const from = groupOf(workspace, key);
  if (!from || from.group.tabs.length < 2) return workspace;
  return moveTab(workspace, key, from.group.id, side);
}

/** Shows a session in a lane: a group of its own right of the chat's, or its tab when a lane shows it already. */
export function openLane(workspace: Workspace, session: string): Workspace {
  const key = `lane:${session}`;
  const shown = groupOf(workspace, key);
  if (shown)
    return activate(
      workspace,
      shown.group.id,
      shown.group.tabs.findIndex((tab) => tabKey(tab) === key),
    );
  const chat = groupOf(workspace, "chat");
  const lane: Group = { kind: "group", id: nextId(), tabs: [{ kind: "lane", session }], active: 0 };
  if (!chat) {
    const center: Split = {
      kind: "split",
      id: nextId(),
      axis: "row",
      sizes: [SHARE, SHARE],
      children: [workspace.center, lane],
    };
    return { ...workspace, center };
  }
  return splitBeside(workspace, chat.group.id, "right", lane);
}

/** Cycle only the terminal tabs of the active group, even in a mixed right panel. */
export function stepTerminal(workspace: Workspace, group: Group, by: -1 | 1): Workspace {
  for (let distance = 1; distance < group.tabs.length; distance++) {
    const index = (group.active + distance * by + group.tabs.length) % group.tabs.length;
    if (group.tabs[index]?.kind === "terminal") return activate(workspace, group.id, index);
  }
  return workspace;
}

/** Session ids may contain hyphens. Only the last component is a shell timestamp or script UUID. */
export function terminalOwner(terminal: string) {
  return /^(.+)-[a-z0-9]+$/.exec(terminal)?.[1];
}

/** Follow a worktree only in panes already showing a terminal. Keep every other tab and its process alive. */
export function followTerminals(
  workspace: Workspace,
  owners: ReadonlySet<string>,
  recent: readonly string[],
  opening = false,
): Workspace {
  let next = workspace;
  for (const dock of opening ? [workspace.bottom] : [workspace.bottom, workspace.right]) {
    if (!dock || (!opening && !dock.open)) continue;
    for (const group of groups(dock.node)) {
      const current = group.tabs[group.active];
      const matches = (tab: Tab) => tab.kind === "terminal" && owners.has(terminalOwner(tab.terminal) ?? "");
      if ((!opening && current?.kind !== "terminal") || (current && matches(current))) continue;
      const candidates = group.tabs.filter(matches);
      const target =
        recent.map((key) => candidates.find((tab) => tabKey(tab) === key)).find(Boolean) ?? candidates.at(-1);
      if (target) next = activate(next, group.id, group.tabs.indexOf(target));
    }
  }
  return next;
}

/** Shows a new terminal in the drawer or the right panel, opening the chosen dock. */
export function addTerminal(workspace: Workspace, terminal: string, region: "bottom" | "right" = "bottom"): Workspace {
  const dock = workspace[region] ?? {
    node: { kind: "group", id: nextId(), tabs: [], active: 0 },
    size: region === "right" ? 540 : 280,
    open: true,
  };
  const first = groups(dock.node)[0]!;
  const placed = { ...workspace, [region]: { ...dock, open: true } };
  return edit(placed, (group) =>
    group.id === first.id
      ? { ...group, tabs: [...group.tabs, { kind: "terminal", terminal }], active: group.tabs.length }
      : group,
  );
}

/** While a tab is detached, remember what it came from. A closed application persists only the current workspace. */
export type Detached = { before: Workspace; after: Workspace };

/** Reuse the original split unless the user has since changed the layout. Never roll back later edits. */
export function restoreTab(workspace: Workspace, tab: Tab, origin?: Detached): Workspace {
  if (contains(workspace, tabKey(tab))) return workspace;
  if (origin && workspace === origin.after) return showTab(origin.before, tab);
  const from = origin && groupOf(origin.before, tabKey(tab));
  if (from) {
    const node = from.region === "center" ? workspace.center : workspace[from.region]?.node;
    if (node) {
      const available = groups(node);
      const target = available.find((group) => group.id === from.group.id) ?? available[0]!;
      const at = from.group.tabs.findIndex((previous) => tabKey(previous) === tabKey(tab));
      const front = from.region === "center" ? workspace : setDock(workspace, from.region, { open: true });
      return edit(front, (group) => {
        if (group.id !== target.id) return group;
        const tabs = group.tabs.slice();
        const active = Math.min(at, tabs.length);
        tabs.splice(active, 0, tab);
        return { ...group, tabs, active };
      });
    }
  }
  if (tab.kind === "terminal") return addTerminal(workspace, tab.terminal);
  if (tab.kind === "chat" || tab.kind === "lane") {
    const first = groups(workspace.center)[0]!;
    return edit(workspace, (group) =>
      group.id === first.id ? { ...group, tabs: [tab, ...group.tabs], active: 0 } : group,
    );
  }
  return appendToPanel(workspace, tab);
}

/** A side conversation shares the panel's tab strip. A split lane already open elsewhere stays put. */
export function showSessionPanel(workspace: Workspace, session: string) {
  const tab: Tab = { kind: "lane", session };
  return contains(workspace, tabKey(tab)) ? showTab(workspace, tab) : appendToPanel(workspace, tab);
}

function appendToPanel(workspace: Workspace, tab: Tab): Workspace {
  const right = workspace.right ?? {
    node: { kind: "group", id: nextId(), tabs: [], active: 0 },
    size: 540,
    open: true,
  };
  const first = groups(right.node)[0]!;
  const placed = { ...workspace, right: { ...right, open: true } };
  return edit(placed, (group) =>
    group.id === first.id ? { ...group, tabs: [...group.tabs, tab], active: group.tabs.length } : group,
  );
}

/** The groups on screen in F6's order: the left dock, the center, the bottom dock, the right dock. */
export function shownGroups(workspace: Workspace) {
  const docked = (dock: Dock | null) => (dock?.open ? groups(dock.node) : []);
  return [
    ...docked(workspace.left),
    ...groups(workspace.center),
    ...docked(workspace.bottom),
    ...docked(workspace.right),
  ];
}

/** Shows the tab `by` places from group `id`'s active one, wrapping around. */
export function stepTab(workspace: Workspace, id: string, by: number): Workspace {
  const group = roots(workspace)
    .flatMap((root) => groups(root.node))
    .find((group) => group.id === id);
  if (!group?.tabs.length) return workspace;
  return activate(workspace, id, (group.active + by + group.tabs.length) % group.tabs.length);
}

/** `recent` with the tabs shown in front in `workspace` moved to its head, newest first, and gone tabs dropped. */
export function touchRecent(recent: string[], workspace: Workspace) {
  const shown = shownGroups(workspace).flatMap((group) => {
    const tab = group.tabs[group.active];
    return tab ? [tabKey(tab)] : [];
  });
  const fresh = shown.filter((key) => !recent.includes(key));
  const kept = recent.filter((key) => contains(workspace, key));
  return [...fresh, ...kept];
}

/** Brings `tab` to the front, opening its dock; a tab not in the window comes in as `restoreTab` puts it. */
export function showTab(workspace: Workspace, tab: Tab): Workspace {
  const key = tabKey(tab);
  const shown = groupOf(workspace, key);
  if (!shown) return restoreTab(workspace, tab);
  const front = activate(
    workspace,
    shown.group.id,
    shown.group.tabs.findIndex((other) => tabKey(other) === key),
  );
  return shown.region === "center" ? front : setDock(front, shown.region, { open: true });
}

export function resize(workspace: Workspace, id: string, sizes: number[]): Workspace {
  const walk = (node: Node): Node =>
    node.kind === "group"
      ? node
      : { ...node, sizes: node.id === id ? sizes : node.sizes, children: node.children.map(walk) };
  return mapRoots(workspace, walk);
}

export function setDock(workspace: Workspace, region: (typeof DOCKS)[number], change: Partial<Dock>): Workspace {
  const dock = workspace[region] ?? {
    node: { kind: "group", id: nextId(), tabs: [], active: 0 },
    size: region === "right" ? 540 : 280,
    open: false,
  };
  return { ...workspace, [region]: { ...dock, ...change } };
}

/** Replaces group `id` with a split holding it and `fresh` on `zone`'s side; into its parent split when the axes match. */
function splitBeside(workspace: Workspace, id: string, zone: Exclude<Zone, "center">, fresh: Group): Workspace {
  const axis = zone === "left" || zone === "right" ? "row" : "column";
  const before = zone === "left" || zone === "top";
  const walk = (node: Node): Node => {
    if (node.kind === "group") {
      if (node.id !== id) return node;
      return {
        kind: "split",
        id: nextId(),
        axis,
        sizes: [SHARE, SHARE],
        children: before ? [fresh, node] : [node, fresh],
      };
    }
    const at = node.children.findIndex((child) => child.kind === "group" && child.id === id);
    if (at >= 0 && node.axis === axis) {
      const children = [...node.children];
      const sizes = [...node.sizes];
      const half = Math.round(sizes[at]! / 2);
      sizes.splice(at, 1, half, half);
      children.splice(before ? at : at + 1, 0, fresh);
      return { ...node, children, sizes };
    }
    return { ...node, children: node.children.map(walk) };
  };
  return mapRoots(workspace, walk);
}

/** Drops empty groups and collapses a split left with one child; a dock keeps one group, even empty. */
function prune(workspace: Workspace): Workspace {
  const walk = (node: Node): Node | null => {
    if (node.kind === "group") return node.tabs.length > 0 ? node : null;
    const kept = node.children.flatMap((child, index) => {
      const pruned = walk(child);
      return pruned ? [{ child: pruned, size: node.sizes[index] ?? SHARE }] : [];
    });
    if (kept.length === 0) return null;
    if (kept.length === 1) return kept[0]!.child;
    return { ...node, children: kept.map((entry) => entry.child), sizes: kept.map((entry) => entry.size) };
  };
  const empty = (): Group => ({ kind: "group", id: nextId(), tabs: [], active: 0 });
  const dock = (dock: Dock | null) => dock && { ...dock, node: walk(dock.node) ?? empty() };
  return {
    center: walk(workspace.center) ?? empty(),
    left: dock(workspace.left),
    right: dock(workspace.right),
    bottom: dock(workspace.bottom),
  };
}

/** Duplicate a browser next to the source even when it lives outside the right dock. */
export function insertAdjacent(workspace: Workspace, key: string, newTab: Tab): Workspace {
  if (contains(workspace, tabKey(newTab))) return workspace;
  return edit(workspace, (group) => {
    const index = group.tabs.findIndex((tab) => tabKey(tab) === key);
    if (index < 0) return group;
    const tabs = group.tabs.slice();
    tabs.splice(index + 1, 0, newTab);
    return { ...group, tabs, active: index + 1 };
  });
}

/** A change inside a tab keeps its identity, position, editor and focus. */
export function updateTab(workspace: Workspace, key: string, replace: (tab: Tab) => Tab): Workspace {
  return edit(workspace, (group) => {
    const index = group.tabs.findIndex((tab) => tabKey(tab) === key);
    if (index < 0) return group;
    const tabs = group.tabs.slice();
    tabs[index] = replace(tabs[index]!);
    return { ...group, tabs };
  });
}

function edit(workspace: Workspace, change: (group: Group) => Group): Workspace {
  const walk = (node: Node): Node =>
    node.kind === "group" ? change(node) : { ...node, children: node.children.map(walk) };
  return mapRoots(workspace, walk);
}

function mapRoots(workspace: Workspace, walk: (node: Node) => Node): Workspace {
  const dock = (dock: Dock | null) => dock && { ...dock, node: walk(dock.node) };
  return {
    center: walk(workspace.center),
    left: dock(workspace.left),
    right: dock(workspace.right),
    bottom: dock(workspace.bottom),
  };
}
