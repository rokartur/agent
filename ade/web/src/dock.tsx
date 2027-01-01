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
  selectedRange,
  tabRange,
  type BrowserViews,
  type TabRange,
  type CloseAction,
} from "./panel-tabs";
import { DropdownMenuPanel, DropdownMenuRoot, DropdownMenuTrigger } from "@rokartur/ui/dropdown-menu";
import { ContextMenuPanel, ContextMenuRoot } from "@rokartur/ui/context-menu";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { motionTokens } from "@rokartur/ui/motion";
import { motion, useReducedMotion } from "motion/react";
import {
  createContext,
  Fragment,
  useContext,
  useId,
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
import { commitPanelWidth, DEFAULT_PANEL_WIDTH, MIN_PANEL_WIDTH, panelLimit, type usePanelWidth } from "./panel-width";
import { followPress, setDockDragging, useDockDragging } from "./dock-dragging";
import { Icon } from "./icon";
import { FileGlyph } from "./file-glyph";
import { useTabItems } from "./forge-tab-item";
import { useTranslation, type Translate } from "./internationalization";
import type { SessionInfo, Tab } from "./ipc";
import {
  activate,
  awayTabs,
  groupOf,
  groups,
  moveTab,
  resize,
  setDock,
  splitTab,
  updateTab,
  tabKey,
  type Dock,
  type Group,
  type Node,
  type Workspace,
  type Zone,
} from "./layout";
import { useTerminalDirectory, useTerminalTitle, useTerminalWorking } from "./terminal-view";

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
  keepFile: () => void;
  copyPath: (tab: Tab, path: string) => void;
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
  popOut: (tab: Tab) => void;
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
  popOut,
  commands,
  content,
}: Props) {
  const [drop, setDrop] = useState<Drop | null>(null);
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
  const slots = useSlots(workspace, maximized, present);
  const tabs = everyTab(workspace, maximized, present);
  // A drag outlives the render it began in, and other tabs may come and go during it.
  const latest = useRef(workspace);
  latest.current = workspace;
  const edit = (next: (workspace: Workspace) => Workspace) => change(next(latest.current));
  const group = tabs.find((item) => item.shown && item.tab.kind === "chat")?.group;
  const chatBounds = group ? slots[group] : undefined;
  useLayoutEffect(() => {
    onChatBounds?.(chatBounds);
  }, [onChatBounds, chatBounds]);

  function startDrag(key: string, event: PointerEvent) {
    const start = { x: event.clientX, y: event.clientY };
    let moved = false;
    let target: Drop | null = null;
    const move = (move: globalThis.PointerEvent) => {
      if (!moved && Math.hypot(move.clientX - start.x, move.clientY - start.y) < 6) return;
      moved = true;
      setDockDragging(true);
      target = dropAt(move.clientX, move.clientY);
      setDrop(target);
    };
    followPress(move, (released) => {
      setDockDragging(false);
      setDrop(null);
      const at = target;
      if (released && at) edit((workspace) => moveTab(workspace, key, at.group, at.zone, at.index));
    });
  }

  const front = workspace.right && groups(workspace.right.node)[0]!;
  const frontTab = front?.tabs[front.active];
  const forgeItems = useTabItems();
  const panelName = t("Workspace panel") + (frontTab ? `: ${nameOf(frontTab, place, forgeItems, t)}` : "");
  const region = (dock: Dock | null, side: Side) =>
    dock &&
    present.includes(side) &&
    (!maximized || side === "right") && (
      <DockRegion
        panelWidth={panelWidth}
        maximized={maximized}
        side={side}
        dock={dock}
        name={side === "right" ? panelName : undefined}
        resized={(size) => edit((workspace) => setDock(workspace, side, { size }))}
        gone={() => setPresent((sides) => sides.filter((other) => other !== side))}
      >
        <NodeView
          panelControls={side === "right" ? panelControls : undefined}
          panelMenu={side === "right" ? panelMenu : undefined}
          emptyPanel={side === "right" ? emptyPanel : undefined}
          node={dock.node}
          {...{ workspace, change, edit, place, popOut, commands, startDrag }}
        />
      </DockRegion>
    );

  return (
    // A backdrop filter on the whole dialog would offset its fixed-position
    // tabs by the title bar's height. Only its foreground may be translucent.
    <div
      ref={root}
      data-panels
      data-modal-backdrop={sheet || undefined}
      className="relative flex min-h-0 min-w-0 flex-1"
      role={sheet ? "dialog" : undefined}
      aria-label={sheet ? panelName : undefined}
      aria-modal={sheet || undefined}
    >
      {sheet && <div className="panel-backdrop" aria-hidden onPointerDown={closeSheet} />}
      {region(workspace.left, "left")}
      <div className="flex min-w-0 flex-1 flex-col" hidden={maximized} inert={sheet}>
        {threadNotice && workspace.center.kind === "group" && !workspace.center.tabs.length ? (
          <div className="flex min-h-0 flex-1 items-center justify-center">{threadNotice}</div>
        ) : (
          <>
            {threadNotice}
            <div className="flex min-h-0 flex-1">
              <NodeView node={workspace.center} {...{ workspace, change, edit, place, popOut, commands, startDrag }} />
            </div>
          </>
        )}
        {region(workspace.bottom, "bottom")}
      </div>
      {region(workspace.right, "right")}
      {tabs.map(({ tab, group, shown, closing, right }) => (
        <div
          key={tabKey(tab)}
          data-tab-content={tabKey(tab)}
          data-pane={group}
          onFocusCapture={() => commands.visit(tabKey(tab))}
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
        </div>
      ))}
      {awayTabs(workspace).map(({ thread, tab }) => (
        <div key={tabKey(tab)} data-tab-content={tabKey(tab)} hidden inert className="fixed overflow-hidden">
          {content(tab, false, thread)}
        </div>
      ))}
      {drop && (
        <div
          aria-hidden
          className="pointer-events-none fixed rounded-md border-2 border-accent bg-accent/15"
          style={previewRect(drop)}
        />
      )}
      {dragging && <div className="fixed inset-0 cursor-grabbing" />}
    </div>
  );
}

