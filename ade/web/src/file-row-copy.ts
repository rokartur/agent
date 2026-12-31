// Copying from a view that mounts only the rows in sight: the rows a selection starts and ends in stay mounted, and
// a copy over several rows takes their text from the source.
import { defaultRangeExtractor, type Range as VisibleRange } from "@tanstack/react-virtual";
import { useEffect, useRef, useState, type RefObject } from "react";
import { notify } from "./add-project-toasts";
import type { Place, RowSpan } from "./file-row-text";

type RowSource = {
  count: number;
  /** The mounted rows and the number of each in the source. */
  rows: string;
  rowOf: (row: HTMLElement) => number;
  /** Rows with several cells copy whole. */
  whole?: boolean;
  text: (span: RowSpan) => string | Promise<string>;
};

/** The rows in sight and the `pinned` ones, for a virtualizer's `rangeExtractor`. */
export function withPinned(range: VisibleRange, pinned: number[]) {
  const rows = new Set([...defaultRangeExtractor(range), ...pinned.filter((row) => row < range.count)]);
  return [...rows].sort((a, b) => a - b);
}

/** Copies what is selected in `scroller`, whose one child holds the rows. Returns the `data-index` of each item an end
 * of the selection is in, which the view has to keep mounted. */
export function useRowCopy(scroller: RefObject<HTMLElement | null>, source: RowSource) {
  const latest = useRef(source);
  latest.current = source;
  const [pinned, setPinned] = useState<number[]>([]);
  useEffect(() => {
    const selected = () => {
      const selection = getSelection();
      if (!scroller.current || !selection?.rangeCount || selection.isCollapsed) return;
      const range = selection.getRangeAt(0);
      return range.intersectsNode(scroller.current) ? range : undefined;
    };
    const pin = () => {
      const range = selected();
      const next = (range ? [range.startContainer, range.endContainer] : []).flatMap((end) => {
        const item = elementOf(end)?.closest<HTMLElement>("[data-index]");
        return item && scroller.current!.contains(item) ? [Number(item.dataset.index)] : [];
      });
      setPinned((old) => (old.join() === next.join() ? old : next));
    };
    const copy = (event: ClipboardEvent) => {
      const range = selected();
      const track = scroller.current?.firstElementChild;
      if (!range || !track || !stays(range, scroller.current!)) return;
      if (event.target instanceof Element && event.target.closest("input, textarea")) return;
      const { text, whole } = latest.current;
      const from = placeOf(range.startContainer, range.startOffset, track, latest.current);
      const to = placeOf(range.endContainer, range.endOffset, track, latest.current);
      if (!from || !to || from.row >= to.row) return;
      event.preventDefault();
      const copied = text(
        whole ? { from: { row: from.row, column: 0 }, to: { row: to.row, column: Infinity } } : { from, to },
      );
      if (typeof copied === "string") return event.clipboardData?.setData("text/plain", copied);
      // WebKit lets a page write here only within the copy event, so the item takes text that is still to come.
      const blob = copied.then((text) => new Blob([text], { type: "text/plain" }));
      void navigator.clipboard
        .write([new ClipboardItem({ "text/plain": blob })])
        .catch(() => notify({ type: "warning", title: "Could not copy the selection." }));
    };
    document.addEventListener("selectionchange", pin);
    document.addEventListener("copy", copy);
    return () => {
      document.removeEventListener("selectionchange", pin);
      document.removeEventListener("copy", copy);
    };
  }, [scroller]);
  return pinned;
}

const VIEW = "[data-select-scope], [role='document'], [data-diff-review]";

/** Whether both ends of `range` are in the view of `scroller`: one that also covers a reply is the browser's to copy. */
function stays(range: Range, scroller: Element) {
  const view = scroller.closest("[role='dialog']") ?? scroller.closest(VIEW) ?? scroller;
  return view.contains(range.startContainer) && view.contains(range.endContainer);
}

const elementOf = (node: Node) => (node instanceof Element ? node : node.parentElement);

function placeOf(node: Node, offset: number, track: Element, { rows, rowOf, count }: RowSource): Place | undefined {
  const range = document.createRange();
  const inside = node !== track && track.contains(node);
  const own = inside ? elementOf(node)?.closest<HTMLElement>(rows) : undefined;
  if (own) {
    range.selectNodeContents(own.querySelector("[data-row-text], [data-slot=code-line-content]") ?? own);
    const side = range.comparePoint(node, offset);
    if (side < 0) return { row: rowOf(own), column: 0 };
    if (side > 0) return { row: rowOf(own), column: Infinity };
    range.setEnd(node, offset);
    return { row: rowOf(own), column: range.toString().length };
  }
  const mounted = [...track.querySelectorAll<HTMLElement>(rows)];
  const next = mounted.find((row) => {
    range.selectNodeContents(row);
    return range.comparePoint(node, offset) < 0;
  });
  // Select All ends outside the rows, so it reaches those that are not mounted.
  if (!inside && next === mounted[0]) return { row: 0, column: 0 };
  if (!inside && !next) return { row: count - 1, column: Infinity };
  if (next) return { row: rowOf(next), column: 0 };
  const last = mounted.at(-1);
  return last && { row: rowOf(last), column: Infinity };
}
