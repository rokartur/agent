import { SessionHover } from "./session-card";
import { useDevicePreferences } from "./settings-store";
import { platformContext } from "./keys-context";
// The window's panes: splits with handles to resize them, groups of tabs, docks on three sides. A tab's content lives in
// one layer over the panes and is placed over its group, so a hidden or moved tab keeps its state.
import { cn } from "cn";
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import {
  browserView,
  closable,
  closeTargets,
  pageName,
  selectedRange,
  tabRange,
  type BrowserViews,
  type TabRange,
  type CloseAction,
} from "./panel-tabs";
import { DropdownMenuPanel, DropdownMenuRoot, DropdownMenuTrigger } from "@rokartur/ui/dropdown-menu";
import { ContextMenuPanel, ContextMenuRoot } from "@rokartur/ui/context-menu";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import {
  createContext,
  Fragment,
  useContext,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
  type PointerEvent,
} from "react";
import { flushSync } from "react-dom";
import { ContextTarget } from "./context-target";
import { useHotkey } from "@tanstack/react-hotkeys";
import { bottomLimits } from "./navigation";
import {
  commitPanelWidth,
  DEFAULT_PANEL_WIDTH,
  MIN_PANEL_WIDTH,
  panelLimit,
  softPanelLimit,
  type usePanelWidth,
} from "./panel-width";
import { followPress, setDockDragging, useDockDragging } from "./dock-dragging";
import { Icon } from "./icon";
import { FileGlyph } from "./file-glyph";
import { useTabItems } from "./forge-tab-item";
import { msg, useTranslation, type Translate } from "./internationalization";
import type { SessionInfo, Tab } from "./ipc";
import {
  activate,
  awayTabs,
  groupOf,
  groups,
  moveTab,
  resize,
  setDock,
  shownTerminals,
  sortGroup,
  splitTab,
  updateTab,
  tabKey,
  type Dock,
  type Group,
  type Node,
  type Workspace,
  type Zone,
} from "./layout";
import { still } from "./motion";
import { holdReading } from "./reading-place";
import { SlidingFill } from "./sliding-fill";
import { DeviceMark, ItemMark } from "./tab-mark";
import { useTabMotion } from "./tab-motion";
import { liftTabs } from "./tab-sort";
import { TerminalDrawer, TerminalToolbar } from "./terminal-drawer";
import { onlyTerminals, panesFull, panesShown, terminalSets, type Owns, type TerminalTab } from "./terminal-groups";
import { terminalLabel, useTerminalDirectory, useTerminalLabel, useTerminalWorking } from "./terminal-view";

type PanelCommands = {
  selection: TabRange;
  select: (range: TabRange) => void;
  close: (tabs: Tab[]) => void;
  openMain: (id: string) => void;
  copyId: (kind: "session" | "terminal", id: string) => void;
  newTab: (
    action: "ade::NewSession" | "terminal::NewTerminal" | "ade::ShowFiles" | "ade::OpenBrowser",
    lane: string,
  ) => void;
  /** A shell behind the terminal `beside`, or on one side of it; in the drawer without one. */
  newTerminal: (beside?: TerminalTab, side?: "right" | "bottom") => void;
  hideDrawer: () => void;
  keepFile: () => void;
  copyPath: (tab: Tab, path: string) => void;
  /** Puts the file itself on the clipboard. Left out for a file that is not on this computer. */
  copyFile: (tab: Tab, path: string) => (() => void) | undefined;
  browsers: BrowserViews;
  duplicate: (key: string) => void;
  mute: (key: string) => void;
  visit: (key: string) => void;
  /** What a lane is doing, for the dot on its tab. */
  turn: (tab: Tab) => Turn | undefined;
};

type Props = {
  threadNotice?: ReactNode;
  maximized?: boolean;
  panelMenu?: ReactNode;
  /** What the right panel shows while no tab is open in it. */
  emptyPanel?: ReactNode;
  panelControls?: ReactNode;
  panelWidth?: ReturnType<typeof usePanelWidth>;
  closeSheet?: () => void;
  workspace: Workspace;
  change: (workspace: Workspace) => void;
  /** The session a tab works in: the chat's for the chat and its panes, its own for a lane. */
  place: (tab: Tab) => SessionInfo | undefined;
  /** Whether a terminal belongs with the thread in front. The drawer lists no other. */
  owns: Owns;
  /** Not there in a window that is popped out itself. */
  popOut?: (tab: Tab) => void;
  commands: PanelCommands;
  onChatBounds?: (bounds: DOMRect | undefined) => void;
  /** `thread` is the session whose panel the tab is in, when that is not in front. */
  content: (tab: Tab, visible: boolean, thread?: string) => ReactNode;
};

type Drop = { group: string; zone: Zone; index?: number; rect: DOMRect };

