// The window's panes as the page edits them: the saved layout's tree with an id on each group and split, so a drag or
// a resize names its target across edits. Each edit returns a new workspace and leaves its input as it was.
import type { Layout, Node as SavedNode, Tab } from "./ipc";

export type Group = { kind: "group"; id: string; tabs: Tab[]; active: number };
export type Split = { kind: "split"; id: string; axis: "row" | "column"; sizes: number[]; children: Node[] };
export type Node = Group | Split;
export type Dock = { node: Node; size: number; open: boolean };
export type Region = "center" | "left" | "right" | "bottom";
/** The right panel of a thread that is not in front. `live` once it was, so its pages and editors have a state to keep. */
export type Panel = { dock: Dock | null; maximized: boolean; live: boolean };
export type Workspace = {
  center: Node;
  left: Dock | null;
  /** The panel of `thread`; that of a window without a thread goes to the first one that comes. */
  right: Dock | null;
  bottom: Dock | null;
  thread?: string;
  maximized?: boolean;
  /** The right panels of the threads that are not in front, by their session. */
  panels: Record<string, Panel>;
};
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
/** The tab links open in; every thread has one of its own. */
const MAIN = "main-";
export const isMainBrowser = (tab: Tab) => tab.kind === "browser" && !!tab.instance?.startsWith(MAIN);
export const mainBrowser = (workspace: Workspace): Tab =>
  allTabs(workspace).find(isMainBrowser) ?? { kind: "browser", instance: MAIN + crypto.randomUUID() };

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

/** Before each thread had a page for its links, the one of the window had no name. */
const named = (tab: Tab): Tab =>
  tab.kind === "browser" && !tab.instance ? { ...tab, instance: MAIN + crypto.randomUUID() } : tab;

export function fromSaved(layout: Layout): Workspace {
  const node = (saved: SavedNode): Node =>
    saved.kind === "tabs"
      ? { kind: "group", id: nextId(), tabs: saved.tabs.map(named), active: saved.active }
      : {
          kind: "split",
          id: nextId(),
          axis: saved.axis,
          // The terminals of the group on screen may not have survived the restart.
          sizes: saved.sizes.some(Boolean) ? saved.sizes : only(saved.sizes, 0),
          children: saved.children.map(node),
        };
  const dock = (saved: Layout["right"]): Dock | null =>
    saved && { node: node(saved.node), size: saved.size, open: saved.open };
  const panels: Workspace["panels"] = {};
  for (const [thread, saved] of Object.entries(layout.panels ?? {}))
    panels[thread] = { dock: dock(saved), maximized: false, live: false };
  return {
    center: node(layout.center),
    left: dock(layout.left),
    // A layout without panels of threads has one, which goes to the thread in front.
    right: layout.panels && Object.keys(layout.panels).length ? null : dock(layout.right),
    bottom: dock(layout.bottom),
    panels,
  };
}

/** The panes with another right panel. A tab that is elsewhere in the window already stays there. */
function withRight(workspace: Workspace, right: Dock | null): Workspace {
  const rest = { ...workspace, right: null };
  const twice = right ? groups(right.node).flatMap((group) => group.tabs.map(tabKey)) : [];
  let only: Workspace = { center: empty(), left: null, right, bottom: null, panels: {} };
  for (const key of twice) if (contains(rest, key)) only = removeTab(only, key);
  return { ...rest, right: only.right };
}

/** Puts the panel of the thread that was in front away and brings that of `thread`. */
export function frontPanel(workspace: Workspace, thread: string | undefined): Workspace {
  if (workspace.thread === thread) return workspace;
  const next = thread === undefined ? undefined : workspace.panels[thread];
  if (workspace.thread === undefined && !next) return { ...workspace, thread };
  const panels = { ...workspace.panels };
  if (thread !== undefined) delete panels[thread];
  if (workspace.thread !== undefined)
    panels[workspace.thread] = { dock: workspace.right, maximized: !!workspace.maximized, live: true };
  return { ...withRight(workspace, next?.dock ?? null), thread, maximized: next?.maximized, panels };
}

/** `tab` in front of the panel of `thread`. The thread the user looks at stays. */
export function showTabOf(workspace: Workspace, thread: string | undefined, tab: Tab): Workspace {
  if (thread === undefined || thread === workspace.thread) return showTab(workspace, tab);
  if (workspace.thread !== undefined) return frontPanel(showTab(frontPanel(workspace, thread), tab), workspace.thread);
  // The panel on screen is of no thread: `frontPanel` would hand it to this one, or drop it.
  const { right, maximized } = workspace;
  const bare = frontPanel({ ...workspace, right: null, maximized: undefined }, thread);
  return { ...frontPanel(showTab(bare, tab), undefined), right, maximized };
}

