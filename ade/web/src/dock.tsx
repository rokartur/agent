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
import {
  createContext,
  Fragment,
  useContext,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type PointerEvent,
} from "react";
import { flushSync } from "react-dom";
import { ContextTarget } from "./context-target";
import { useHotkey } from "@tanstack/react-hotkeys";
import { commitPanelWidth, DEFAULT_PANEL_WIDTH, MIN_PANEL_WIDTH, panelLimit, type usePanelWidth } from "./panel-width";
import { Icon } from "./icon";
import type { SessionInfo, Tab } from "./ipc";
import {
  activate,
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
  content: (tab: Tab, visible: boolean) => ReactNode;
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
  const [dragging, setDragging] = useState<string | null>(null);
  const root = useRef<HTMLDivElement>(null);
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
      if (!moved && Math.hypot(move.clientX - start.x, move.clientY - start.y) < 4) return;
      moved = true;
      setDragging(key);
      target = dropAt(move.clientX, move.clientY);
      setDrop(target);
    };
    const up = () => {
      removeEventListener("pointermove", move);
      removeEventListener("pointerup", up);
      setDragging(null);
      setDrop(null);
      if (target) change(moveTab(workspace, key, target.group, target.zone, target.index));
    };
    addEventListener("pointermove", move);
    addEventListener("pointerup", up);
  }

  const region = (dock: Dock | null, side: Side) =>
    dock &&
    present.includes(side) &&
    (!maximized || side === "right") && (
      <DockRegion
        panelWidth={panelWidth}
        maximized={maximized}
        side={side}
        dock={dock}
        resized={(size) => change(setDock(workspace, side, { size }))}
        gone={() => setPresent((sides) => sides.filter((other) => other !== side))}
      >
        <NodeView
          panelControls={side === "right" ? panelControls : undefined}
          panelMenu={side === "right" ? panelMenu : undefined}
          emptyPanel={side === "right" ? emptyPanel : undefined}
          node={dock.node}
          {...{ workspace, change, place, popOut, commands, startDrag }}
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
      aria-label={sheet ? "Workspace panel" : undefined}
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
              <NodeView node={workspace.center} {...{ workspace, change, place, popOut, commands, startDrag }} />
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

type NodeProps = Omit<Props, "content"> & { node: Node; startDrag: (key: string, event: PointerEvent) => void };

function NodeView(props: NodeProps) {
  const { node, workspace, change } = props;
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
                change(resize(workspace, node.id, sizes));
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
  device: "cpu",
  chat: "message-circle",
  lane: "message-circle",
  terminal: "square-terminal",
  diff: "git-branch",
  review_diff: "git-branch",
  pull_request: "git-pull-request",
  linked_items: "external-link",
  subagents: "bot",
  files: "folder",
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
  const threadWindows = useDevicePreferences().threadPopoutWindowsEnabled && platformContext().isDesktop;
  const shown = group.tabs[group.active];
  const strip = useRef<HTMLDivElement>(null);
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
      const item = active.getBoundingClientRect();
      const viewport = list.getBoundingClientRect();
      if (item.left < viewport.left) list.scrollLeft += item.left - viewport.left;
      else if (item.right > viewport.right) list.scrollLeft += item.right - viewport.right;
    };
    reveal();
    const observer = new ResizeObserver(reveal);
    observer.observe(active);
    observer.observe(list);
    return () => observer.disconnect();
  }, [activeKey, group.tabs.length]);
  const rightHeader = workspace.right && groups(workspace.right.node)[0] === group;
  const inline =
    group === workspace.center && group.tabs.length === 1 && shown?.kind === "chat" && !workspace.left?.open;
  const session = shown && place(shown);
  return (
    <section
      data-group={group.id}
      aria-label={shown?.kind === "device" ? "Device tabs" : shown ? title(shown) : "Empty pane"}
      className="flex min-h-0 min-w-0 flex-1 flex-col border-border-subtle"
    >
      <div className="flex items-center" data-panel-header={rightHeader || undefined}>
        <div
          ref={strip}
          aria-multiselectable="true"
          data-strip={group.id}
          data-inline={inline}
          role="tablist"
          className="flex h-10 min-w-0 flex-1 items-center gap-1 overflow-x-auto border-b border-border-subtle bg-surface-raised px-2"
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
                items.push({ id: "keep-open", label: "Keep open", onSelect: commands.keepFile });
              if (tab.kind === "device")
                items.push({ id: "rename", label: "Rename", onSelect: () => setRenaming(true) });
              if (path)
                items.push({ id: "copy-path", label: "Copy path", onSelect: () => commands.copyPath(tab, path) });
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
              addClose("close", selected.has(tab) ? "Close selected tabs" : "Close");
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
                    name={title(tab)}
                    finish={(name) => {
                      setRenaming(false);
                      if (name) change(updateTab(workspace, key, () => ({ ...tab, name })));
                      requestAnimationFrame(() =>
                        strip.current?.querySelector<HTMLElement>('[data-tab="device"]')?.focus(),
                      );
                    }}
                  />
                );
              return (
                <ContextMenuRoot key={key} label={`${title(tab)} tab`} items={items}>
                  <ContextTarget>
                    {(target) => (
                      <div
                        {...target}
                        tabIndex={0}
                        role="tab"
                        data-tab={key}
                        aria-selected={chosen}
                        data-active-tab={index === group.active}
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
                          "flex h-7 max-w-48 items-center gap-1.5 rounded-md px-2.5 text-[13px] select-none",
                          chosen
                            ? "bg-foreground/7 font-medium text-foreground"
                            : "text-secondary hover:text-foreground",
                        )}
                      >
                        <Icon className="size-3.5" name={tabIcons[tab.kind]} />
                        <SessionHover session={tab.kind === "chat" || tab.kind === "lane" ? place(tab) : undefined}>
                          <span className="truncate">{browser?.title || <TabLabel tab={tab} place={place} />}</span>
                        </SessionHover>
                        {browser?.audible && (
                          <button
                            type="button"
                            className="relative shrink-0 rounded-sm hover:bg-foreground/10"
                            aria-label={(browser.muted ? "Unmute " : "Mute ") + (browser.title || "Browser")}
                            onPointerDown={(event) => event.stopPropagation()}
                            onKeyDown={(event) => event.stopPropagation()}
                            onClick={() => commands.mute(key)}
                          >
                            <Icon name="volume-2" className="size-3.5" />
                            {browser.muted && (
                              <span
                                aria-hidden
                                className="absolute inset-x-0 top-1/2 -rotate-45 border-t border-current"
                              />
                            )}
                          </button>
                        )}
                      </div>
                    )}
                  </ContextTarget>
                  <ContextMenuPanel />
                </ContextMenuRoot>
              );
            })}
          {session && (shown?.kind === "lane" || shown?.kind === "terminal") && (
            <span data-subtitle={group.id} title={session.cwd} className="ml-auto truncate px-2 text-xs text-muted">
              {session.branch ?? session.folder}
            </span>
          )}
        </div>
        {shown?.kind === "lane" && !rightHeader && (
          <DropdownMenuRoot>
            <DropdownMenuTrigger aria-label="New tab" label="New tab" className="me-1 border-0 bg-transparent p-1.5">
              <Icon name="plus" className="size-4" />
            </DropdownMenuTrigger>
            <DropdownMenuPanel
              items={[
                {
                  label: "New session",
                  onSelect: () => commands.newTab("ade::NewSession", shown.session),
                },
                {
                  label: "New terminal",
                  onSelect: () => commands.newTab("terminal::NewTerminal", shown.session),
                },
                {
                  label: "Files",
                  onSelect: () => commands.newTab("ade::ShowFiles", shown.session),
                },
                {
                  label: "Browser",
                  onSelect: () => commands.newTab("ade::OpenBrowser", shown.session),
                },
              ]}
            />
          </DropdownMenuRoot>
        )}
        {rightHeader && panelMenu}
        {rightHeader && panelControls}
      </div>
      <div
        data-slot={group.id}
        className="flex min-h-0 flex-1 flex-col justify-center overflow-y-auto bg-surface-raised"
      >
        {!shown && (emptyPanel ?? <p className="p-4 text-sm text-secondary">Drop a tab here.</p>)}
      </div>
    </section>
  );
}