export function DockView({
  threadNotice,
  maximized = false,
  panelMenu,
  emptyPanel,
  panelControls,
  panelWidth,
  closeSheet,
  onChatBounds,
  workspace,
  change,
  place,
  owns,
  popOut,
  commands,
  content,
}: Props) {
  const [drop, setDrop] = useState<Drop | null>(null);
  const [focused, setFocused] = useState("");
  const dragging = useDockDragging();
  const root = useRef<HTMLDivElement>(null);
  const t = useTranslation();
  const sheet = !!workspace.right?.open && !maximized && !!panelWidth?.sheet;
  useHotkey(
    "Escape",
    ({ repeat, defaultPrevented }) => {
      if (
        !repeat &&
        !defaultPrevented &&
        !document.querySelector('[role="menu"],[role="listbox"],[role="dialog"]:not([data-panels])')
      )
        closeSheet?.();
    },
    { target: root, enabled: sheet, ignoreInputs: false, conflictBehavior: "allow", preventDefault: false },
  );
  useLayoutEffect(() => {
    if (!sheet) return;
    const target = root.current?.querySelector<HTMLElement>(
      "[data-dock=right] [aria-selected=true], [data-dock=right] button",
    );
    target?.focus({ preventScroll: true });
  }, [sheet]);
  // A dock that closes stays until it has slid out of the window.
  const open = SIDES.filter((side) => workspace[side]?.open);
  const [present, setPresent] = useState(open);
  if (open.some((side) => !present.includes(side))) setPresent([...new Set([...present, ...open])]);
  const drawer = workspace.bottom && onlyTerminals(workspace.bottom.node) ? workspace.bottom.node : undefined;
  const drawerPanes = drawer ? panesShown(drawer, owns) : [];
  const drawerSets = drawer ? terminalSets(drawer, owns) : [];
  const drawerRows = drawerSets.flatMap((set) => set.rows);
  const inDrawer = drawerRows.flatMap(({ tab, group, index }) =>
    index === group.active && drawerPanes.includes(group) ? [tab] : [],
  );
  const drawerActive = inDrawer.find((tab) => tabKey(tab) === focused) ?? inDrawer[0];
  const [turning, turned] = useTurning(
    maximized,
    `${workspace.right?.open} ${place({ kind: "chat" })?.id}`,
    !!workspace.right?.open && !panelWidth?.sheet,
  );
  // What the panel covers in the end is there until it has been covered.
  const covers = maximized && !turning;
  const layout = [drawerPanes.map((group) => group.id), maximized, turning].join();
  const slots = useSlots(workspace, present, layout);
  const tabs = everyTab(workspace, covers, present);
  // A drag outlives the render it began in, and other tabs may come and go during it.
  const latest = useRef(workspace);
  latest.current = workspace;
  const edit = (next: (workspace: Workspace) => Workspace) => change(next(latest.current));
  const group = tabs.find((item) => item.shown && item.tab.kind === "chat")?.group;
  const chatBounds = group ? slots[group] : undefined;
  useLayoutEffect(() => {
    onChatBounds?.(chatBounds);
  }, [onChatBounds, chatBounds]);

  /** In its strip a tab moves among the others, the selected ones with it; past the strip it looks for another pane. */
  function startDrag(key: string, event: PointerEvent, keys: string[] = [key], pressed?: () => void) {
    const start = { x: event.clientX, y: event.clientY };
    const strip = event.currentTarget.closest<HTMLElement>("[data-strip]");
    const held = new Set(keys);
    let lifted: ReturnType<typeof liftTabs> | undefined;
    let index: number | undefined;
    let moved = false;
    let target: Drop | null = null;
    const move = (move: globalThis.PointerEvent) => {
      if (!moved && Math.hypot(move.clientX - start.x, move.clientY - start.y) < 6) return;
      moved = true;
      if (strip) lifted ??= liftTabs(strip, held);
      index = lifted?.move(move, move.clientX - start.x);
      target = index === undefined ? dropAt(move.clientX, move.clientY) : null;
      setDockDragging(index === undefined);
      setDrop(target);
    };
    followPress(move, (released) => {
      setDockDragging(false);
      setDrop(null);
      if (!moved) return pressed?.();
      const settle = lifted?.drop();
      const [at, place] = [target, index];
      if (released && strip && place !== undefined)
        flushSync(() => edit((workspace) => sortGroup(workspace, strip.dataset.strip!, held, place)));
      else if (released && at) edit((workspace) => moveTab(workspace, key, at.group, at.zone, at.index));
      settle?.();
    });
  }

  const terminalActions = (tab: TerminalTab, node: Node, hide?: () => void) => ({
    split: (side: "right" | "bottom") => commands.newTerminal(tab, side),
    create: () => commands.newTerminal(tab),
    close: () => commands.close([tab]),
    hide,
    full: panesFull(node, owns),
  });
  const terminalExtras = (tab: TerminalTab) => ({
    branch: place(tab)?.branch ?? undefined,
    popOut: popOut && (() => popOut(tab)),
    copyId: () => commands.copyId("terminal", tab.terminal),
  });
  const toolbar = (tab: TerminalTab, node: Node) => {
    if (node === drawer && drawerRows.length > 1) return null;
    const hide = node === workspace.bottom?.node ? commands.hideDrawer : undefined;
    return <TerminalToolbar actions={terminalActions(tab, node, hide)} extras={terminalExtras(tab)} />;
  };

  const front = workspace.right && groups(workspace.right.node)[0]!;
  const frontTab = front?.tabs[front.active];
  const forgeItems = useTabItems();
  const panelName = t("Workspace panel") + (frontTab ? `: ${nameOf(frontTab, place, forgeItems, t)}` : "");
  const region = (dock: Dock | null, side: Side) =>
    dock &&
    present.includes(side) &&
    (!covers || side === "right") && (
      <DockRegion
        panelWidth={panelWidth}
        maximized={maximized}
        turned={side === "right" && turning ? turned : undefined}
        side={side}
        dock={dock}
        name={side === "right" ? panelName : undefined}
        resized={(size) => edit((workspace) => setDock(workspace, side, { size }))}
        gone={() => setPresent((sides) => sides.filter((other) => other !== side))}
      >
        {dock.node === drawer ? (
          <TerminalDrawer
            sets={drawerSets}
            active={drawerActive}
            actions={drawerActive && terminalActions(drawerActive, drawer, commands.hideDrawer)}
            hide={commands.hideDrawer}
            create={() => commands.newTerminal()}
            show={({ tab, group, index }) => {
              change(activate(workspace, group.id, index));
              setFocused(tabKey(tab));
              requestAnimationFrame(() => focusTab(tabKey(tab)));
            }}
            close={(tab) => commands.close([tab])}
            drag={startDrag}
            extras={terminalExtras}
            panes={
              <NodeView
                node={drawer}
                edit={edit}
                shown={(group) => drawerPanes.includes(group)}
                leaf={(group) => (
                  <section
                    data-group={group.id}
                    aria-label={title(group.tabs[group.active]!, t)}
                    className="flex min-h-0 min-w-0 flex-1"
                  >
                    <div data-slot={group.id} className="min-w-0 flex-1" />
                  </section>
                )}
              />
            }
          />
        ) : (
          <NodeView
            node={dock.node}
            edit={edit}
            leaf={(group) => (
              <GroupView
                group={group}
                panelControls={side === "right" ? panelControls : undefined}
                panelMenu={side === "right" ? panelMenu : undefined}
                emptyPanel={side === "right" ? emptyPanel : undefined}
                {...{ workspace, change, place, popOut, commands, startDrag }}
              />
            )}
          />
        )}
      </DockRegion>
    );

  return (
    // A backdrop filter on the whole dialog would offset its fixed-position
    // tabs by the title bar's height. Only its foreground may be translucent.
    <div
      ref={root}
      data-panels
      data-turning={turning ? (maximized ? "wider" : "narrower") : undefined}
      data-modal-backdrop={sheet || undefined}
      className="relative flex min-h-0 min-w-0 flex-1"
      role={sheet ? "dialog" : undefined}
      aria-label={sheet ? panelName : undefined}
      aria-modal={sheet || undefined}
    >
      {/* WebKit styles the siblings of what comes or goes anew, with all that is in them: 110 ms for a long thread. So
          docks and previews have parents of their own here, and in each tab the last child stays. */}
      <div className="dock-place contents">
        {sheet && <div className="panel-backdrop" aria-hidden onPointerDown={closeSheet} />}
        {region(workspace.left, "left")}
        <div className="flex min-w-0 flex-1 flex-col" hidden={covers} inert={sheet || maximized}>
          {threadNotice &&
          workspace.center.kind === "group" &&
          workspace.center.tabs.every((tab) => tab.kind === "chat") ? (
            <div className="flex min-h-0 flex-1 items-center justify-center">{threadNotice}</div>
          ) : (
            <>
              {threadNotice}
              <div className="flex min-h-0 flex-1">
                <NodeView
                  node={workspace.center}
                  edit={edit}
                  leaf={(group) => (
                    <GroupView group={group} {...{ workspace, change, place, popOut, commands, startDrag }} />
                  )}
                />
              </div>
            </>
          )}
          {region(workspace.bottom, "bottom")}
        </div>
        {region(workspace.right, "right")}
      </div>
      {tabs.map(({ tab, node, group, shown, closing, right }) => (
        <div
          key={tabKey(tab)}
          data-tab-content={tabKey(tab)}
          data-pane={group}
          onFocusCapture={() => {
            commands.visit(tabKey(tab));
            setFocused(tabKey(tab));
          }}
          data-panel-content={right || undefined}
          inert={closing || (sheet && !right)}
          hidden={!shown || !slots[group]}
          className="fixed overflow-hidden"
          style={
            slots[group] && {
              left: slots[group].left,
              top: slots[group].top,
              width: slots[group].width,
              height: slots[group].height,
            }
          }
        >
          {content(tab, shown && !!slots[group])}
          {tab.kind === "terminal" && toolbar(tab, node)}
          <span hidden />
        </div>
      ))}
      {awayTabs(workspace).map(({ thread, tab }) => (
        <div key={tabKey(tab)} data-tab-content={tabKey(tab)} hidden inert className="fixed overflow-hidden">
          {content(tab, false, thread)}
        </div>
      ))}
      <div className="contents">
        {drop && (
          <div
            aria-hidden
            className="pointer-events-none fixed rounded-md border-2 border-accent bg-accent/15"
            style={previewRect(drop)}
          />
        )}
        {dragging && <div className="fixed inset-0 cursor-grabbing" />}
      </div>
    </div>
  );
}

