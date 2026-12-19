import { ContextTarget } from "./context-target";
// The window's panes: splits with handles to resize them, groups of tabs, docks on three sides. A tab's content lives in
// one layer over the panes and is placed over its group, so a hidden or moved tab keeps its state.
import { cn } from "cn";
import { ContextMenuPanel, ContextMenuRoot } from "@rokartur/ui/context-menu";
import { Fragment, useEffect, useLayoutEffect, useRef, useState, type ReactNode, type PointerEvent } from "react";
import type { SessionInfo, Tab } from "./ipc";
import {
  activate,
  groupOf,
  groups,
  moveTab,
  removeTab,
  resize,
  setDock,
  splitTab,
  tabKey,
  type Dock,
  type Group,
  type Node,
  type Workspace,
  type Zone,
} from "./layout";
import { terminalRunning, useTerminalTitle } from "./terminal-view";

type Props = {
  workspace: Workspace;
  change: (workspace: Workspace) => void;
  /** The session a tab works in: the chat's for the chat and its panes, its own for a lane. */
  place: (tab: Tab) => SessionInfo | undefined;
  popOut: (tab: Tab) => void;
  content: (tab: Tab, visible: boolean) => ReactNode;
};

type Drop = { group: string; zone: Zone; index?: number; rect: DOMRect };