type NodeProps = Omit<Props, "content"> & {
  node: Node;
  edit: (next: (workspace: Workspace) => Workspace) => void;
  startDrag: (key: string, event: PointerEvent) => void;
};

function NodeView(props: NodeProps) {
  const { node, edit } = props;
  if (node.kind === "group") return <GroupView {...props} group={node} />;
  const row = node.axis === "row";
  const total = node.sizes.reduce((sum, size) => sum + size, 0);
  return (
    <div data-split={node.id} className={cn("flex min-h-0 min-w-0 flex-1", row ? "flex-row" : "flex-col")}>
      {node.children.map((child, index) => (
        <Fragment key={child.id}>
          {index > 0 && (
            <Handle
              axis={node.axis}
              resized={(delta, extent) => {
                const sizes = [...node.sizes];
                const shares = Math.round((delta / extent) * total);
                const limit = (share: number) => Math.max(total * 0.05, share);
                const before = limit(sizes[index - 1]! + shares);
                const after = limit(sizes[index]! - (before - sizes[index - 1]!));
                sizes[index - 1] = Math.round(before);
                sizes[index] = Math.round(after);
                edit((workspace) => resize(workspace, node.id, sizes));
              }}
            />
          )}
          <div className="flex min-h-0 min-w-0" style={{ flex: `${node.sizes[index]} 1 0` }}>
            <NodeView {...props} node={child} />
          </div>
        </Fragment>
      ))}
    </div>
  );
}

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
}: NodeProps & { group: Group }) {
  const t = useTranslation();
  const threadWindows = useDevicePreferences().threadPopoutWindowsEnabled && platformContext().isDesktop;
  const shown = group.tabs[group.active];
  const strip = useRef<HTMLDivElement>(null);
  const forgeItems = useTabItems();
  const preview = useContext(OpenFilePath);
  const [renaming, setRenaming] = useState(false);
  const reduced = useReducedMotion();
  const light = useId();
  const selected = new Set(selectedRange(group, commands.selection));
  const activeKey = shown && tabKey(shown);
  useLayoutEffect(() => {
    const list = strip.current;
    const active = list?.querySelector<HTMLElement>("[data-active-tab=true]");
    if (!active || !list) return;
    // A native browser reports its title after activation. Keep the whole tab in view as its label grows.
    const reveal = () => {
      if (list.querySelector('[aria-expanded="true"]')) return;
      const item = active.getBoundingClientRect();
      const viewport = list.getBoundingClientRect();
      // The strip fades over 24px at an edge it can scroll past (panel.css). Too narrow for both, it centers the tab.
      const fade = Math.min(24, (viewport.width - item.width) / 2);
      const left = item.left - viewport.left - fade;
      const right = item.right - viewport.right + fade;
      if (left < 0) list.scrollLeft += left;
      else if (right > 0) list.scrollLeft += right;
    };
    reveal();
    const observer = new ResizeObserver(reveal);
    observer.observe(active);
    observer.observe(list);
    return () => observer.disconnect();
  }, [activeKey, group.tabs.length]);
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
        className={cn("flex items-center", right && !rightHeader && "h-10 px-2")}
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
          <motion.div
            ref={strip}
            layoutScroll
            aria-multiselectable="true"
            data-strip={group.id}
            data-inline={inline}
            role="tablist"
            className="flex h-10 min-w-0 flex-1 items-center gap-1 overflow-x-auto border-b border-border-subtle bg-background px-2"
          >
            {!inline &&
              group.tabs.map((tab, index) => {
                const key = tabKey(tab);
                const path = tab.kind === "file" ? tab.path : tab.kind === "files" ? preview : undefined;
                const browser = tab.kind === "browser" ? browserView(commands.browsers, key) : undefined;
                const items: { id: string; label: string; disabled?: boolean; onSelect: () => void }[] = [];
                if (tab.kind === "lane" && place(tab))
                  items.push(
                    {
                      id: "copy-session-id",
                      label: "Copy session ID",
                      onSelect: () => commands.copyId("session", tab.session),
                    },
                    {
                      id: "open-in-main-view",
                      label: "Open in main view",
                      onSelect: () => commands.openMain(tab.session),
                    },
                  );
                if (tab.kind === "terminal")
                  items.push({
                    id: "copy-terminal-id",
                    label: "Copy terminal ID",
                    onSelect: () => commands.copyId("terminal", tab.terminal),
                  });
                if (tab.kind === "files" && preview)
                  items.push({ id: "keep-open", label: t("Keep open"), onSelect: commands.keepFile });
                if (tab.kind === "device")
                  items.push({ id: "rename", label: t("Rename"), onSelect: () => setRenaming(true) });
                if (path)
                  items.push({ id: "copy-path", label: t("Copy path"), onSelect: () => commands.copyPath(tab, path) });
                if (tab.kind === "browser")
                  items.push(
                    { id: "duplicate", label: "Duplicate", onSelect: () => commands.duplicate(key) },
                    {
                      id: "toggle-mute",
                      label: browser?.muted ? "Unmute tab" : "Mute tab",
                      onSelect: () => commands.mute(key),
                    },
                  );
                for (const [side, label] of [
                  ["right", "Split right"],
                  ["bottom", "Split down"],
                ] as const) {
                  items.push({
                    id: "split-" + side,
                    label,
                    disabled: group.tabs.length < 2,
                    onSelect: () => change(splitTab(workspace, key, side)),
                  });
                }
                if ((tab.kind !== "chat" && tab.kind !== "lane") || (threadWindows && place(tab))) {
                  items.push({ id: "pop-out", label: "Pop out", onSelect: () => popOut(tab) });
                }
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
                addClose("close", selected.has(tab) ? "Close selected tabs" : t("Close"));
                addClose("others", "Close others");
                addClose("right", "Close to the right");
                addClose("all", "Close all");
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
                    aria-label={(browser.muted ? "Unmute " : "Mute ") + (browser.title || t("Browser"))}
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
                  <ContextMenuRoot key={key} label={`${title(tab, t)} tab`} items={items}>
                    <ContextTarget>
                      {(target) => (
                        <div
                          {...target}
                          tabIndex={0}
                          role="tab"
                          data-tab={key}
                          aria-selected={chosen}
                          data-active-tab={index === group.active}
                          data-in-range={(right && selected.has(tab)) || undefined}
                          title={
                            right && tab.kind !== "terminal"
                              ? browser?.title || nameOf(tab, place, forgeItems, t)
                              : undefined
                          }
                          onPointerDown={(event) => {
                            // Focusing a partially visible tab scrolls the strip and dismisses its context menu.
                            if (event.button !== 0) {
                              event.preventDefault();
                              return;
                            }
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
                            "relative isolate flex items-center rounded-md select-none",
                            !right && "h-7 max-w-48 gap-1.5 px-2.5 text-xs font-medium",
                            !right && (chosen ? "text-foreground" : "text-muted hover:bg-hover hover:text-foreground"),
                            !right && selected.has(tab) && "bg-selected",
                          )}
                        >
                          {group.active === index && !selected.has(tab) && (
                            <motion.span
                              aria-hidden
                              layoutId={light}
                              layoutDependency={activeKey}
                              transition={reduced ? { duration: 0 } : motionTokens.spring.snappy}
                              // Inline, so Motion keeps the corners round while the fill changes width.
                              style={{ borderRadius: 6 }}
                              className="absolute inset-0 -z-1 bg-selected"
                            />
                          )}
                          {right ? (
                            <TabMark
                              tab={tab}
                              path={path}
                              name={browser?.title || nameOf(tab, place, forgeItems, t)}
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
                              {browser?.title || <TabLabel tab={tab} place={place} dot={!right} />}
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
          </motion.div>
        </TabStrip>
        {shown?.kind === "lane" && !right && (
          <DropdownMenuRoot>
            <DropdownMenuTrigger
              aria-label={t("New tab")}
              label={t("New tab")}
              className="me-1 size-7 min-h-0! justify-center border-0 bg-transparent p-0 text-secondary shadow-none hover:bg-hover hover:text-foreground"
            >
              <Icon name="plus" className="size-4" />
            </DropdownMenuTrigger>
            <DropdownMenuPanel
              items={[
                {
                  label: t("New session"),
                  onSelect: () => commands.newTab("ade::NewSession", shown.session),
                },
                {
                  label: "New terminal",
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
      <div data-slot={group.id} className="flex min-h-0 flex-1 flex-col justify-center overflow-y-auto bg-background">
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
      className="min-h-control-sm! w-40 px-2 text-xs"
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
export function CloseTerminalDialog({ finish, count = 1 }: { finish: (confirmed: boolean) => void; count?: number }) {
  const t = useTranslation();
  const keep = useRef<HTMLButtonElement>(null);
  return (
    <Dialog open onOpenChange={(visible) => !visible && finish(false)}>
      <DialogPopup size="sm" initialFocus={() => keep.current}>
        <DialogHeader
          title={count > 1 ? t("Close {count} tabs?", { count }) : t("Close this terminal?")}
          description={
            count > 1
              ? "Closing these tabs stops their running terminal programs."
              : "Closing the terminal stops its running program."
          }
        />
        <DialogBody className="flex justify-end gap-2">
          <Button ref={keep} variant="secondary" onClick={() => finish(false)}>
            {t("Keep open")}
          </Button>
          <Button variant="danger-solid" onClick={() => finish(true)}>
            {count > 1 ? t("Close tabs") : t("Close terminal")}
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
  side,
  dock,
  name,
  resized,
  gone,
  children,
}: {
  panelWidth?: ReturnType<typeof usePanelWidth>;
  maximized: boolean;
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
    const slide = slideOf(ref.current!);
    if (!slide) return gone();
    // Rejects when the dock opens again on its way out.
    slide.finished.then(gone, () => {});
  }, [dock.open]);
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
    commitPanelWidth(storageKey, width);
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
function Handle({ axis, resized }: { axis: "row" | "column"; resized: (delta: number, extent: number) => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const row = axis === "row";
  return (
    <div
      ref={ref}
      role="separator"
      aria-orientation={row ? "vertical" : "horizontal"}
      className={cn(
        "flex-none bg-border-subtle hover:bg-accent",
        row ? "w-px cursor-col-resize px-px" : "h-px cursor-row-resize py-px",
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
const DOTS = { working: "Agent working", approval: "Needs approval", input: "Needs your input" } as const;

/** The icon of a tab in the right panel, which turns into the button that closes it under the pointer. */
function TabMark({
  tab,
  path,
  name,
  turn,
  close,
}: {
  tab: Tab;
  path?: string;
  name: string;
  turn?: Turn;
  close: () => void;
}) {
  const t = useTranslation();
  const working = useTerminalWorking(tab.kind === "terminal" ? tab.terminal : "");
  const dot = working ? "working" : turn;
  const item = useTabItems()[tabKey(tab)];
  const icon = item ? (item.kind === "issues" ? "circle-dot" : "git-pull-request") : tabIcons[tab.kind];
  const mark = (
    <span className="inline-flex">
      {path ? <FileGlyph name={path} /> : <Icon className="size-3" name={icon} />}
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
      const after = strip.scrollLeft < strip.scrollWidth - strip.clientWidth - 1;
      strip.style.setProperty("--before", before ? "1" : "0");
      strip.style.setProperty("--after", after ? "1" : "0");
      setHidden((old) => (old.before === before && old.after === after ? old : { before, after }));
    };
    measure();
    const observer = new ResizeObserver(measure);
    for (const box of [strip, ...strip.children]) observer.observe(box);
    strip.addEventListener("scroll", measure);
    return () => {
      observer.disconnect();
      strip.removeEventListener("scroll", measure);
    };
  }, [list, panel, count]);
  if (!panel) return children;
  const step = (way: 1 | -1) => {
    const strip = list.current!;
    strip.scrollLeft += way * Math.max(120, strip.clientWidth * 0.75);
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
            <Button
              key={name}
              variant="ghost"
              size="icon-xs"
              className="panel-button"
              aria-label={t(name)}
              title={t(name)}
              disabled={!on}
              onClick={() => step(way)}
            >
              <Icon name={icon} />
            </Button>
          ))}
        </div>
      )}
    </div>
  );
}

function nameOf(tab: Tab, place: Props["place"], items: ReturnType<typeof useTabItems>, t: Translate) {
  const item = items[tabKey(tab)];
  if (item) return `#${item.number}`;
  return tab.kind === "lane" ? (place(tab)?.title ?? t("Session")) : title(tab, t);
}

function TabLabel({ tab, place, dot }: { tab: Tab; place: Props["place"]; dot: boolean }) {
  const t = useTranslation();
  const file = useContext(OpenFilePath);
  const item = useTabItems()[tabKey(tab)];
  if (tab.kind === "files" && file) return <span title={file}>{file.split("/").at(-1)}</span>;
  if (tab.kind === "lane") return place(tab)?.title ?? t("Session");
  if (item) return `#${item.number}`;
  if (tab.kind === "terminal") return <TerminalTitle terminal={tab.terminal} initial={place(tab)?.cwd} dot={dot} />;
  return title(tab, t);
}

function TerminalTitle({ terminal, initial, dot }: { terminal: string; initial?: string; dot: boolean }) {
  const t = useTranslation();
  const directory = useTerminalDirectory(terminal) ?? initial;
  const title = useTerminalTitle(terminal) || t("Terminal");
  const working = useTerminalWorking(terminal);
  return (
    <>
      {dot && working && (
        <span
          role="img"
          aria-label={t("Agent working")}
          className="me-1 inline-block size-2 rounded-full bg-current text-accent glow"
        />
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
            group: group.id,
            right: node === workspace.right?.node,
            closing: closing.has(node),
            shown: (!maximized || node === workspace.right?.node) && shownDocks.has(node) && index === group.active,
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

/** The transition that slides a panel in or out, as window.css has it. */
function slideOf(panel: Element) {
  return panel
    .getAnimations()
    .find((animation) => animation instanceof CSSTransition && animation.transitionProperty === "--shown");
}

/** Each group's content box on screen, measured after each layout, on each resize and in each frame a panel slides. */
function useSlots(workspace: Workspace, maximized: boolean, present: Side[]) {
  const [slots, setSlots] = useState<Record<string, DOMRect>>({});
  useLayoutEffect(() => {
    // Measure only the pane placeholders. UI controls elsewhere also have data-slot attributes.
    const panes = document.querySelectorAll<HTMLElement>("[data-group] > [data-slot]");
    const measure = () => {
      const next: Record<string, DOMRect> = {};
      for (const pane of panes) next[pane.dataset.slot!] = pane.getBoundingClientRect();
      setSlots((old) => (same(old, next) ? old : next));
    };
    measure();
    let frame = 0;
    const observer = new ResizeObserver(() => {
      if (!frame) measure();
    });
    for (const pane of panes) observer.observe(pane);
    addEventListener("resize", measure);
    // While a panel slides, past React: rendering every tab took 10 ms of a frame that has 8 at 120 Hz.
    const follow = () => {
      cancelAnimationFrame(frame);
      frame = 0;
      const panels = document.querySelectorAll(".session-list, [data-dock]");
      if (![...panels].some(slideOf)) return flushSync(measure);
      for (const pane of panes) {
        const { left, top, width, height } = pane.getBoundingClientRect();
        for (const tab of document.querySelectorAll<HTMLElement>(`[data-pane="${pane.dataset.slot}"]`))
          Object.assign(tab.style, { left: left + "px", top: top + "px", width: width + "px", height: height + "px" });
      }
      frame = requestAnimationFrame(follow);
    };
    const slid = (event: TransitionEvent) => event.propertyName === "--shown" && follow();
    frame = requestAnimationFrame(follow);
    addEventListener("transitionrun", slid);
    return () => {
      cancelAnimationFrame(frame);
      observer.disconnect();
      removeEventListener("resize", measure);
      removeEventListener("transitionrun", slid);
    };
  }, [workspace, maximized, present]);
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