type NodeProps = {
  node: Node;
  edit: (next: (workspace: Workspace) => Workspace) => void;
  leaf: (group: Group) => ReactNode;
  /** A pane it leaves out gives its room to the others. */
  shown?: (group: Group) => boolean;
};

function NodeView(props: NodeProps) {
  const { node, edit, leaf, shown } = props;
  if (node.kind === "group") return leaf(node);
  const row = node.axis === "row";
  const places = node.children.flatMap((child, index) =>
    node.sizes[index] && (!shown || groups(child).some(shown)) ? [index] : [],
  );
  const total = places.reduce((sum, index) => sum + node.sizes[index]!, 0);
  return (
    <div data-split={node.id} className={cn("flex min-h-0 min-w-0 flex-1", row ? "flex-row" : "flex-col")}>
      {places.map((index, at) => (
        <Fragment key={node.children[index]!.id}>
          {at > 0 && (
            <Handle
              axis={node.axis}
              resized={(delta, extent) => {
                const previous = places[at - 1]!;
                const sizes = [...node.sizes];
                const shares = Math.round((delta / extent) * total);
                const limit = (share: number) => Math.max(total * 0.05, share);
                const before = limit(sizes[previous]! + shares);
                const after = limit(sizes[index]! - (before - sizes[previous]!));
                sizes[previous] = Math.round(before);
                sizes[index] = Math.round(after);
                edit((workspace) => resize(workspace, node.id, sizes));
              }}
            />
          )}
          <div className="flex min-h-0 min-w-0" style={{ flex: `${node.sizes[index]} 1 0` }}>
            <NodeView {...props} node={node.children[index]!} />
          </div>
        </Fragment>
      ))}
    </div>
  );
}

type GroupProps = Pick<
  Props,
  "workspace" | "change" | "place" | "popOut" | "commands" | "panelMenu" | "emptyPanel" | "panelControls"
> & {
  group: Group;
  startDrag: (key: string, event: PointerEvent, keys?: string[], pressed?: () => void) => void;
};

// The tree in Files can display a different document over its lifetime.
export const OpenFilePath = createContext<string | undefined>(undefined);

const tabIcons = {
  file: "file-text",
  device: "smartphone",
  chat: "message-circle",
  lane: "messages-square",
  terminal: "square-terminal",
  diff: "file-diff",
  review_diff: "file-diff",
  pull_request: "git-pull-request",
  linked_items: "link",
  subagents: "bot",
  files: "files",
  overview: "file-text",
  browser: "globe",
} as const;

