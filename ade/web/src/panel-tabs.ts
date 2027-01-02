import type { Tab } from "./ipc";
import {
  agentTabId,
  contains,
  groupOf,
  removeTab,
  restoreTab,
  tabKey,
  type Detached,
  type Group,
  type Workspace,
} from "./layout";
export { updateTab } from "./layout";

export type TabRange = { group: string; anchor: string; start: number; keys: string[] } | undefined;

export function tabRange(group: Group, index: number): TabRange {
  const active = group.tabs[group.active];
  if (!active || group.active === index || !group.tabs[index]) return;
  const start = Math.min(group.active, index);
  const keys = group.tabs.slice(start, Math.max(group.active, index) + 1).map(tabKey);
  return { group: group.id, anchor: tabKey(active), start, keys };
}

/** A drag, a split or a change of active tab invalidates the range. */
export function selectedRange(group: Group, range: TabRange): Tab[] {
  const active = group.tabs[group.active];
  if (!range || group.id !== range.group || !active || tabKey(active) !== range.anchor) return [];
  const selected = group.tabs.slice(range.start, range.start + range.keys.length);
  return selected.length === range.keys.length && selected.every((tab, i) => tabKey(tab) === range.keys[i])
    ? selected
    : [];
}

export function closable(tab: Tab) {
  return tab.kind !== "chat";
}

export type CloseAction = "close" | "all" | "right" | "others";

export function closeTargets(group: Group, target: Tab, range: TabRange, action: CloseAction) {
  const index = group.tabs.indexOf(target);
  if (index < 0) return [];
  switch (action) {
    case "all":
      return group.tabs.filter(closable);
    case "right":
      return group.tabs.slice(index + 1).filter(closable);
    case "others":
      return group.tabs.filter((tab) => tab !== target && closable(tab));
    case "close": {
      const selected = selectedRange(group, range);
      return (selected.includes(target) ? selected : [target]).filter(closable);
    }
  }
}

export function viewFilePath(root: string, file: string) {
  const separator = root.includes("\\") ? "\\" : "/";
  return root.replace(/[\\/]+$/, "") + separator + file.replaceAll("/", separator);
}

export type BrowserSnapshot = { location: string | null; muted: boolean };
export type BrowserView = BrowserSnapshot & { title: string; audible: boolean };
export const initialBrowser: BrowserView = { location: null, muted: false, title: "", audible: false };
export type BrowserViews = Record<string, BrowserView>;
/** What the window holds of the tab `key`. An agent's starts without sound, as its native view does. */
export const browserView = (views: BrowserViews, key: string): BrowserView =>
  views[key] ?? { ...initialBrowser, muted: key.startsWith("browser:agent-") };

/** A page's title, before it has one its host; empty while no page is open. */
export function pageName({ title, location }: BrowserView) {
  if (title.trim() || !location || !URL.canParse(location)) return title.trim();
  return new URL(location).host;
}

export type ClosedView = { tab: Tab; origin: Detached; browser?: BrowserSnapshot };

/** Keep only window-local state. Neither a browser address nor a private path belongs in persisted history. */
export function closeViews(
  workspace: Workspace,
  tabs: readonly Tab[],
  history: ClosedView[],
  browsers: BrowserViews = {},
) {
  for (const target of tabs) {
    const key = tabKey(target);
    const tab = groupOf(workspace, key)?.group.tabs.find((candidate) => tabKey(candidate) === key);
    if (!tab || !closable(tab)) continue;
    const after = removeTab(workspace, key);
    // Neither a shell nor a page an agent had opened comes back.
    if (tab.kind !== "terminal" && !agentTabId(tab)) {
      const previous = history.findIndex((item) => tabKey(item.tab) === key);
      if (previous !== -1) history.splice(previous, 1);
      const view = tab.kind === "browser" ? browsers[key] : undefined;
      const browser = view ? { location: view.location, muted: view.muted } : undefined;
      history.unshift({ tab, origin: { before: workspace, after }, browser });
      if (history.length > 20) history.pop();
    }
    workspace = after;
  }
  return workspace;
}

export function reopenView(workspace: Workspace, history: ClosedView[], sessionExists: (id: string) => boolean) {
  while (history.length) {
    const view = history.shift()!;
    const { tab, origin } = view;
    if (contains(workspace, tabKey(tab))) continue;
    if ("session" in tab && !sessionExists(tab.session)) continue;
    return { ...view, workspace: restoreTab(workspace, tab, origin) };
  }
}