/** The tabs of threads that are not in front whose view holds what a new one would not have: a page, a screen, a place. */
export function awayTabs(workspace: Workspace) {
  const seen = new Set(allTabs(workspace).map(tabKey));
  const first = (tab: Tab) => !seen.has(tabKey(tab)) && !!seen.add(tabKey(tab));
  return Object.entries(workspace.panels).flatMap(([thread, { dock, live }]) =>
    !live || !dock
      ? []
      : groups(dock.node)
          .flatMap((group) => group.tabs)
          .filter((tab) => ["terminal", "browser", "file", "lane"].includes(tab.kind))
          .filter((tab) => !agentTabId(tab) && first(tab))
          .map((tab) => ({ thread, tab })),
  );
}

/** The shells of the window, those in the panels of other threads included. */
export function terminals(workspace: Workspace) {
  const away = Object.values(workspace.panels).flatMap(({ dock }) => (dock ? groups(dock.node) : []));
  return [...allTabs(workspace), ...away.flatMap((group) => group.tabs)].flatMap((tab) =>
    tab.kind === "terminal" ? [tab.terminal] : [],
  );
}

/** Takes a tab out of the window, or of the panel of a thread that is not in front. */
export function dropTab(workspace: Workspace, key: string): Workspace {
  if (contains(workspace, key)) return removeTab(workspace, key);
  for (const [thread, panel] of Object.entries(workspace.panels)) {
    if (!panel.dock || !groups(panel.dock.node).some((group) => group.tabs.some((tab) => tabKey(tab) === key)))
      continue;
    const dock = removeTab(withRight(workspace, panel.dock), key).right;
    return { ...workspace, panels: { ...workspace.panels, [thread]: { ...panel, dock } } };
  }
  return workspace;
}

/** A tab that had a window of its own comes home, to the panel of the thread it left when that is not in front. */
export function returnTab(workspace: Workspace, tab: Tab, origin?: Detached): Workspace {
  const thread = origin?.before.thread;
  const panel = thread === undefined || thread === workspace.thread ? undefined : workspace.panels[thread];
  if (!panel || groupOf(origin!.before, tabKey(tab))?.region !== "right") return restoreTab(workspace, tab, origin);
  const dock = restoreTab(setDock(withRight(workspace, panel.dock), "right", { open: true }), tab, origin).right;
  return { ...workspace, panels: { ...workspace.panels, [thread!]: { ...panel, dock } } };
}

export function toSaved(shown: Workspace): Layout {
  // An agent's tab ends with the app.
  const workspace = followAgents(shown, []);
  const save = (node: Node): SavedNode =>
    node.kind === "group"
      ? { kind: "tabs", tabs: node.tabs, active: node.active }
      : { kind: "split", axis: node.axis, sizes: node.sizes, children: node.children.map(save) };
  const dock = (dock: Dock | null) => dock && { node: save(dock.node), size: dock.size, open: dock.open };
  const panels: NonNullable<Layout["panels"]> = {};
  const own = shown.thread === undefined ? {} : { [shown.thread]: { dock: shown.right } };
  for (const [thread, panel] of Object.entries({ ...shown.panels, ...own })) {
    const right = panel.dock && followAgents({ ...withRight(shown, panel.dock), panels: {} }, []).right;
    if (right && (right.open || groups(right.node).some((group) => group.tabs.length))) panels[thread] = dock(right)!;
  }
  const layout = {
    center: save(workspace.center),
    left: dock(workspace.left),
    right: dock(workspace.right),
    bottom: dock(workspace.bottom),
  };
  return Object.keys(panels).length ? { ...layout, panels } : layout;
}

/** A resize may queue many edits. A pop-out or quit needs the last one confirmed,
 * including writes the debounce timer already handed to IPC. */
