// The sidebar's list: what `buildItems` or `buildProjectItems` lists, drawn by TanStack Virtual so a long inbox stays
// cheap. The list owns no state of its own: the window passes what is open, picked, swept or dragged over, and the list
// turns keys, drags and the settle sweep into calls (T3 Code 0.1.18, `Sidebar.tsx`, MIT).
import { HoverCardContent, HoverCardRoot, HoverCardTrigger } from "./hover-card";
import { useTranslation } from "./internationalization";
import { useListMotion } from "./list-motion";
import { ease, ms, play } from "./motion";
import { CARD_CLASS, CARD_DELAY } from "./session-card";
import { useVirtualizer, type Virtualizer } from "@tanstack/react-virtual";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type DragEvent,
  type KeyboardEvent,
  type ReactNode,
} from "react";
import {
  focusAfterChange,
  isFocusable,
  moveFocus,
  parentKey,
  settleRange,
  type Item,
  type ListSection,
  type ResolvedSnoozePreset,
  type ShelfKey,
  type SidebarPrefs,
  type ThreadGroup,
  type ThreadRow,
} from "./sidebar-model";
import {
  Boundary,
  DraftRow,
  FolderHeader,
  GroupHeader,
  MoreButton,
  ShelfHeader,
  ThreadCard,
  type MenuAnchor,
  type RowHandlers,
  type SweepAction,
} from "./sidebar-row";
import { registerSidebarFocus } from "./workspace-focus";

export const SESSION_MIME = "application/x-ade-session";
const PADDING = 8;

type GroupItem = Extract<Item, { kind: "group" }>;
type MoreItem = Extract<Item, { kind: "more" }>;

export type ListProps = {
  items: Item[];
  /** The T3 inbox, with the boring sidebar's folders, or ADE's Group by project. */
  mode: "inbox" | "folders";
  /** What the list is narrowed to: with another one the rows change at once, without a glide. */
  scope?: string;
  prefs: SidebarPrefs;
  current: string | undefined;
  picked: string[];
  now: number;
  presets: ResolvedSnoozePreset[];
  renaming: string | null;
  /** Threads whose snooze ended and that say Woke until opened. */
  woke: Set<string>;
  sweeping?: string[];
  dropTarget?: string | null;
  projectIcon: (project: string) => string | null;
  /** ADE's toggle under a parent: its crew or its folded children. */
  childToggle: (row: ThreadRow) => string | null;
  /** This computer's name. */
  device: string;
  handlers: RowHandlers;
  onToggleShelf: (shelf: ShelfKey) => void;
  onToggleFolder: (project: string) => void;
  onFolderMenu: (project: string, anchor: MenuAnchor) => void;
  onNewThreadIn: (project: string) => void;
  onToggleGroup: (group: ThreadGroup) => void;
  onGroupMenu: (item: GroupItem, anchor: MenuAnchor) => void;
  onMore: (item: MoreItem) => void;
  /** A row's drag starts (its id) or ends (null). */
  onDragRow: (id: string | null) => void;
  /** What dropping row `dragged` on the item with key `target` does: lands above it, goes into it, or nothing. */
  canDrop: (dragged: string, target: string) => "above" | "into" | null;
  /** How many threads a drag of row `id` moves: every picked one when it is picked. */
  dragCount?: (id: string) => number;
  onDropRow: (dragged: string, target: string) => void;
  onDropTarget?: (key: string | null) => void;
  hoverCard?: (row: ThreadRow) => ReactNode;
  /** What scrolls with the list over it: the bots without a project. It gets the scrolling element once it is there. */
  head?: (scroll: HTMLElement | null) => ReactNode;
  bots?: {
    /** A bot in its project's folder. */
    row: (id: string) => ReactNode;
    folded: (project: string) => ReactNode;
    ofSession: (id: string) => { name: string; avatar: number } | undefined;
    drag: Pick<React.ComponentProps<"div">, "onDragStart" | "onDragOver" | "onDrop" | "onDragEnd">;
  };
  /** The size to lay out before the list is measured: tests and the first paint. */
  initialRect?: { width: number; height: number };
};

