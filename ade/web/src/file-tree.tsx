// The rows of the Files tab's tree. The kit's TreeView mounts every row, and a filter opens every folder: with 20,000
// files its first key froze the window for 14 s.
import { rowForText } from "@rokartur/ui/context-menu";
import { RowLight } from "@rokartur/ui/row-light";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useMemo, useRef, useState, type CSSProperties, type KeyboardEvent, type ReactNode } from "react";
import { flushSync } from "react-dom";
import type { TreeNode, TreeRow } from "./file-explorer";
import { withPinned } from "./file-row-copy";

/** The height of a row in file-explorer.css. */
const ROW_HEIGHT = 24;

export function FileTree({
  rows,
  picked,
  expandedIds,
  onExpandedChange,
  onSelect,
  renderItem,
  "aria-label": label,
}: {
  rows: TreeRow[];
  picked: ReadonlySet<string>;
  expandedIds: string[];
  onExpandedChange: (ids: string[]) => void;
  onSelect: (node: TreeNode) => void;
  renderItem: (row: TreeRow) => ReactNode;
  "aria-label": string;
}) {
  const tree = useRef<HTMLDivElement>(null);
  const typed = useRef({ text: "", at: 0 });
  const [focusedId, setFocusedId] = useState<string>();
  const [draggedId, setDraggedId] = useState<string>();
  const [highlightedId, setHighlightedId] = useState<string>();
  const lastFocused = useMemo(() => rows.findIndex((row) => row.node.id === focusedId), [rows, focusedId]);
  const focused = Math.max(lastFocused, 0);
  const dragged = useMemo(() => rows.findIndex((row) => row.node.id === draggedId), [rows, draggedId]);
  // These stay mounted out of sight: focus and a drag end with their element, and shift+arrow focuses a neighbor.
  const pinned = [focused - 1, focused, focused + 1, dragged].filter((index) => index >= 0);
  const list = useVirtualizer({
    count: rows.length,
    // A ref of the parent is still empty in the effect that reads this.
    getScrollElement: () => tree.current!.closest("[data-tree-scroller]"),
    estimateSize: () => ROW_HEIGHT,
    rangeExtractor: (range) => withPinned(range, pinned),
    overscan: 10,
    initialRect: { width: 256, height: 900 },
  });
  const focus = (index: number) => {
    flushSync(() => setFocusedId(rows[index]!.node.id));
    tree.current!.querySelector<HTMLElement>('[tabindex="0"]')!.focus();
  };
  const toggle = ({ node, expanded }: TreeRow) =>
    onExpandedChange(expanded ? expandedIds.filter((id) => id !== node.id) : [...expandedIds, node.id]);
  const select = (row: TreeRow) => {
    onSelect(row.node);
    if (row.node.children?.length) toggle(row);
  };
  const onKeyDown = (event: KeyboardEvent, index: number) => {
    const row = rows[index]!;
    let next: number | undefined;
    if (event.key === "ArrowDown") next = Math.min(index + 1, rows.length - 1);
    else if (event.key === "ArrowUp") next = Math.max(index - 1, 0);
    else if (event.key === "Home") next = 0;
    else if (event.key === "End") next = rows.length - 1;
    else if (event.key === "ArrowRight" && row.node.children?.length) {
      if (row.expanded) next = index + 1;
      else toggle(row);
    } else if (event.key === "ArrowLeft") {
      if (row.expanded) toggle(row);
      else next = row.parent;
    } else if (event.key === "Enter" || event.key === " ") select(row);
    else {
      if (event.key.length !== 1 || event.metaKey || event.ctrlKey || event.altKey) return;
      const { text, at } = typed.current;
      typed.current = { text: (event.timeStamp - at < 500 ? text : "") + event.key, at: event.timeStamp };
      const labels = rows.map((each) => each.node.label);
      const found = rowForText(typed.current.text, index, labels);
      if (found !== undefined) focus(found);
      return;
    }
    event.preventDefault();
    if (next !== undefined) focus(next);
  };
  return (
    <div
      ref={tree}
      role="tree"
      aria-label={label}
      aria-multiselectable="true"
      className="relative"
      style={{ height: list.getTotalSize() }}
      onDragEnd={() => setDraggedId(undefined)}
      onPointerLeave={() => setHighlightedId(undefined)}
      onBlur={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget)) setHighlightedId(undefined);
      }}
    >
      <RowLight />
      {list.getVirtualItems().map(({ index, start }) => {
        const row = rows[index]!;
        const { id, children } = row.node;
        return (
          <button
            key={id}
            type="button"
            role="treeitem"
            aria-level={row.depth}
            aria-posinset={row.position}
            aria-setsize={row.setSize}
            aria-expanded={children?.length ? row.expanded : undefined}
            aria-selected={picked.has(id)}
            data-highlighted={id === highlightedId || undefined}
            tabIndex={index === focused ? 0 : -1}
            style={{ top: start, "--tree-depth": row.depth } as CSSProperties}
            className="absolute left-0 flex w-full min-w-0 items-center text-left leading-4 active:bg-surface-pressed"
            onFocus={() => {
              setFocusedId(id);
              setHighlightedId(id);
            }}
            onPointerEnter={() => setHighlightedId(id)}
            onKeyDown={(event) => onKeyDown(event, index)}
            onClick={() => {
              setFocusedId(id);
              select(row);
            }}
            onDragStart={() => setDraggedId(id)}
          >
            {renderItem(row)}
          </button>
        );
      })}
    </div>
  );
}