export function createLayoutWriter(save: (layout: Layout) => Promise<unknown>, tell?: (unsaved: boolean) => void) {
  let latest: Workspace | undefined;
  let committed: Workspace | undefined;
  let pending = Promise.resolve();
  const drain = async () => {
    while (latest && latest !== committed) {
      const current = latest;
      await save(toSaved(current));
      committed = current;
    }
    tell?.(false);
  };
  return {
    stage(workspace: Workspace) {
      latest = workspace;
      tell?.(latest !== committed);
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

/** T3 Code's terminal groups: a split that gives one child all its room keeps the others, whole, for later. */
const holdsSets = (node: Node): node is Split => node.kind === "split" && node.sizes.includes(0);
export const terminalGroups = (node: Node) => (holdsSets(node) ? node.children : [node]);
export const shownTerminals = (node: Node) => (holdsSets(node) ? node.children[node.sizes.findIndex(Boolean)]! : node);
const only = (sizes: unknown[], shown: number) => sizes.map((_, index) => (index === shown ? SHARE : 0));

/** Shows the terminals the group `id` is in, if the drawer had them put away. */
function raise(workspace: Workspace, id: string): Workspace {
  const node = workspace.bottom?.node;
  if (!node || !holdsSets(node)) return workspace;
  const at = node.children.findIndex((child) => groups(child).some((group) => group.id === id));
  if (at < 0 || node.sizes[at]) return workspace;
  return setDock(workspace, "bottom", { node: { ...node, sizes: only(node.sizes, at) } });
}

/** Shows a new terminal alone in the drawer and puts away the panes that were there. */
export function addTerminalGroup(workspace: Workspace, terminal: string): Workspace {
  const { node } = workspace.bottom!;
  const fresh: Group = { kind: "group", id: nextId(), tabs: [{ kind: "terminal", terminal }], active: 0 };
  const children = [...terminalGroups(node), fresh];
  const sizes = only(children, children.length - 1);
  return setDock(workspace, "bottom", {
    open: true,
    node: { kind: "split", id: holdsSets(node) ? node.id : nextId(), axis: "row", sizes, children },
  });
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
  return raise(select(workspace, id, index), id);
}

const select = (workspace: Workspace, id: string, index: number) =>
  edit(workspace, (group) => (group.id === id ? { ...group, active: index } : group));

/** The workspace without the tab `key`; a group it empties goes, except the one group a dock always has. The right panel
 * closes with its last tab. */
export function removeTab(workspace: Workspace, key: string): Workspace {
  const removed = edit(workspace, (group) => {
    const at = group.tabs.findIndex((tab) => tabKey(tab) === key);
    if (at < 0) return group;
    const tabs = group.tabs.filter((_, index) => index !== at);
    const active = Math.max(0, Math.min(at < group.active ? group.active - 1 : group.active, tabs.length - 1));
    return { ...group, tabs, active };
  });
  const left = prune(removed);
  if (groupOf(workspace, key)?.region !== "right" || !left.right) return left;
  const open = left.right.open && groups(left.right.node).some((group) => group.tabs.length > 0);
  return { ...left, right: { ...left.right, open } };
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

/** Puts the tabs `keys` of group `id` at `index` among its others. The same tab stays in front. */
export function sortGroup(workspace: Workspace, id: string, keys: ReadonlySet<string>, index: number): Workspace {
  return edit(workspace, (group) => {
    if (group.id !== id) return group;
    const others = group.tabs.filter((tab) => !keys.has(tabKey(tab)));
    const tabs = others.toSpliced(index, 0, ...group.tabs.filter((tab) => keys.has(tabKey(tab))));
    return { ...group, tabs, active: Math.max(0, tabs.indexOf(group.tabs[group.active]!)) };
  });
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

/** The terminal `by` places from the one `group` shows: of all in the drawer, or of the group's own in a mixed panel. */
export function stepTerminal(workspace: Workspace, group: Group, by: -1 | 1, owns: (tab: Tab) => boolean) {
  const drawer = workspace.bottom ? groups(workspace.bottom.node) : [];
  const among = drawer.some((other) => other.id === group.id) ? drawer : [group];
  const tabs = among.flatMap((other) => other.tabs).filter((tab) => tab.kind === "terminal" && owns(tab));
  const at = tabs.indexOf(group.tabs[group.active]!);
  return at < 0 ? undefined : tabs[(at + by + tabs.length) % tabs.length];
}

/** Session ids may contain hyphens. Only the last component is a shell timestamp or script UUID. */
export function terminalOwner(terminal: string) {
  return /^(.+)-[a-z0-9]+$/.exec(terminal)?.[1];
}

/** The number a terminal was given in its thread: `terminalId` writes it as n<number>k<uuid>. */
export function terminalNumber(terminal: string) {
  const number = /-n(\d+)k[0-9a-f]{32}$/.exec(terminal)?.[1];
  return number === undefined ? undefined : Number(number);
}

/** Names a new terminal of `owner`, with the lowest number none of its open ones has, nor one of `away`. */
export function terminalId(workspace: Workspace, owner: string, away: readonly string[] = []) {
  const open = [...terminals(workspace), ...away];
  const taken = new Set(open.flatMap((id) => (terminalOwner(id) === owner ? [terminalNumber(id)] : [])));
  let number = 1;
  while (taken.has(number)) number++;
  return `${owner}-n${number}k${crypto.randomUUID().replaceAll("-", "")}`;
}

/** Closes the bottom dock once it holds no terminal of the thread in front, unless it has another tab. */
export function closeSpentDrawer(workspace: Workspace, owns: (tab: Tab) => boolean): Workspace {
  if (!workspace.bottom?.open) return workspace;
  const tabs = groups(workspace.bottom.node).flatMap((group) => group.tabs);
  if (tabs.some((tab) => tab.kind !== "terminal" || owns(tab))) return workspace;
  return setDock(workspace, "bottom", { open: false });
}

/** Follow a worktree in the bottom dock where it shows a terminal already. Keep every other tab and its process alive. */
export function followTerminals(
  workspace: Workspace,
  owners: ReadonlySet<string>,
  recent: readonly string[],
  opening = false,
): Workspace {
  const dock = workspace.bottom;
  if (!dock || (!opening && !dock.open)) return workspace;
  let next = workspace;
  for (const group of groups(dock.node)) {
    const current = group.tabs[group.active];
    const matches = (tab: Tab) => tab.kind === "terminal" && owners.has(terminalOwner(tab.terminal) ?? "");
    if ((!opening && current?.kind !== "terminal") || (current && matches(current))) continue;
    const candidates = group.tabs.filter(matches);
    const target =
      recent.map((key) => candidates.find((tab) => tabKey(tab) === key)).find(Boolean) ?? candidates.at(-1);
    if (target) next = select(next, group.id, group.tabs.indexOf(target));
  }
  const node = next.bottom!.node;
  const showing = (group: Group) => {
    const tab = group.tabs[group.active];
    return tab?.kind === "terminal" && owners.has(terminalOwner(tab.terminal) ?? "") ? [tabKey(tab)] : [];
  };
  if (groups(shownTerminals(node)).some((group) => showing(group).length)) return next;
  const away = groups(node).flatMap(showing);
  const last = recent.find((key) => away.includes(key)) ?? away.at(-1);
  return last ? raise(next, groupOf(next, last)!.group.id) : next;
}

/** Shows a new terminal in the drawer or the right panel, opening the chosen dock. */
export function addTerminal(workspace: Workspace, terminal: string, region: "bottom" | "right" = "bottom"): Workspace {
  const dock = workspace[region] ?? {
    node: { kind: "group", id: nextId(), tabs: [], active: 0 },
    size: region === "right" ? 540 : 280,
    open: true,
  };
  const first = groups(shownTerminals(dock.node))[0]!;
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
      const restored = edit(front, (group) => {
        if (group.id !== target.id) return group;
        const tabs = group.tabs.slice();
        const active = Math.min(at, tabs.length);
        tabs.splice(active, 0, tab);
        return { ...group, tabs, active };
      });
      return raise(restored, target.id);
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
  const docked = (dock: Dock | null) => (dock?.open ? groups(shownTerminals(dock.node)) : []);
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
    if (at >= 0 && node.axis === axis && !node.sizes.includes(0)) {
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

const empty = (id = nextId()): Group => ({ kind: "group", id, tabs: [], active: 0 });

/** Drops empty groups and collapses a split left with one child. A dock keeps one group, even empty, under the id a tab may
 * be on its way to. */
function prune(workspace: Workspace): Workspace {
  const walk = (node: Node): Node | null => {
    if (node.kind === "group") return node.tabs.length > 0 ? node : null;
    const kept = node.children.flatMap((child, index) => {
      const pruned = walk(child);
      return pruned ? [{ child: pruned, size: node.sizes[index] ?? SHARE }] : [];
    });
    if (kept.length === 0) return null;
    if (kept.length === 1) return kept[0]!.child;
    const sizes = kept.map((entry) => entry.size);
    const shown = Math.min(node.sizes.findIndex(Boolean), kept.length - 1);
    return {
      ...node,
      children: kept.map((entry) => entry.child),
      sizes: sizes.some(Boolean) ? sizes : only(sizes, shown),
    };
  };
  const kept = (node: Node) => walk(node) ?? empty(groups(node)[0]!.id);
  const dock = (dock: Dock | null) => dock && { ...dock, node: kept(dock.node) };
  return {
    ...workspace,
    center: kept(workspace.center),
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
    ...workspace,
    center: walk(workspace.center),
    left: dock(workspace.left),
    right: dock(workspace.right),
    bottom: dock(workspace.bottom),
  };
}