const ESTIMATES: Record<Item["kind"], number> = {
  // A card inside its 2 px padding, as T3 Code's `py-0.5` item.
  row: 54,
  divider: 9,
  boundary: 32,
  group: 28,
  folder: 28,
  more: 28,
  bot: 44,
  spacer: 0,
  shelf: 32,
};

function estimate(item: Item | undefined, prefs: SidebarPrefs) {
  if (!item) return 30;
  if (item.kind !== "row") return ESTIMATES[item.kind];
  if (item.section === "drafts") return 54;
  if (item.group) return 46;
  if (item.folder) return prefs.multiline ? 46 : 30;
  return ESTIMATES.row;
}

const readOnly = (section: ListSection, row: ThreadRow) => section === "archived" || row.archived;

/** Who a sweep from `action`'s button can pick: Settle takes threads still in the inbox, the others their shelf. */
export function sweepable(item: Item, action: SweepAction) {
  if (item.kind !== "row" || item.row.archived) return false;
  if (action === "settle") return item.section !== "settled" && item.section !== "snoozed" && item.section !== "drafts";
  return item.section === (action === "unsettle" ? "settled" : "snoozed");
}

/**
 * The settle sweep (BAR-32): a press on Settle, Un-settle or Wake that moves over more rows picks them all, in list
 * order; releasing applies the action to them and Escape drops the sweep. A press that stays on its row is a click.
 */
export function useSweep(items: Item[], onSweep: (ids: string[], action: SweepAction) => void) {
  const [sweep, setSweep] = useState<{ action: SweepAction; start: string; end: string; order: string[] } | null>(null);
  const latest = useRef(sweep);
  latest.current = sweep;
  const swept = useRef(false);
  const cleanup = useRef<(() => void) | null>(null);
  useEffect(() => () => cleanup.current?.(), []);
  const start = useCallback(
    (id: string, action: SweepAction, event: { preventDefault: () => void }) => {
      // No text selection and no drag of the row under the button while the pointer sweeps.
      event.preventDefault();
      cleanup.current?.();
      const order = items.filter((item) => sweepable(item, action)).map((item) => (item as { row: ThreadRow }).row.id);
      if (!order.includes(id)) return;
      setSweep({ action, start: id, end: id, order });
      const move = (moved: PointerEvent) => {
        const over = document
          .elementFromPoint(moved.clientX, moved.clientY)
          ?.closest("[data-session]")
          ?.getAttribute("data-session");
        if (over && order.includes(over)) setSweep((now) => (now && now.end !== over ? { ...now, end: over } : now));
      };
      const finish = (apply: boolean) => {
        const done = latest.current;
        stop();
        setSweep(null);
        if (!apply || !done || done.end === done.start) return;
        // The click that ends a sweep lands on another row, or on the start's button: it must not act again.
        swept.current = true;
        setTimeout(() => (swept.current = false), 0);
        onSweep(settleRange(done.order, done.start, done.end), done.action);
      };
      const up = () => finish(true);
      const key = (pressed: globalThis.KeyboardEvent) => {
        if (pressed.key !== "Escape") return;
        pressed.preventDefault();
        pressed.stopPropagation();
        finish(false);
      };
      const cancel = () => finish(false);
      const stop = () => {
        window.removeEventListener("pointermove", move);
        window.removeEventListener("pointerup", up);
        window.removeEventListener("pointercancel", cancel);
        window.removeEventListener("keydown", key, true);
        cleanup.current = null;
      };
      window.addEventListener("pointermove", move);
      window.addEventListener("pointerup", up);
      window.addEventListener("pointercancel", cancel);
      window.addEventListener("keydown", key, true);
      cleanup.current = stop;
    },
    [items, onSweep],
  );
  const ids = sweep ? settleRange(sweep.order, sweep.start, sweep.end) : [];
  return { sweeping: sweep && ids.length > 1 ? ids : [], start, active: () => latest.current !== null, swept };
}

/**
 * The list's geometry for one render: the spacer's fill, the inner height, where a slot goes, which slots are measured.
 * The spacer is never measured: its place in the virtualizer stays 0 px and what lies past it moves down by the fill,
 * taken from the measured rest alone. Measured against a cache one frame old, it fed back into itself and the list
 * grew by the fill every second frame (nav14).
 */