function GroupView({
  group,
  workspace,
  change,
  place,
  popOut,
  commands,
  startDrag,
  panelMenu,
  emptyPanel,
  panelControls,
}: GroupProps) {
  const t = useTranslation();
  const threadWindows = useDevicePreferences().threadPopoutWindowsEnabled && platformContext().isDesktop;
  const shown = group.tabs[group.active];
  const strip = useRef<HTMLDivElement>(null);
  const forgeItems = useTabItems();
  const preview = useContext(OpenFilePath);
  const [renaming, setRenaming] = useState(false);
  const selected = new Set(selectedRange(group, commands.selection));
  const activeKey = shown && tabKey(shown);
  useLayoutEffect(() => {
    const list = strip.current;
    const active = list?.querySelector<HTMLElement>("[data-active-tab=true]");
    if (!active || !list) return;
    // A native browser reports its title after activation. Keep the whole tab in view as its label grows.
    const reveal = () => {
      if (list.querySelector('[aria-expanded="true"]')) return;
      // Offsets, not rects: a tab on its way to its place would scroll the strip after it.
      const left = active.offsetLeft - list.scrollLeft;
      const right = left + active.offsetWidth - list.clientWidth;
      if (left < 0) list.scrollLeft += left;
      else if (right > 0) list.scrollLeft += right;
    };
    reveal();
    const observer = new ResizeObserver(reveal);
    observer.observe(active);
    observer.observe(list);
    return () => observer.disconnect();
  }, [activeKey, group.tabs.length]);
  useTabMotion(strip, group.tabs.map(tabKey));
  const right = !!workspace.right && groups(workspace.right.node).includes(group);
  const rightHeader = right && groups(workspace.right!.node)[0] === group;
  const inline =
    group === workspace.center && group.tabs.length === 1 && shown?.kind === "chat" && !workspace.left?.open;
  const session = shown && place(shown);
  return (
    <section
      data-group={group.id}
      aria-label={shown?.kind === "device" ? t("Device tabs") : shown ? title(shown, t) : t("Empty pane")}
      className="flex min-h-0 min-w-0 flex-1 flex-col border-border-subtle"
    >
      <div
        className={cn("relative flex items-center", right && !rightHeader && "h-10 px-2")}
        data-panel-header={rightHeader || undefined}
        data-tauri-drag-region={rightHeader ? "deep" : undefined}
      >
        <TabStrip
          list={strip}
          panel={right}
          drags={rightHeader}
          count={group.tabs.length}
          after={rightHeader && panelMenu}
        >
          <div
            ref={strip}
            aria-multiselectable="true"
            data-strip={group.id}
            data-inline={inline}
            role="tablist"
            className="relative isolate flex h-10 min-w-0 flex-1 items-center gap-1 overflow-x-auto border-b border-border-subtle bg-surface-raised px-2"
          >
            <SlidingFill
              of={selected.size ? undefined : activeKey}
              className={right ? "rounded-md bg-selected" : "rounded-md bg-foreground/7"}
            />
            {!inline &&
              group.tabs.map((tab, index) => {
                const key = tabKey(tab);
                const path = tab.kind === "file" ? tab.path : tab.kind === "files" ? preview : undefined;
                const browser = tab.kind === "browser" ? browserView(commands.browsers, key) : undefined;
                const page = browser && pageName(browser);
                const items: { id: string; label: string; disabled?: boolean; onSelect: () => void }[] = [];
                if (tab.kind === "lane" && place(tab))
                  items.push({
                    id: "open-in-main-view",
                    label: t("Open in main view"),
                    onSelect: () => commands.openMain(tab.session),
                  });
                if (tab.kind === "files" && preview)
                  items.push({ id: "keep-open", label: t("Keep open"), onSelect: commands.keepFile });
                if (tab.kind === "device")
                  items.push({ id: "rename", label: t("Rename"), onSelect: () => setRenaming(true) });
                const copyFile = path && commands.copyFile(tab, path);
                if (copyFile) items.push({ id: "copy-file", label: t("Copy file"), onSelect: copyFile });
                if (path)
                  items.push({ id: "copy-path", label: t("Copy path"), onSelect: () => commands.copyPath(tab, path) });
                if (tab.kind === "browser")
                  items.push(
                    { id: "duplicate", label: t("Duplicate"), onSelect: () => commands.duplicate(key) },
                    {
                      id: "toggle-mute",
                      label: browser?.muted ? t("Unmute tab") : t("Mute tab"),
                      onSelect: () => commands.mute(key),
                    },
                  );
                const addClose = (action: CloseAction, label: string) => {
                  const targets = closeTargets(group, tab, commands.selection, action);
                  if (action === "close" && !targets.length) return;
                  items.push({
                    id: "close-" + action,
                    label,
                    disabled: !targets.length,
                    onSelect: () => commands.close(targets),
                  });
                };
                addClose("close", selected.has(tab) ? t("Close selected tabs") : t("Close"));
                addClose("others", t("Close others"));
                addClose("right", t("Close to the right"));
                addClose("all", t("Close all"));
                for (const [side, label] of [
                  ["right", t("Split right")],
                  ["bottom", t("Split down")],
                ] as const) {
                  items.push({
                    id: "split-" + side,
                    label,
                    disabled: group.tabs.length < 2,
                    onSelect: () => change(splitTab(workspace, key, side)),
                  });
                }
                if (popOut && ((tab.kind !== "chat" && tab.kind !== "lane") || (threadWindows && place(tab))))
                  items.push({ id: "pop-out", label: t("Pop out"), onSelect: () => popOut(tab) });
                if (tab.kind === "lane" && place(tab))
                  items.push({
                    id: "copy-session-id",
                    label: t("Copy thread ID"),
                    onSelect: () => commands.copyId("session", tab.session),
                  });
                if (tab.kind === "terminal")
                  items.push({
                    id: "copy-terminal-id",
                    label: t("Copy terminal ID"),
                    onSelect: () => commands.copyId("terminal", tab.terminal),
                  });
                const activateTab = (shift: boolean) => {
                  commands.select(shift ? tabRange(group, index) : undefined);
                  if (shift) return;
                  commands.visit(key);
                  change(activate(workspace, group.id, index));
                };
                const chosen = group.active === index || selected.has(tab);
                if (tab.kind === "device" && renaming)
                  return (
                    <RenameDevice
                      key={key}
                      name={title(tab, t)}
                      finish={(name) => {
                        setRenaming(false);
                        if (name) change(updateTab(workspace, key, () => ({ ...tab, name })));
                        requestAnimationFrame(() =>
                          strip.current?.querySelector<HTMLElement>('[data-tab="device"]')?.focus(),
                        );
                      }}
                    />
                  );
                const sound = browser?.audible && (
                  <button
                    type="button"
                    className={cn(
                      "press relative shrink-0 rounded-sm hover:bg-hover",
                      right && "grid size-4 place-items-center",
                    )}
                    aria-label={
                      browser.muted
                        ? t("Unmute {name}", { name: page || t("Browser") })
                        : t("Mute {name}", { name: page || t("Browser") })
                    }
                    onPointerDown={(event) => event.stopPropagation()}
                    onKeyDown={(event) => event.stopPropagation()}
                    onClick={() => commands.mute(key)}
                  >
                    <Icon name="volume-2" className={right ? "size-3" : "size-3.5"} />
                    {browser.muted && (
                      <span aria-hidden className="absolute inset-x-0 top-1/2 -rotate-45 border-t border-current" />
                    )}
                  </button>
                );
                return (
                  <ContextMenuRoot key={key} label={t("{name} tab", { name: title(tab, t) })} items={items}>
                    <ContextTarget>
                      {(target) => (
                        <div
                          {...target}
                          tabIndex={0}
                          role="tab"
                          data-tab={key}
                          data-key={key}
                          aria-selected={chosen}
                          data-active-tab={index === group.active}
                          data-in-range={(right && selected.has(tab)) || undefined}
                          title={
                            right && tab.kind !== "terminal" ? page || nameOf(tab, place, forgeItems, t) : undefined
                          }
                          onPointerDown={(event) => {
                            // Focusing a partially visible tab scrolls the strip and dismisses its context menu.
                            if (event.button !== 0) {
                              event.preventDefault();
                              return;
                            }
                            // A selected tab may be the start of a drag of the whole range.
                            if (!event.shiftKey && selected.has(tab))
                              return startDrag(key, event, [...selected].map(tabKey), () => activateTab(false));
                            activateTab(event.shiftKey);
                            if (!event.shiftKey) startDrag(key, event);
                          }}
                          onDoubleClick={() => {
                            if (tab.kind === "device") setRenaming(true);
                            if (tab.kind === "files" && preview) commands.keepFile();
                          }}
                          onAuxClick={(event) => {
                            if (event.button !== 1) return;
                            event.preventDefault();
                            commands.close(closeTargets(group, tab, commands.selection, "close"));
                          }}
                          onKeyDown={(event) => {
                            if (event.key !== "Enter" && event.key !== " ") return;
                            event.preventDefault();
                            activateTab(event.shiftKey);
                          }}
                          className={cn(
                            "flex items-center select-none",
                            !right && "h-7 max-w-48 gap-1.5 rounded-md px-2.5 text-[13px]",
                            !right &&
                              (chosen
                                ? "font-medium text-foreground"
                                : "text-muted hover:bg-hover hover:text-foreground"),
                            !right && selected.has(tab) && "bg-foreground/7",
                          )}
                        >
                          {right ? (
                            <TabMark
                              tab={tab}
                              thread={place(tab)?.id}
                              path={path}
                              name={page || nameOf(tab, place, forgeItems, t)}
                              turn={commands.turn(tab)}
                              close={() => commands.close([tab])}
                            />
                          ) : (
                            <Icon className="size-3.5" name={tabIcons[tab.kind]} />
                          )}
                          {right && sound}
                          <SessionHover session={tab.kind === "chat" || tab.kind === "lane" ? place(tab) : undefined}>
                            <span
                              className={cn(
                                "truncate",
                                right &&
                                  ((tab.kind === "file" && tab.preview) || (tab.kind === "files" && preview)) &&
                                  "italic",
                              )}
                            >
                              {page || <TabLabel tab={tab} place={place} dot={!right} />}
                            </span>
                          </SessionHover>
                          {!right && sound}
                        </div>
                      )}
                    </ContextTarget>
                    <ContextMenuPanel />
                  </ContextMenuRoot>
                );
              })}
            {!right && session && (shown?.kind === "lane" || shown?.kind === "terminal") && (
              <span data-subtitle={group.id} title={session.cwd} className="ml-auto truncate px-2 text-xs text-muted">
                {session.branch ?? session.folder}
              </span>
            )}
          </div>
        </TabStrip>
        {shown?.kind === "lane" && !right && (
          <DropdownMenuRoot>
            <DropdownMenuTrigger
              aria-label={t("New tab")}
              label={t("New tab")}
              className="me-1 w-8 justify-center border-0 bg-transparent p-0"
            >
              <Icon name="plus" className="size-4" />
            </DropdownMenuTrigger>
            <DropdownMenuPanel
              items={[
                {
                  label: t("New thread"),
                  onSelect: () => commands.newTab("ade::NewSession", shown.session),
                },
                {
                  label: t("New terminal"),
                  onSelect: () => commands.newTab("terminal::NewTerminal", shown.session),
                },
                {
                  label: t("Files"),
                  onSelect: () => commands.newTab("ade::ShowFiles", shown.session),
                },
                {
                  label: t("Browser"),
                  onSelect: () => commands.newTab("ade::OpenBrowser", shown.session),
                },
              ]}
            />
          </DropdownMenuRoot>
        )}
        {rightHeader && panelControls}
      </div>
      <div
        data-slot={group.id}
        className={cn(
          "flex min-h-0 flex-1 flex-col justify-center overflow-y-auto bg-background",
          right ? "bg-background" : "bg-surface-raised",
        )}
      >
        {!shown && (emptyPanel ?? <p className="p-4 text-sm text-secondary">{t("Drop a tab here.")}</p>)}
      </div>
    </section>
  );
}