/** Inline device titles commit on blur or Enter. Escape leaves the previous name intact. */
function RenameDevice({ name, finish }: { name: string; finish: (name?: string) => void }) {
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
      label="Device tab name"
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

/** Keep the shell alive until confirmation. Native dialogs retained memory in repeated macOS CEF runs. */
export function CloseTerminalDialog({ finish, count = 1 }: { finish: (confirmed: boolean) => void; count?: number }) {
  const keep = useRef<HTMLButtonElement>(null);
  return (
    <Dialog open onOpenChange={(visible) => !visible && finish(false)}>
      <DialogPopup className="w-96 max-w-[94vw]" initialFocus={() => keep.current}>
        <DialogHeader
          title={count > 1 ? "Close " + count + " tabs?" : "Close this terminal?"}
          description={
            count > 1
              ? "Closing these tabs stops their running terminal programs."
              : "Closing the terminal stops its running program."
          }
        />
        <DialogBody className="flex justify-end gap-2">
          <Button ref={keep} variant="secondary" onClick={() => finish(false)}>
            Keep open
          </Button>
          <Button variant="danger" onClick={() => finish(true)}>
            {count > 1 ? "Close tabs" : "Close terminal"}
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
export function focusTab(key: string) {
  const content = document.querySelector(`[data-tab-content="${CSS.escape(key)}"]`);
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
  resized,
  gone,
  children,
}: {
  panelWidth?: ReturnType<typeof usePanelWidth>;
  maximized: boolean;
  side: Side;
  dock: Dock;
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
      <Handle axis={axis} resized={(delta) => resized(Math.max(160, Math.round(dock.size + sign * delta)))} />
    ));

  return (
    <div
      ref={ref}
      data-dock={side}
      inert={!dock.open}
      role={right && !panelWidth?.sheet ? "region" : undefined}
      aria-label={right && !panelWidth?.sheet ? "Workspace panel" : undefined}
      className={cn("flex min-h-0 min-w-0 flex-none", axis === "row" ? "flex-row" : "flex-col")}
      style={
        maximized
          ? { width: "100%" }
          : right && panelWidth
            ? undefined
            : ({
                "--dock-size": `min(${dock.size}px, ${axis === "row" ? "48%" : "0.65 * (100dvh - var(--title-height))"})`,
              } as React.CSSProperties)
      }
    >
      {side !== "left" && handle}
      <div className="flex min-h-0 min-w-0 flex-1">{children}</div>
      {side === "left" && handle}
    </div>
  );
}

/** Drag from the displayed width, even if a narrow row is currently clamping
 * the saved size. Update only the layout variable until the gesture commits. */
function PanelDivider({ storageKey, commit }: { storageKey: string; commit: (px: number) => void }) {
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
  useLayoutEffect(() => cancel, []);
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
      aria-label="Resize workspace panel"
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

/** A divider that reports how far it was dragged, in pixels, and the parent's extent along `axis`. */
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
        event.preventDefault();
        const parent = ref.current!.parentElement!.getBoundingClientRect();
        const extent = row ? parent.width : parent.height;
        let last = row ? event.clientX : event.clientY;
        const move = (move: globalThis.PointerEvent) => {
          const at = row ? move.clientX : move.clientY;
          resized(at - last, extent);
          last = at;
        };
        const up = () => {
          removeEventListener("pointermove", move);
          removeEventListener("pointerup", up);
        };
        addEventListener("pointermove", move);
        addEventListener("pointerup", up);
      }}
    />
  );
}