export function listLayout(
  virtual: Pick<Virtualizer<HTMLDivElement, Element>, "getTotalSize">,
  spacerIndex: number,
  viewport: number,
) {
  const total = virtual.getTotalSize();
  const fill = spacerIndex === -1 ? 0 : Math.max(0, Math.floor(viewport - total));
  return {
    fill,
    height: total + fill,
    offset: (index: number) => (spacerIndex !== -1 && index > spacerIndex ? fill : 0),
    measures: (index: number) => index !== spacerIndex,
  };
}

/** The list moved by `-by` px as what stands over it grew or folded: it goes there from where it is seen. */
function glide(list: HTMLElement, by: number) {
  const left = Number.parseFloat(getComputedStyle(list).translate.split(" ")[1] ?? "0");
  play(list, [{ translate: `0 ${by + left}px` }, { translate: "0 0" }], { duration: ms.spring, ease: ease.spring });
}

/** A drop is written and read again before the list shows it: until then its rows wait for their place. */
const LANDS_WITHIN = 2000;

/** The neighborhood of a row: a drop that changed it has landed. */
function placeOf(items: Item[], key: string) {
  const at = items.findIndex((item) => item.key === key);
  const item = items[at];
  if (item?.kind !== "row") return;
  const above = items.slice(0, at).findLast((each) => each.kind === "row");
  return [item.section, item.folder, item.group, above?.key].join(" ");
}

function focusTarget(wrapper: Element | null | undefined) {
  return wrapper?.querySelector<HTMLElement>("[data-session], button") ?? null;
}