/** Inline device titles commit on blur or Enter. Escape leaves the previous name intact. */
function RenameDevice({ name, finish }: { name: string; finish: (name?: string) => void }) {
  const t = useTranslation();
  const done = useRef(false);
  const input = useRef<HTMLInputElement>(null);
  useLayoutEffect(() => {
    const frame = requestAnimationFrame(() => {
      input.current?.focus();
      input.current?.select();
    });
    return () => cancelAnimationFrame(frame);
  }, []);
  const commit = (value?: string) => {
    if (done.current) return;
    done.current = true;
    finish(value?.trim() || undefined);
  };
  return (
    <Input
      ref={input}
      label={t("Device tab name")}
      hideLabel
      className="h-7 w-40 text-[13px]"
      defaultValue={name}
      maxLength={120}
      onBlur={(event) => commit(event.currentTarget.value)}
      onKeyDown={(event) => {
        if (event.nativeEvent.isComposing || (event.key !== "Enter" && event.key !== "Escape")) return;
        event.stopPropagation();
        event.preventDefault();
        commit(event.key === "Enter" ? event.currentTarget.value : undefined);
      }}
    />
  );
}

/** Keep the shell alive until confirmation. */
export function CloseTerminalDialog({
  finish,
  terminals,
}: {
  finish: (confirmed: boolean) => void;
  terminals: string[];
}) {
  const t = useTranslation();
  const keep = useRef<HTMLButtonElement>(null);
  const count = terminals.length;
  const labels = terminals.map((terminal) => terminalLabel(terminal, t));
  return (
    <Dialog open onOpenChange={(visible) => !visible && finish(false)}>
      <DialogPopup className="w-96 max-w-[94vw]" initialFocus={() => keep.current}>
        <DialogHeader
          title={
            count > 1
              ? t("Close {count} terminals?", { count })
              : t('Close terminal "{label}"?', { label: labels[0] ?? "" })
          }
          description={
            count > 1
              ? t("This stops their running processes and clears their histories: {labels}.", {
                  labels: labels.map((label) => `"${label}"`).join(", "),
                })
              : t("This stops the running process and clears its history.")
          }
        />
        <DialogBody className="flex justify-end gap-2">
          <Button ref={keep} variant="secondary" onClick={() => finish(false)}>
            {t("Cancel")}
          </Button>
          <Button variant="danger" onClick={() => finish(true)}>
            {t("Confirm")}
          </Button>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

/** The group the keyboard is in: the one holding the focused tab or its content, else the chat's. */
export function focusedGroup(workspace: Workspace) {
  const at = document.activeElement;
  const key = at?.closest<HTMLElement>("[data-tab-content]")?.dataset.tabContent;
  const id = key ? groupOf(workspace, key)?.group.id : at?.closest<HTMLElement>("[data-group]")?.dataset.group;
  return id ?? groupOf(workspace, "chat")?.group.id;
}

/** Moves the keyboard into tab `key`'s content, or onto the tab itself when its content takes no focus. */
export function focusTab(key: string, frames = 20) {
  const content = document.querySelector<HTMLElement>(`[data-tab-content="${CSS.escape(key)}"]`);
  // A tab that just opened gets its place some frames later, and what is in it once its code is loaded.
  if (
    frames &&
    (!content || content.hidden || !content.querySelector("textarea, [contenteditable=true], input, button"))
  ) {
    requestAnimationFrame(() => focusTab(key, frames - 1));
    return;
  }
  // A text field first (the composer, the shell, the editor), then a button; a hidden file input refuses focus.
  for (const selector of ["textarea, [contenteditable=true], input", "button"]) {
    for (const inner of content?.querySelectorAll<HTMLElement>(selector) ?? []) {
      // A long editor can extend far beyond the viewport. Restoring keyboard
      // focus must not scroll its outer pane to the browser's preferred offset.
      inner.focus({ preventScroll: inner.matches(".cm-content") });
      if (document.activeElement === inner) return;
    }
  }
  document.querySelector<HTMLElement>(`[data-tab="${CSS.escape(key)}"]`)?.focus();
}

const SIDES = ["left", "right", "bottom"] as const;
type Side = (typeof SIDES)[number];

/** A side or bottom dock, sized in pixels by the handle on its inner edge. */
function DockRegion({
  panelWidth,
  maximized,
  turned,
  side,
  dock,
  name,
  resized,
  gone,
  children,
}: {
  panelWidth?: ReturnType<typeof usePanelWidth>;
  maximized: boolean;
  /** There while the panel goes to or from the whole width: called once it is there. */
  turned?: () => void;
  side: Side;
  dock: Dock;
  name?: string;
  resized: (size: number) => void;
  gone: () => void;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (dock.open) return;
    const slide = slideOf(ref.current!, "--shown");
    if (!slide) return gone();
    // Rejects when the dock opens again on its way out.
    slide.finished.then(gone, () => {});
  }, [dock.open]);
  useLayoutEffect(() => {
    if (!turned) return;
    const slide = slideOf(ref.current!, "--wide");
    if (!slide) return turned();
    slide.finished.then(turned, () => {});
  }, [!turned, maximized]);
  const axis = side === "bottom" ? "column" : "row";
  // The handle sits on the inner edge, so a drag toward the center grows the dock.
  const sign = side === "left" ? 1 : -1;
  const right = side === "right";
  const handle =
    !maximized &&
    (right && panelWidth ? (
      !panelWidth.sheet && <PanelDivider key={panelWidth.key} storageKey={panelWidth.key} commit={resized} />
    ) : (
      <Handle
        axis={axis}
        edge={side === "bottom"}
        resized={(delta) => {
          if (side !== "bottom") return resized(Math.max(160, Math.round(dock.size + sign * delta)));
          const [least, most] = bottomLimits(innerHeight, ref.current!.parentElement!.clientHeight);
          const clamp = (size: number) => Math.min(Math.max(size, least), most);
          resized(Math.round(clamp(clamp(dock.size) + sign * delta)));
        }}
      />
    ));

  return (
    <div
      ref={ref}
      data-dock={side}
      inert={!dock.open}
      data-closed={!dock.open || undefined}
      data-wide={maximized || undefined}
      role={right && !panelWidth?.sheet ? "region" : undefined}
      aria-label={panelWidth?.sheet ? undefined : name}
      className={cn("flex min-h-0 min-w-0 flex-none", axis === "row" ? "flex-row" : "flex-col")}
      style={
        maximized
          ? { width: "100%" }
          : right && panelWidth
            ? undefined
            : ({
                "--dock-size":
                  axis === "row" ? `min(${dock.size}px, 48%)` : `min(${Math.max(180, dock.size)}px, ${BOTTOM_MOST})`,
              } as React.CSSProperties)
      }
    >
      {side !== "left" && handle}
      <div className="flex min-h-0 min-w-0 flex-1">{children}</div>
      {side === "left" && handle}
    </div>
  );
}

/** `bottomLimits` as a length, so the window's resize needs no render. */
const BOTTOM_MOST = "max(0px, min(max(75dvh, 180px), 100dvh - var(--title-height) - 160px))";

/** Drag from the displayed width, even if a narrow row is currently clamping
 * the saved size. Update only the layout variable until the gesture commits. */
function PanelDivider({ storageKey, commit }: { storageKey: string; commit: (px: number) => void }) {
  const t = useTranslation();
  type Drag = { x: number; width: number; element: HTMLElement; pointer: number };
  const drag = useRef<Drag | null>(null);
  const divider = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const handle = divider.current!;
    const panel = handle.parentElement!;
    const row = handle.closest<HTMLElement>("[data-panels]")!;
    const measure = () => {
      const width = Math.round(panel.getBoundingClientRect().width);
      handle.setAttribute("aria-valuemax", String(Math.max(width, panelLimit(innerWidth, row.clientWidth))));
      handle.setAttribute("aria-valuenow", String(width));
      handle.setAttribute("aria-valuetext", String(width) + " px");
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(panel);
    observer.observe(row);
    return () => observer.disconnect();
  }, []);
  const cancel = () => {
    drag.current?.element.style.removeProperty("--drag-panel-width");
    drag.current = null;
  };
  useLayoutEffect(() => {
    addEventListener("blur", cancel);
    return () => {
      removeEventListener("blur", cancel);
      cancel();
    };
  }, []);
  const resize = (width: number) => {
    const row = divider.current!.closest<HTMLElement>("[data-panels]")!;
    commitPanelWidth(storageKey, width, softPanelLimit(innerWidth, row.clientWidth));
    commit(width);
  };
  const clamp = (target: HTMLElement, width: number) => {
    const row = target.closest<HTMLElement>("[data-panels]")!;
    return Math.max(MIN_PANEL_WIDTH, Math.min(panelLimit(innerWidth, row.clientWidth), Math.round(width)));
  };
  return (
    <div
      role="separator"
      ref={divider}
      aria-label={t("Resize workspace panel")}
      aria-valuemin={MIN_PANEL_WIDTH}
      aria-valuenow={DEFAULT_PANEL_WIDTH}
      aria-orientation="vertical"
      tabIndex={0}
      className="workspace-divider"
      onDoubleClick={() => resize(DEFAULT_PANEL_WIDTH)}
      onKeyDown={(event) => {
        if (event.key === "Escape" && drag.current) {
          event.stopPropagation();
          cancel();
          return;
        }
        if (!["ArrowLeft", "ArrowRight", "Enter", "Home", "End"].includes(event.key)) return;
        event.preventDefault();
        const width = event.currentTarget.parentElement!.getBoundingClientRect().width;
        const delta = (event.key === "ArrowLeft" ? 1 : -1) * (event.shiftKey ? 1 : 16);
        if (event.key === "Enter") resize(DEFAULT_PANEL_WIDTH);
        else
          resize(
            clamp(
              event.currentTarget,
              event.key === "Home" ? MIN_PANEL_WIDTH : event.key === "End" ? innerWidth : width + delta,
            ),
          );
      }}
      onPointerDown={(event) => {
        if (event.button !== 0 || drag.current) return;
        event.preventDefault();
        event.currentTarget.setPointerCapture(event.pointerId);
        const element = event.currentTarget.closest<HTMLElement>(".window-content")!;
        const width = event.currentTarget.parentElement!.getBoundingClientRect().width;
        drag.current = { x: event.clientX, width, element, pointer: event.pointerId };
      }}
      onPointerMove={(event) => {
        const start = drag.current;
        if (!start || start.pointer !== event.pointerId) return;
        const next = clamp(event.currentTarget, start.width + start.x - event.clientX);
        start.element.style.setProperty("--drag-panel-width", next + "px");
      }}
      onPointerUp={(event) => {
        const start = drag.current;
        if (!start || start.pointer !== event.pointerId) return;
        if (event.clientX !== start.x) resize(clamp(event.currentTarget, start.width + start.x - event.clientX));
        cancel();
      }}
      onPointerCancel={cancel}
      onLostPointerCapture={cancel}
    />
  );
}