function TabLabel({ tab, place }: { tab: Tab; place: (tab: Tab) => SessionInfo | undefined }) {
  const file = useContext(OpenFilePath);
  if (tab.kind === "files" && file) return <span title={file}>{file.split("/").at(-1)}</span>;
  if (tab.kind === "lane") return place(tab)?.title ?? "Session";
  if (tab.kind === "terminal") return <TerminalTitle terminal={tab.terminal} initial={place(tab)?.cwd} />;
  return title(tab);
}

function TerminalTitle({ terminal, initial }: { terminal: string; initial?: string }) {
  const directory = useTerminalDirectory(terminal) ?? initial;
  const title = useTerminalTitle(terminal) || "Terminal";
  const working = useTerminalWorking(terminal);
  return (
    <>
      {working && (
        <span role="img" aria-label="Agent working" className="me-1 inline-block size-2 rounded-full bg-accent" />
      )}
      <span title={directory}>{title}</span>
    </>
  );
}

export function title(tab: Tab) {
  if (tab.kind === "review_diff") return "Diff";
  if (tab.kind === "pull_request") return "Pull request";
  if (tab.kind === "linked_items") return "Linked items";
  if (tab.kind === "device" && tab.name) return tab.name;
  if (tab.kind === "file") return tab.path.split("/").at(-1) || tab.path;
  if (tab.kind === "terminal") return "Terminal";
  if (tab.kind === "lane") return "Lane";
  return tab.kind[0]!.toUpperCase() + tab.kind.slice(1);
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