export function DockView({ workspace, change, place, popOut, content }: Props) {
  const [drop, setDrop] = useState<Drop | null>(null);
  const [dragging, setDragging] = useState<string | null>(null);
  const slots = useSlots(workspace);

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

  const region = (dock: Dock | null, side: "left" | "right" | "bottom") =>
    dock?.open && (
      <DockRegion side={side} dock={dock} resized={(size) => change(setDock(workspace, side, { size }))}>
        <NodeView node={dock.node} {...{ workspace, change, place, popOut, startDrag }} />
      </DockRegion>
    );

  return (
    <div className="relative flex min-h-0 min-w-0 flex-1">
      {region(workspace.left, "left")}
      <div className="flex min-w-0 flex-1 flex-col">
        <div className="flex min-h-0 flex-1">
          <NodeView node={workspace.center} {...{ workspace, change, place, popOut, startDrag }} />
        </div>
        {region(workspace.bottom, "bottom")}
      </div>
      {region(workspace.right, "right")}
      {everyTab(workspace).map(({ tab, group, shown }) => (
        <div
          key={tabKey(tab)}
          data-tab-content={tabKey(tab)}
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

function GroupView({ group, workspace, change, place, popOut, startDrag }: NodeProps & { group: Group }) {
  const shown = group.tabs[group.active];
  const close = (tab: Tab) => {
    if (confirmClose(tab)) change(removeTab(workspace, tabKey(tab)));
  };
  const session = shown && place(shown);
  return (
    <section
      data-group={group.id}
      aria-label={shown ? title(shown) : "Empty pane"}
      className="flex min-h-0 min-w-0 flex-1 flex-col border-border-subtle"
    >
      <div data-strip={group.id} role="tablist" className="flex h-8 flex-none items-end gap-0.5 overflow-x-auto px-1.5">
        {group.tabs.map((tab, index) => {
          const key = tabKey(tab);
          const items = [
            {
              id: "split-right",
              label: "Split right",
              disabled: group.tabs.length < 2,
              onSelect: () => change(splitTab(workspace, key, "right")),
            },
            {
              id: "split-down",
              label: "Split down",
              disabled: group.tabs.length < 2,
              onSelect: () => change(splitTab(workspace, key, "bottom")),
            },
            { id: "pop-out", label: "Pop out", onSelect: () => popOut(tab) },
          ];
          if (closable(tab)) items.push({ id: "close", label: "Close", onSelect: () => close(tab) });
          return (
            <ContextMenuRoot key={key} label={`${title(tab)} tab`} items={items}>
              <ContextTarget>
                {(target) => (
                  <div
                    {...target}
                    tabIndex={0}
                    role="tab"
                    data-tab={key}
                    aria-selected={index === group.active}
                    onPointerDown={(event) => {
                      if (event.button !== 0) return;
                      change(activate(workspace, group.id, index));
                      startDrag(key, event);
                    }}
                    onKeyDown={(event) => {
                      if (event.key !== "Enter" && event.key !== " ") return;
                      event.preventDefault();
                      change(activate(workspace, group.id, index));
                    }}
                    className={cn(
                      "h-7 max-w-48 truncate rounded-t-md px-2.5 text-sm select-none",
                      index === group.active
                        ? "bg-surface-raised text-foreground"
                        : "text-secondary hover:text-foreground",
                    )}
                  >
                    <TabLabel tab={tab} place={place} />
                  </div>
                )}
              </ContextTarget>
              <ContextMenuPanel />
            </ContextMenuRoot>
          );
        })}
      </div>
      {session && (
        <p data-subtitle={group.id} title={session.cwd} className="flex-none truncate px-3 pb-1 text-xs text-secondary">
          {session.branch ? `${session.folder} · ${session.branch}` : session.folder}
        </p>
      )}
      <div data-slot={group.id} className="min-h-0 flex-1 bg-surface-raised">
        {!shown && <p className="p-4 text-sm text-secondary">Drop a tab here.</p>}
      </div>
    </section>
  );
}

/** Terminals and lanes close; the chat, diff, files and overview tabs only move. */
export function closable(tab: Tab) {
  return tab.kind === "terminal" || tab.kind === "lane" || tab.kind === "browser";
}

/** Whether `tab` may close: a terminal whose program runs asks first. */
export function confirmClose(tab: Tab) {
  // shortcut: browser confirm until the dialog of #510.
  return !(
    tab.kind === "terminal" &&
    terminalRunning(tab.terminal) &&
    !confirm("Close this terminal? Its program ends.")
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
      inner.focus();
      if (document.activeElement === inner) return;
    }
  }
  document.querySelector<HTMLElement>(`[data-tab="${CSS.escape(key)}"]`)?.focus();
}

/** A side or bottom dock, sized in pixels by the handle on its inner edge. */
function DockRegion({
  side,
  dock,
  resized,
  children,
}: {
  side: "left" | "right" | "bottom";
  dock: Dock;
  resized: (size: number) => void;
  children: ReactNode;
}) {
  const axis = side === "bottom" ? "column" : "row";
  // The handle sits on the inner edge, so a drag toward the center grows the dock.
  const sign = side === "left" ? 1 : -1;
  const handle = (
    <Handle axis={axis} resized={(delta) => resized(Math.max(160, Math.round(dock.size + sign * delta)))} />
  );
  return (
    <div
      data-dock={side}
      className={cn("flex min-h-0 min-w-0 flex-none", axis === "row" ? "flex-row" : "flex-col")}
      style={axis === "row" ? { width: dock.size } : { height: dock.size }}
    >
      {side !== "left" && handle}
      <div className="flex min-h-0 min-w-0 flex-1">{children}</div>
      {side === "left" && handle}
    </div>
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
        const start = row ? event.clientX : event.clientY;
        event.currentTarget.setPointerCapture(event.pointerId);
        const move = (move: globalThis.PointerEvent) => {
          const at = row ? move.clientX : move.clientY;
          resized(at - start, extent);
        };
        const up = () => {
          removeEventListener("pointermove", move);
          removeEventListener("pointerup", up);
          removeEventListener("pointercancel", up);
        };
        addEventListener("pointermove", move);
        addEventListener("pointerup", up);
        addEventListener("pointercancel", up);
      }}
    />
  );
}

function TabLabel({ tab, place }: { tab: Tab; place: (tab: Tab) => SessionInfo | undefined }) {
  if (tab.kind === "lane") return place(tab)?.title ?? "Session";
  if (tab.kind === "terminal") return <TerminalTitle terminal={tab.terminal} />;
  return title(tab);
}

function TerminalTitle({ terminal }: { terminal: string }) {
  return useTerminalTitle(terminal) || "Terminal";
}

export function title(tab: Tab) {
  if (tab.kind === "terminal") return "Terminal";
  if (tab.kind === "lane") return "Lane";
  return tab.kind[0]!.toUpperCase() + tab.kind.slice(1);
}

function everyTab(workspace: Workspace) {
  const nodes = [workspace.center, workspace.left?.node, workspace.right?.node, workspace.bottom?.node];
  const shownDocks = new Set([
    workspace.center,
    workspace.left?.open && workspace.left.node,
    workspace.right?.open && workspace.right.node,
    workspace.bottom?.open && workspace.bottom.node,
  ]);
  return nodes.flatMap((node) =>
    node
      ? groups(node).flatMap((group) =>
          group.tabs.map((tab, index) => ({
            tab,
            group: group.id,
            shown: shownDocks.has(node) && index === group.active,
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

/** Each group's content box on screen, measured after each layout and on each resize. */
function useSlots(workspace: Workspace) {
  const [slots, setSlots] = useState<Record<string, DOMRect>>({});
  const measure = useRef(() => {});
  measure.current = () => {
    const next: Record<string, DOMRect> = {};
    for (const slot of document.querySelectorAll<HTMLElement>("[data-slot]"))
      next[slot.dataset.slot!] = slot.getBoundingClientRect();
    setSlots((old) => (same(old, next) ? old : next));
  };
  useLayoutEffect(() => measure.current(), [workspace]);
  useEffect(() => {
    const observer = new ResizeObserver(() => measure.current());
    for (const slot of document.querySelectorAll("[data-slot]")) observer.observe(slot);
    addEventListener("resize", measure.current);
    return () => {
      observer.disconnect();
      removeEventListener("resize", measure.current);
    };
  }, [workspace]);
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