/** A divider that reports how far it was dragged since the press, in pixels, and the parent's extent along `axis`. */
function Handle({
  axis,
  edge,
  resized,
}: {
  axis: "row" | "column";
  /** The top of the bottom dock, a plain line. */
  edge?: boolean;
  resized: (delta: number, extent: number) => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const row = axis === "row";
  return (
    <div
      ref={ref}
      role="separator"
      aria-orientation={row ? "vertical" : "horizontal"}
      // The tabs' contents lie over the panes, so its wider grip must lie over them.
      className={cn(
        "relative z-10 flex-none after:absolute",
        row
          ? "w-px cursor-col-resize after:inset-y-0 after:-inset-x-[3px]"
          : "h-px cursor-row-resize after:inset-x-0 after:h-1.5",
        edge ? "bg-foreground/17" : "bg-border/70 transition-colors duration-150 hover:bg-border active:bg-accent/60",
        !row && !edge && "after:-top-[3px]",
      )}
      onPointerDown={(event) => {
        if (event.button !== 0) return;
        event.preventDefault();
        const parent = ref.current!.parentElement!.getBoundingClientRect();
        const extent = row ? parent.width : parent.height;
        const start = row ? event.clientX : event.clientY;
        followPress(
          (move) => resized((row ? move.clientX : move.clientY) - start, extent),
          () => {},
        );
      }}
    />
  );
}

type Turn = "working" | "approval" | "input";
const DOTS = {
  working: msg("Agent working"),
  approval: msg("Needs approval"),
  input: msg("Needs your input"),
} as const;

/** The icon of a tab in the right panel, which turns into the button that closes it under the pointer. */
function TabMark({
  tab,
  thread,
  path,
  name,
  turn,
  close,
}: {
  tab: Tab;
  thread?: string;
  path?: string;
  name: string;
  turn?: Turn;
  close: () => void;
}) {
  const t = useTranslation();
  const working = useTerminalWorking(tab.kind === "terminal" ? tab.terminal : "");
  const dot = working ? "working" : turn;
  const item = useTabItems()[tabKey(tab)];
  const icon = () => {
    if (path) return <FileGlyph name={path} />;
    if (item && "session" in tab) return <ItemMark session={tab.session} item={item} />;
    if (tab.kind === "device") return <DeviceMark thread={thread} />;
    return <Icon className="size-3" name={tabIcons[tab.kind]} />;
  };
  const mark = (
    <span className="inline-flex">
      {icon()}
      {dot && (
        <span role="img" aria-label={t(DOTS[dot])} className={cn("panel-tab-dot", dot !== "working" && "bg-info!")} />
      )}
    </span>
  );
  if (!closable(tab)) return <span className="panel-tab-mark">{mark}</span>;
  return (
    <button
      type="button"
      tabIndex={-1}
      className="panel-tab-mark"
      aria-label={`${t("Close")} ${name}`}
      onPointerDown={(event) => event.stopPropagation()}
      onKeyDown={(event) => event.stopPropagation()}
      onClick={close}
    >
      {mark}
      <Icon name="close" className="panel-tab-close size-3" />
    </button>
  );
}

/** The tabs of the right panel fade where more of them are out of sight, and get buttons that bring those in. */
function TabStrip({
  list,
  panel,
  drags,
  count,
  after,
  children,
}: {
  list: RefObject<HTMLDivElement | null>;
  panel: boolean;
  drags: boolean;
  count: number;
  after: ReactNode;
  children: ReactNode;
}) {
  const t = useTranslation();
  const [hidden, setHidden] = useState({ before: false, after: false });
  useLayoutEffect(() => {
    const strip = list.current;
    if (!panel || !strip) return;
    const measure = () => {
      const before = strip.scrollLeft > 1;
      // Not scrollWidth: it counts tabs and the fill while they slide in from the right.
      const last = strip.lastElementChild as HTMLElement;
      const after = strip.scrollLeft + strip.clientWidth < last.offsetLeft + last.offsetWidth - 1;
      strip.style.setProperty("--before", before ? "1" : "0");
      strip.style.setProperty("--after", after ? "1" : "0");
      setHidden((old) => (old.before === before && old.after === after ? old : { before, after }));
    };
    measure();
    const observer = new ResizeObserver(measure);
    for (const box of [strip, ...strip.children]) observer.observe(box);
    const wheel = (event: WheelEvent) => {
      if (!event.deltaX) strip.scrollLeft += event.deltaY;
    };
    strip.addEventListener("scroll", measure);
    strip.addEventListener("wheel", wheel, { passive: true });
    return () => {
      observer.disconnect();
      strip.removeEventListener("scroll", measure);
      strip.removeEventListener("wheel", wheel);
    };
  }, [list, panel, count]);
  if (!panel) return children;
  const step = (way: 1 | -1) => {
    const strip = list.current!;
    strip.scrollBy({ left: way * Math.max(120, strip.clientWidth * 0.75), behavior: still() ? "auto" : "smooth" });
  };
  const ends = [
    { name: t("Scroll tabs left"), icon: "chevron-left", way: -1, on: hidden.before },
    { name: t("Scroll tabs right"), icon: "chevron-right", way: 1, on: hidden.after },
  ] as const;
  return (
    <div className="panel-strip" data-tauri-drag-region={drags ? "deep" : undefined}>
      {children}
      {after}
      {(hidden.before || hidden.after) && (
        <div role="group" aria-label={t("Scroll panel tabs")} className="flex flex-none items-center gap-0.5">
          {ends.map(({ name, icon, way, on }) => (
            <button
              key={name}
              type="button"
              className="panel-button"
              aria-label={t(name)}
              title={t(name)}
              disabled={!on}
              onClick={() => step(way)}
            >
              <Icon name={icon} className="size-3.5" />
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

function nameOf(tab: Tab, place: Props["place"], items: ReturnType<typeof useTabItems>, t: Translate) {
  const item = items[tabKey(tab)];
  if (item) return `#${item.number}`;
  return tab.kind === "lane" ? (place(tab)?.title ?? t("Thread")) : title(tab, t);
}

function TabLabel({ tab, place, dot }: { tab: Tab; place: Props["place"]; dot: boolean }) {
  const t = useTranslation();
  const file = useContext(OpenFilePath);
  const item = useTabItems()[tabKey(tab)];
  if (tab.kind === "files" && file) return <span title={file}>{file.split("/").at(-1)}</span>;
  if (tab.kind === "lane") return place(tab)?.title ?? t("Thread");
  if (item) return `#${item.number}`;
  if (tab.kind === "terminal") return <TerminalTitle terminal={tab.terminal} initial={place(tab)?.cwd} dot={dot} />;
  return title(tab, t);
}

function TerminalTitle({ terminal, initial, dot }: { terminal: string; initial?: string; dot: boolean }) {
  const t = useTranslation();
  const directory = useTerminalDirectory(terminal) ?? initial;
  const title = useTerminalLabel(terminal);
  const working = useTerminalWorking(terminal);
  return (
    <>
      {dot && working && (
        <span role="img" aria-label={t("Agent working")} className="me-1 inline-block size-2 rounded-full bg-accent" />
      )}
      <span title={directory}>{title}</span>
    </>
  );
}

export function title(tab: Tab, t: Translate = (source) => source) {
  if (tab.kind === "review_diff") return t("Diff");
  if (tab.kind === "pull_request") return t("Pull request");
  if (tab.kind === "linked_items") return t("Linked items");
  if (tab.kind === "device" && tab.name) return tab.name;
  if (tab.kind === "file") return tab.path.split("/").at(-1) || tab.path;
  if (tab.kind === "terminal") return t("Terminal");
  if (tab.kind === "lane") return t("Lane");
  return t(tab.kind[0]!.toUpperCase() + tab.kind.slice(1));
}

function everyTab(workspace: Workspace, maximized: boolean, present: Side[]) {
  const nodes = [workspace.center, workspace.left?.node, workspace.right?.node, workspace.bottom?.node];
  const shownDocks = new Set([workspace.center, ...present.map((side) => workspace[side]?.node)]);
  const closing = new Set(present.map((side) => !workspace[side]?.open && workspace[side]?.node));
  return nodes.flatMap((node) =>
    node
      ? groups(node).flatMap((group) =>
          group.tabs.map((tab, index) => ({
            tab,
            node,
            group: group.id,
            right: node === workspace.right?.node,
            closing: closing.has(node),
            shown:
              (!maximized || node === workspace.right?.node) &&
              shownDocks.has(node) &&
              groups(shownTerminals(node)).includes(group) &&
              index === group.active,
          })),
        )
      : [],
  );
}

/** Where a tab dropped at a point lands: the strip of tabs puts it among them, a group's edges beside it. */
function dropAt(x: number, y: number): Drop | null {
  const element = document
    .elementsFromPoint(x, y)
    .find((element) => element instanceof HTMLElement && (element.dataset.strip || element.dataset.group));
  if (!(element instanceof HTMLElement)) return null;
  if (element.dataset.strip) {
    const tabs = [...element.querySelectorAll<HTMLElement>("[data-tab]")];
    const index = tabs.filter((tab) => tab.getBoundingClientRect().left + tab.offsetWidth / 2 < x).length;
    return {
      group: element.dataset.strip,
      zone: "center",
      index,
      rect: element.closest("[data-group]")!.getBoundingClientRect(),
    };
  }
  const rect = element.getBoundingClientRect();
  const [left, top] = [(x - rect.left) / rect.width, (y - rect.top) / rect.height];
  const edge = Math.min(left, 1 - left, top, 1 - top);
  const zone: Zone =
    edge > 0.25 ? "center" : edge === left ? "left" : edge === 1 - left ? "right" : edge === top ? "top" : "bottom";
  return { group: element.dataset.group!, zone, rect };
}

function previewRect({ zone, rect }: Drop) {
  const half = { width: rect.width / 2, height: rect.height / 2 };
  const box = { left: rect.left, top: rect.top, width: rect.width, height: rect.height };
  if (zone === "left") return { ...box, width: half.width };
  if (zone === "right") return { ...box, left: rect.left + half.width, width: half.width };
  if (zone === "top") return { ...box, height: half.height };
  if (zone === "bottom") return { ...box, top: rect.top + half.height, height: half.height };
  return box;
}

/** Whether the right panel is on its way to or from the whole width, and what ends that. It is there at once when
 * `scope` changed too, as with another thread. */
function useTurning(maximized: boolean, scope: string, moves: boolean) {
  const [before, setBefore] = useState({ maximized, scope });
  const [turning, setTurning] = useState(false);
  if (before.maximized !== maximized || before.scope !== scope) {
    setBefore({ maximized, scope });
    setTurning(before.scope === scope && moves);
  }
  return [turning, () => setTurning(false)] as const;
}

/** The transitions that slide a panel in or out, and to the whole width, as window.css has them. */
type Slide = "--shown" | "--wide";

function slideOf(panel: Element, slide: Slide) {
  return panel
    .getAnimations()
    .find((animation) => animation instanceof CSSTransition && animation.transitionProperty === slide);
}

const isSliding = () =>
  [...document.querySelectorAll(".session-list, [data-dock]")].some(
    (panel) => slideOf(panel, "--shown") ?? slideOf(panel, "--wide"),
  );

// Only the pane placeholders. UI controls elsewhere also have data-slot attributes.
const panesOf = (root: ParentNode) => root.querySelectorAll<HTMLElement>("[data-group] > [data-slot]");

/** How wide a pane was when the slide began, and where the text of the thread in it started. */
type Start = { width: number; text?: number };

// The picture behind an empty thread goes with the edge of the panel, so that one has no column here.
const columnIn = (tab: ParentNode) => tab.querySelector('.chat-body[data-empty="false"] [data-row] > div');

function startOf(pane: HTMLElement): Start {
  const tab = document.querySelector(`[data-pane="${pane.dataset.slot}"]:not([hidden])`);
  return {
    width: pane.getBoundingClientRect().width,
    text: tab ? columnIn(tab)?.getBoundingClientRect().left : undefined,
  };
}

/** Puts the tabs over their panes while a panel slides, past React: rendering every tab took 10 ms of a frame that has
 * 8 at 120 Hz. A thread has the width it ends with from the first frame on, so its text wraps once, and glides from
 * where it was while the panel covers or uncovers it. */
function placeTabs(ends: Record<string, DOMRect>, starts: Record<string, Start>) {
  const cover = document.querySelector("[data-turning] [data-dock=right]");
  const edge = cover?.getBoundingClientRect().left ?? Infinity;
  for (const pane of panesOf(document)) {
    const { left, top, width, height } = pane.getBoundingClientRect();
    const id = pane.dataset.slot!;
    const [start, end] = [starts[id], ends[id]];
    // The tabs lie over the head of the panel that comes over them.
    const covered = cover?.contains(pane) ? 0 : Math.max(0, left + width - edge);
    for (const tab of document.querySelectorAll<HTMLElement>(`[data-pane="${id}"]`)) {
      Object.assign(tab.style, { left: left + "px", top: top + "px", width: width + "px", height: height + "px" });
      tab.style.clipPath = covered ? `inset(0 ${covered}px 0 0)` : "";
      const thread = tab.querySelector<HTMLElement>(":scope > [data-thread]");
      if (!thread) continue;
      const column = columnIn(thread);
      if (!column || !start || !end || Math.abs(width - end.width) < 1) {
        thread.style.width = "";
        thread.style.marginLeft = "";
        continue;
      }
      thread.style.width = end.width + "px";
      const inset = column.getBoundingClientRect().left - thread.getBoundingClientRect().left;
      const text = end.left + inset;
      const togo = Math.min(1, Math.abs(width - end.width) / (Math.abs(start.width - end.width) || 1));
      thread.style.marginLeft = text + ((start.text ?? text) - text) * togo - inset - left + "px";
    }
  }
}

/** Where each group's content box is on screen, or where the panel that slides will leave it, measured after each layout
 * and on each resize. `layout` names what changes the panes besides the workspace, as the thread in front does with
 * those of the terminal drawer. */
function useSlots(workspace: Workspace, present: Side[], layout: string) {
  const [slots, setSlots] = useState<Record<string, DOMRect>>({});
  const starts = useRef<Record<string, Start>>({});
  const ends = useRef<Record<string, DOMRect>>({});
  // Before the next picture, and before a native page hears where its tab is.
  useLayoutEffect(() => {
    if (isSliding()) placeTabs(slots, starts.current);
  }, [slots]);
  useLayoutEffect(() => {
    const panes = panesOf(document);
    const measure = () => {
      const next: Record<string, DOMRect> = {};
      const sliding = isSliding();
      if (sliding) {
        // The details card may have come or gone since the last placing, and moved the text.
        placeTabs(ends.current, starts.current);
        starts.current = Object.fromEntries([...panes].map((pane) => [pane.dataset.slot!, startOf(pane)]));
      }
      document.documentElement.toggleAttribute("data-slide-ends", sliding);
      for (const pane of panes) next[pane.dataset.slot!] = pane.getBoundingClientRect();
      document.documentElement.removeAttribute("data-slide-ends");
      ends.current = next;
      for (const thread of document.querySelectorAll<HTMLElement>("[data-pane]:not([hidden]) [data-thread-scroll]")) {
        const width = next[thread.closest<HTMLElement>("[data-pane]")!.dataset.pane!]?.width;
        const box = thread.closest<HTMLElement>("[data-thread]")!;
        if (width && Math.abs(box.offsetWidth - width) >= 1) holdReading(thread);
      }
      setSlots((old) => (same(old, next) ? old : next));
    };
    measure();
    let frame = 0;
    const observer = new ResizeObserver(() => {
      if (!frame) measure();
    });
    for (const pane of panes) observer.observe(pane);
    addEventListener("resize", measure);
    const follow = () => {
      cancelAnimationFrame(frame);
      frame = 0;
      placeTabs(ends.current, starts.current);
      if (!isSliding()) return flushSync(measure);
      frame = requestAnimationFrame(follow);
    };
    const slid = (event: TransitionEvent) => {
      if (event.propertyName !== "--shown" && event.propertyName !== "--wide") return;
      flushSync(measure);
      follow();
    };
    frame = requestAnimationFrame(follow);
    addEventListener("transitionrun", slid);
    return () => {
      cancelAnimationFrame(frame);
      observer.disconnect();
      removeEventListener("resize", measure);
      removeEventListener("transitionrun", slid);
    };
  }, [workspace, present, layout]);
  return slots;
}

function same(a: Record<string, DOMRect>, b: Record<string, DOMRect>) {
  const keys = Object.keys(b);
  if (keys.length !== Object.keys(a).length) return false;
  return keys.every((key) => {
    const [x, y] = [a[key], b[key]!];
    return x && x.left === y.left && x.top === y.top && x.width === y.width && x.height === y.height;
  });
}