export function SidebarList(props: ListProps) {
  const t = useTranslation();
  const { items, prefs, handlers } = props;
  const scroll = useRef<HTMLDivElement>(null);
  const dragged = useRef<string | null>(null);
  const [viewport, setViewport] = useState(props.initialRect?.height ?? 0);
  const [scroller, setScroller] = useState<HTMLElement | null>(null);
  const inner = useRef<HTMLDivElement>(null);
  /** The height of what scrolls over the list. */
  const [head, setHead] = useState(0);
  /** The last height it had, and when it got it. */
  const headSeen = useRef({ top: 0, at: 0 });
  const [drag, setDrag] = useState<"above" | "into" | null>(null);
  const [many, setMany] = useState(false);
  /** The keys of the rows a drag holds. */
  const [lifted, setLifted] = useState<string[]>([]);
  /** Dropped rows with the place each had, and when. */
  const landing = useRef<{ places: Map<string, string | undefined>; at: number } | null>(null);
  const virtual = useVirtualizer({
    count: items.length,
    getScrollElement: () => scroll.current,
    getItemKey: (index) => items[index]?.key ?? index,
    estimateSize: (index) => estimate(items[index], prefs),
    overscan: 8,
    // T3 Code's list puts 1 px between its items (`gap-px`).
    gap: 1,
    paddingStart: 0,
    paddingEnd: PADDING,
    scrollMargin: head,
    initialRect: props.initialRect,
  });

  useLayoutEffect(() => {
    const element = scroll.current;
    if (!element || typeof ResizeObserver === "undefined") return;
    setViewport(element.clientHeight);
    const observer = new ResizeObserver(() => setViewport(element.clientHeight));
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  useLayoutEffect(() => {
    setScroller(scroll.current);
    if (!props.head) return setHead(0);
    const measure = () => {
      const top = inner.current?.offsetTop ?? 0;
      const by = headSeen.current.top - top;
      // A hidden sidebar has no heights.
      if (by && scroll.current?.clientHeight) {
        const at = performance.now();
        // What grows by its own animation moves the list in each frame already, and nothing glides while the app opens.
        if (at - headSeen.current.at > 50 && navigator.userActivation.hasBeenActive) glide(inner.current!, by);
        headSeen.current = { top, at };
      }
      setHead(top);
    };
    measure();
    if (typeof ResizeObserver === "undefined") return;
    // Whatever stands over the list moves it: each part is watched, as parts come and go.
    const observer = new ResizeObserver(measure);
    for (const part of scroll.current?.children ?? []) if (part !== inner.current) observer.observe(part);
    return () => observer.disconnect();
  }, [props.head]);

  // The spacer takes what the list leaves of the viewport, so the shelves sit at its bottom as in T3.
  const spacerIndex = items.findIndex((item) => item.kind === "spacer");
  const layout = listLayout(virtual, spacerIndex, viewport - head);

  const focusIndex = (index: number) => {
    virtual.scrollToIndex(index, { align: "auto" });
    let tries = 0;
    const attempt = () => {
      const target = focusTarget(scroll.current?.querySelector(`[data-index="${index}"]`));
      if (target) target.focus();
      else if (tries++ < 4) requestAnimationFrame(attempt);
    };
    attempt();
  };

  // T3's `restoreFocus` (`lib/sidebarTree.ts`): a row that moves to a folded shelf leaves the list, and focus drops to
  // the page. The list keeps a claim on focus while it is in it, or in the menu it opened, and follows the row: to the
  // same row where it still shows, else to the row now in its place (BAR-44). Focus taken elsewhere, or a press off a
  // control, drops the claim.
  const latest = useRef({ items, focusIndex, current: props.current });
  latest.current = { items, focusIndex, current: props.current };
  useEffect(
    () =>
      registerSidebarFocus(() => {
        const { items, focusIndex, current } = latest.current;
        const open = items.findIndex((item) => item.kind === "row" && item.row.id === current);
        const index = open === -1 ? items.findIndex(isFocusable) : open;
        if (index === -1) return false;
        focusIndex(index);
        return true;
      }),
    [],
  );
  const claim = useRef<{ key: string; parent?: string; place: number } | null>(null);
  useEffect(() => {
    const root = scroll.current;
    if (!root) return;
    const focused = (event: FocusEvent) => {
      const target = event.target instanceof Element ? event.target : null;
      if (target?.closest(".sb-menu")) return;
      const key =
        target && root.contains(target) ? target.closest("[data-item-key]")?.getAttribute("data-item-key") : null;
      const listed = latest.current.items;
      claim.current = key
        ? {
            key,
            parent: parentKey(
              listed,
              listed.findIndex((item) => item.key === key),
            ),
            place: listed.filter(isFocusable).findIndex((item) => item.key === key),
          }
        : null;
    };
    const pressed = (event: PointerEvent) => {
      const target = event.target instanceof Element ? event.target : null;
      if (target?.closest(".sb-menu")) return;
      const control = target?.closest("[data-session], button, a[href], input, [tabindex]");
      if (!control || !root.contains(control)) claim.current = null;
    };
    document.addEventListener("focusin", focused);
    document.addEventListener("pointerdown", pressed, true);
    return () => {
      document.removeEventListener("focusin", focused);
      document.removeEventListener("pointerdown", pressed, true);
    };
  }, []);
  useEffect(() => {
    const held = claim.current;
    const active = document.activeElement;
    if (!held || (active && active !== document.body && active.isConnected)) return;
    const next = focusAfterChange(items, held.key, held.place, held.parent);
    if (next !== -1) latest.current.focusIndex(next);
  }, [items]);

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.defaultPrevented || event.altKey || event.metaKey || event.ctrlKey) return;
    const target = event.target as HTMLElement;
    if (target.closest("input, textarea, select, [contenteditable]")) return;
    const wrapper = target.closest<HTMLElement>("[data-index]");
    if (!wrapper) return;
    const index = Number(wrapper.dataset.index);
    const item = items[index];
    if (!item) return;
    switch (event.key) {
      case "ArrowDown":
      case "ArrowUp": {
        event.preventDefault();
        const next = moveFocus(items, index, event.key === "ArrowDown" ? 1 : -1);
        if (next !== index) focusIndex(next);
        return;
      }
      case "Home":
      case "End": {
        event.preventDefault();
        const order = items.map((each, at) => (isFocusable(each) ? at : -1)).filter((at) => at !== -1);
        const next = event.key === "Home" ? order[0] : order.at(-1);
        if (next !== undefined) focusIndex(next);
        return;
      }
      case "ArrowLeft":
      case "ArrowRight": {
        const expand = event.key === "ArrowRight";
        if (item.kind === "folder" && item.collapsed === expand) props.onToggleFolder(item.project);
        else if (item.kind === "group" && item.collapsed === expand) props.onToggleGroup(item.group);
        else if (
          item.kind === "shelf" &&
          item.expanded !== expand &&
          item.shelf !== "archived" &&
          item.shelf !== "hidden"
        )
          props.onToggleShelf(item.shelf);
        else if (item.kind === "row" && item.row.childCount > 0) handlers.onToggleChildren(item.row.id, expand);
        else return;
        event.preventDefault();
      }
    }
  };

  const keyOf = (event: DragEvent) =>
    (event.target as HTMLElement | null)?.closest?.("[data-item-key]")?.getAttribute("data-item-key") ?? null;
  const rowOf = (key: string | null) => {
    const item = key ? items.find((each) => each.key === key) : undefined;
    return item?.kind === "row" ? item : undefined;
  };
  const filesOver = (event: DragEvent, key: string | null) => {
    const row = rowOf(key);
    return event.dataTransfer.types.includes("Files") && !!row && !readOnly(row.section, row.row);
  };
  const setTarget = (key: string | null) => {
    if (key !== (props.dropTarget ?? null)) props.onDropTarget?.(key);
  };

  const onDragStart = (event: DragEvent<HTMLDivElement>) => {
    const from = event.target as HTMLElement | null;
    const surface = from?.closest?.("[data-session]");
    // A group's heading carries its members, as T3's sortable heading does (BAR-60).
    const heading = surface ? null : from?.closest?.('[data-group][draggable="true"]');
    const folder = from?.closest?.('[data-project][draggable="true"]');
    const id = folder
      ? `folder:${folder.getAttribute("data-project")}`
      : (surface?.getAttribute("data-session") ?? (heading ? `group:${heading.getAttribute("data-group")}` : null));
    if (!id) return;
    event.dataTransfer.setData(SESSION_MIME, id);
    event.dataTransfer.effectAllowed = "move";
    const count = surface ? (props.dragCount?.(id) ?? 1) : 1;
    setMany(count > 1);
    if (surface && count > 1) {
      const box = surface.getBoundingClientRect();
      const stack = dragStack(surface, count, box.width);
      event.currentTarget.append(stack);
      event.dataTransfer.setDragImage(stack, event.clientX - box.left, event.clientY - box.top);
      setTimeout(() => stack.remove());
    }
    dragged.current = id;
    setLifted(surface ? (count > 1 ? props.picked : [id]).map((each) => `row:${each}`) : []);
    setDrag("into");
    props.onDragRow(id);
  };
  const onDragOver = (event: DragEvent) => {
    const key = keyOf(event);
    const scroller = scroll.current;
    if (scroller) {
      // Near an edge the list scrolls, so a drop can reach any row.
      const box = scroller.getBoundingClientRect();
      if (event.clientY < box.top + 28) scroller.scrollTop -= 12;
      else if (event.clientY > box.bottom - 28) scroller.scrollTop += 12;
    }
    if (event.dataTransfer.types.includes(SESSION_MIME) && dragged.current) {
      const landing = key && props.canDrop(dragged.current, key);
      if (landing) {
        event.preventDefault();
        event.dataTransfer.dropEffect = "move";
        setDrag(landing);
        setTarget(key);
      } else setTarget(null);
      return;
    }
    if (filesOver(event, key)) {
      event.preventDefault();
      event.dataTransfer.dropEffect = "copy";
      setTarget(key);
      return;
    }
    setTarget(null);
  };
  const onDrop = (event: DragEvent) => {
    const key = keyOf(event);
    setTarget(null);
    if (dragged.current && event.dataTransfer.types.includes(SESSION_MIME)) {
      const id = dragged.current;
      if (!key || !props.canDrop(id, key)) return;
      event.preventDefault();
      landing.current = { places: new Map(lifted.map((row) => [row, placeOf(items, row)])), at: performance.now() };
      props.onDropRow(id, key);
      return;
    }
    if (filesOver(event, key)) {
      event.preventDefault();
      land(key!);
      handlers.onDropFiles(rowOf(key)!.row.id, event.nativeEvent);
    }
  };
  const onDragEnd = () => {
    dragged.current = null;
    setLifted([]);
    setDrag(null);
    setTarget(null);
    props.onDragRow(null);
  };

  const land = (key: string) => {
    const row = inner.current?.querySelector(`[data-item-key="${CSS.escape(key)}"] .sb-row`);
    if (row) play(row, [{ scale: 1.04 }, { scale: 1 }], { duration: ms.spring, ease: ease.pop });
  };
  const virtualItems = virtual.getVirtualItems();
  const waiting =
    landing.current && performance.now() - landing.current.at < LANDS_WITHIN ? landing.current.places : null;
  const landed = [...(waiting ?? [])].filter(([key, place]) => placeOf(items, key) !== place).map(([key]) => key);
  useListMotion(scroller, items, {
    key: (item) => (item.kind === "spacer" ? undefined : item.key),
    start: (_, index) => virtual.measurementsCache[index]!.start - head + layout.offset(index),
    size: (_, index) => virtual.measurementsCache[index]!.size,
    scope: props.scope,
    dropped: (key) => landed.includes(key),
  });
  useLayoutEffect(() => {
    for (const key of landed) {
      // Not done with: the order and the section of a drop are read by two queries, and either can come first.
      waiting!.set(key, placeOf(items, key));
      land(key);
    }
  });
  return (
    <div
      ref={scroll}
      role="group"
      aria-label={t("Thread list")}
      className="sb-list"
      data-dragging={drag ? (many ? "many" : "one") : undefined}
      onKeyDown={onKeyDown}
      onDragStart={(event) => {
        props.bots?.drag.onDragStart?.(event);
        onDragStart(event);
      }}
      onDragOver={(event) => {
        props.bots?.drag.onDragOver?.(event);
        if (event.defaultPrevented) setTarget(null);
        else onDragOver(event);
      }}
      onDragLeave={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setTarget(null);
      }}
      onDrop={(event) => {
        props.bots?.drag.onDrop?.(event);
        if (!event.defaultPrevented) onDrop(event);
      }}
      onDragEnd={(event) => {
        props.bots?.drag.onDragEnd?.(event);
        onDragEnd();
      }}
    >
      {props.head?.(scroller)}
      <div ref={inner} className="sb-list-inner" style={{ height: layout.height }}>
        {virtualItems.map((virtualItem) => {
          const item = items[virtualItem.index]!;
          const spacer = item.kind === "spacer";
          const start = virtualItem.start - head + layout.offset(virtualItem.index);
          const target = props.dropTarget === item.key;
          const gap = target && drag === "above";
          return (
            <div
              key={virtualItem.key}
              data-index={virtualItem.index}
              data-item-key={item.key}
              data-bot-place={
                item.kind === "folder" || item.kind === "bot"
                  ? `project:${item.project}`
                  : item.kind === "row" && item.folder
                    ? `project:${item.folder}`
                    : undefined
              }
              ref={layout.measures(virtualItem.index) ? virtual.measureElement : undefined}
              className="sb-slot-item"
              data-gap={gap ? "true" : undefined}
              data-lifted={lifted.includes(item.key) ? "true" : undefined}
              style={{ transform: `translateY(${start}px)`, ...(spacer ? { height: `${layout.fill}px` } : {}) }}
            >
              {spacer ? null : <ItemView item={item} index={virtualItem.index} target={target && !gap} props={props} />}
            </div>
          );
        })}
      </div>
    </div>
  );
}

/** The picked threads as one card with their count, for the drag image. */
function dragStack(surface: Element, count: number, width: number) {
  const stack = document.createElement("div");
  stack.className = "sb-drag-stack";
  stack.style.width = `${width}px`;
  const card = surface.cloneNode(true) as Element;
  card.removeAttribute("data-session");
  const badge = document.createElement("span");
  badge.className = "sb-drag-count";
  badge.textContent = String(count);
  stack.append(card, badge);
  return stack;
}

/** Whether the group's line passes this row on its way to the open thread, or ends at it. */
function trailOf({ items, current }: ListProps, group: string, index: number) {
  if (!current) return;
  for (let at = index; at < items.length; at++) {
    const each = items[at]!;
    if (each.kind !== "row" || each.group !== group) return;
    if (each.row.id === current) return at === index ? "end" : "through";
  }
}

function ItemView({ item, index, target, props }: { item: Item; index: number; target: boolean; props: ListProps }) {
  const t = useTranslation();
  const { prefs, handlers } = props;
  const next = props.items[index + 1];
  const above = props.items[index - 1];
  switch (item.kind) {
    case "divider":
      return <div className="sb-divider" data-testid="sidebar-draft-divider" role="separator" />;
    case "boundary":
      return <Boundary key={props.scope} label={t(item.label)} count={item.count} target={target} />;
    case "spacer":
      return null;
    case "shelf":
      return (
        <ShelfHeader
          // Another scope is another list: its count does not roll there from this one's.
          key={props.scope}
          shelf={item.shelf}
          label={t(item.label)}
          count={item.count}
          expanded={item.expanded}
          target={target}
          onToggle={() => {
            if (item.shelf !== "archived" && item.shelf !== "hidden") props.onToggleShelf(item.shelf);
          }}
        />
      );
    case "bot":
      return props.bots?.row(item.bot);
    case "more":
      return (
        <MoreButton
          label={item.less ? t("Show less") : t("Show {count} more", { count: item.count })}
          onClick={() => props.onMore(item)}
        />
      );
    case "folder":
      return (
        <FolderHeader
          draggable={prefs.projectSort === "manual" && !item.hidden}
          project={item.project}
          label={item.label}
          icon={props.projectIcon(item.project)}
          monogram={item.monogram}
          pinned={item.pinned}
          hidden={!!item.hidden}
          collapsed={item.collapsed}
          count={item.count}
          urgency={item.urgency}
          target={target}
          bots={props.bots?.folded(item.project)}
          onToggle={() => props.onToggleFolder(item.project)}
          onMenu={(anchor) => props.onFolderMenu(item.project, anchor)}
          onNewThread={() => props.onNewThreadIn(item.project)}
        />
      );
    case "group":
      return (
        <GroupHeader
          key={props.scope}
          group={{ ...item.group, collapsed: item.collapsed }}
          count={item.rows.length}
          urgency={item.urgency}
          tint={prefs.groupTint}
          open={next?.kind === "row" && next.group === item.group.id}
          target={target}
          draggable={item.section === "pinned" || item.section === "active"}
          onToggle={() => props.onToggleGroup(item.group)}
          onMenu={(anchor) => props.onGroupMenu(item, anchor)}
        />
      );
    case "row": {
      const row = item.row;
      if (item.section === "drafts")
        return (
          <DraftRow
            row={row}
            current={row.id === props.current}
            picked={props.picked.includes(row.id)}
            projectIcon={props.projectIcon(row.project)}
            handlers={handlers}
          />
        );
      const lastInGroup = !!item.group && !(next?.kind === "row" && next.group === item.group);
      const group = item.group ? prefs.groups.find((each) => each.id === item.group) : undefined;
      const card = (
        <ThreadCard
          row={row}
          section={item.section}
          variant={item.group ? "outline" : item.folder || props.mode === "folders" ? "folder" : "card"}
          rowLayout={prefs.rowLayout}
          multiline={prefs.multiline}
          depth={item.depth}
          current={row.id === props.current}
          picked={props.picked.includes(row.id)}
          now={props.now}
          presets={props.presets}
          renaming={props.renaming === row.id}
          woke={props.woke.has(row.id)}
          projectIcon={props.projectIcon(row.project)}
          tint={prefs.groupTint ? (group?.color ?? null) : null}
          lastInGroup={lastInGroup}
          trail={item.group ? trailOf(props, item.group, index) : undefined}
          stacked={above?.kind === "group" && above.collapsed && above.rows.length > 1}
          childToggle={props.childToggle(row)}
          sweeping={props.sweeping?.includes(row.id)}
          dropTarget={target}
          readOnly={readOnly(item.section, row)}
          bot={props.bots?.ofSession(row.id)}
          device={props.device}
          handlers={handlers}
        />
      );
      if (!props.hoverCard) return card;
      return (
        <HoverCardRoot openDelay={CARD_DELAY}>
          <HoverCardTrigger>
            <div className="sb-hover">{card}</div>
          </HoverCardTrigger>
          {props.renaming !== row.id && (
            <HoverCardContent side="right" align="start" className={CARD_CLASS}>
              {props.hoverCard(row)}
            </HoverCardContent>
          )}
        </HoverCardRoot>
      );
    }
  }
}
