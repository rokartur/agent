import { canCompare } from "./review-image";
import {
  DiffReviewFile,
  useDiffReviewSurface,
  type DiffHunk,
  type DiffView,
  type ReviewFile,
} from "@rokartur/ui/diff-review";
import { useVirtualizer, type Range as VisibleRange } from "@tanstack/react-virtual";
import {
  useCallback,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type ReactNode,
} from "react";
import { blockForMatch, diffBlocks, linesBefore, type DiffBlock } from "./diff-large-model";
import { useRowCopy, withPinned } from "./file-row-copy";
import { spanText } from "./file-row-text";
import { plural, type DiffSearchMatch } from "./review-model";

type Controls = (file: ReviewFile, block: DiffBlock, toggle: () => void) => ReactNode;

type Jump =
  | { index: number; line: DiffSearchMatch }
  | { index: number; focus: "file" | "hunk" }
  | { index: number; column: string; last: boolean };

/** Look up the rendered line by its original gutter number. Split columns, line
 * wrapping and the hide-whitespace toggle all affect the visual row index. */
export function findReviewLine(root: HTMLElement, match: DiffSearchMatch): HTMLElement | undefined {
  for (const row of root.querySelectorAll<HTMLElement>("[data-line]")) {
    const column = row.dataset.line?.split(":")[0];
    if (column !== "unified" && column !== match.side) continue;
    const gutter = row.querySelector("[data-slot=code-line-gutter]");
    if (!gutter) continue;
    const distance = column === "unified" && match.side === "old" ? 3 : 2;
    const cell = gutter.children[gutter.children.length - distance];
    if (cell?.textContent === String(match.lineNumber)) return row;
  }
}

/** The text of each line `DiffReviewFile` shows for `rows`; the two sides of a split line with a tab between. */
export function copiedLines(rows: DiffHunk["rows"], view: DiffView, hideWhitespace: boolean) {
  const lines: string[] = [];
  const context = (text: string) => lines.push(view === "split" ? `${text}\t${text}` : text);
  const bare = (text: string) => text.replace(/\s+/g, "");
  let at = 0;
  while (at < rows.length) {
    if (rows[at]!.kind === "context") {
      context(rows[at++]!.text);
      continue;
    }
    const removed: string[] = [];
    const added: string[] = [];
    while (rows[at]?.kind === "remove") removed.push(rows[at++]!.text);
    while (rows[at]?.kind === "add") added.push(rows[at++]!.text);
    const same = removed.length === added.length && removed.every((text, i) => bare(text) === bare(added[i]!));
    if (hideWhitespace && same) added.forEach(context);
    else if (view === "unified") lines.push(...removed, ...added);
    else
      for (let i = 0; i < Math.max(removed.length, added.length); i++)
        lines.push([removed[i], added[i]].filter((text) => text !== undefined).join("\t"));
  }
  return lines;
}

const HEADER = 32;
const GAP = 24;

/** DiffReviewRoot owns all files, their counts, hunk ids and comments. Only
 * actual rows in and around the viewport need DOM nodes and syntax tokens. */
export function LargeDiffFiles({
  collapsed,
  match,
  controls,
  selected,
}: {
  match: DiffSearchMatch | null;
  controls: Controls;
  collapsed: boolean;
  selected: { path: string } | null;
}) {
  const { state, actions } = useDiffReviewSurface();
  const { review, layout, hideWhitespace, paneWidth, listRef, contentRef, followRef } = state;
  const [open, setOpen] = useState<ReadonlyMap<string, boolean>>(new Map());
  const blocks = useMemo(
    () => diffBlocks(review.files, layout, open, collapsed),
    [review.files, layout, open, collapsed],
  );
  const hidden = useMemo(() => {
    const files = new Map(review.files.map((file) => [file.id, file]));
    return blocks.map(({ file, hunkIndex, continuation, expanded }) => {
      const hunks = files.get(file.id)!.hunks;
      return expanded && !continuation && hunks[hunkIndex] ? linesBefore(hunks, hunkIndex) : 0;
    });
  }, [review.files, blocks]);
  const copied = useMemo(() => {
    const starts: number[] = [];
    const lines: string[] = [];
    for (const { file, expanded } of blocks) {
      starts.push(lines.length);
      if (!expanded || canCompare(file)) continue;
      for (const hunk of file.hunks)
        for (const line of copiedLines(hunk.rows, layout, hideWhitespace)) lines.push(line);
    }
    return { starts, lines };
  }, [blocks, layout, hideWhitespace]);
  const pinned = useRowCopy(listRef, {
    count: copied.lines.length,
    rows: "[data-line]",
    rowOf: (row) =>
      copied.starts[Number(row.closest<HTMLElement>("[data-index]")!.dataset.index)]! +
      Number(row.dataset.line!.split(":")[1]),
    whole: layout === "split",
    text: (span) => spanText(span, (row) => copied.lines[row]!),
  });
  const list = useVirtualizer({
    count: blocks.length,
    rangeExtractor: useCallback((range: VisibleRange) => withPinned(range, pinned), [pinned]),
    getScrollElement: () => listRef.current,
    getItemKey: useCallback((index: number) => blocks[index]!.key, [blocks]),
    estimateSize: (index) => {
      const block = blocks[index]!;
      if (!block.expanded) return HEADER;
      return (block.first ? HEADER : 0) + (hidden[index] ? GAP : 0) + 8 + Math.max(1, block.file.rows) * 24;
    },
    overscan: 1,
    paddingEnd: 64,
  });
  const items = list.getVirtualItems();
  const pending = useRef<Jump | null>(null);
  const marker = useRef<HTMLElement | null>(null);
  const reveal = useCallback(
    (jump: Jump) => {
      pending.current = jump;
      const offset = list.getOffsetForIndex(jump.index, "start");
      if (offset && listRef.current) listRef.current.scrollTop = offset[0];
    },
    [list, listRef],
  );

  useLayoutEffect(() => {
    marker.current?.removeAttribute("data-search-hit");
    marker.current = null;
    if (!match) return;
    const index = blockForMatch(blocks, match);
    if (index >= 0) reveal({ index, line: match });
    else {
      const closed = blocks.find((block) => block.file.path === match.filePath && !block.expanded);
      if (closed) setOpen((old) => new Map(old).set(closed.file.id, true));
    }
  }, [match, blocks, reveal]);

  const previousSelection = useRef(selected);
  useLayoutEffect(() => {
    if (!selected || previousSelection.current === selected) return;
    const index = blocks.findIndex((block) => block.file.path === selected.path);
    const block = blocks[index];
    if (!block) return;
    if (!block.expanded) {
      setOpen((old) => new Map(old).set(block.file.id, true));
      return;
    }
    previousSelection.current = selected;
    reveal({ index, focus: "file" });
  }, [selected, blocks, reveal]);

  // The UI's file tree and j/k/n/p shortcuts target normalized ids. A target
  // outside the DOM needs to be brought into the virtual range first.
  const current = review.current;
  useLayoutEffect(() => {
    if (
      !current ||
      !listRef.current ||
      pending.current ||
      listRef.current.querySelector(`[data-hunk-id="${CSS.escape(current)}"]`)
    )
      return;
    const index = blocks.findIndex(
      ({ file }) => file.hunks[0]?.id === current || (!file.hunks.length && file.units[0] === current),
    );
    if (index >= 0) reveal({ index, focus: "hunk" });
  }, [blocks, current, listRef, reveal]);

  // After TanStack has measured the destination, refine the estimate using the
  // exact line. Keep focus in the find input while stepping through results.
  useLayoutEffect(() => {
    const jump = pending.current;
    const root = listRef.current;
    if (!jump || !root) return;
    const block = root.querySelector<HTMLElement>(`[data-index="${jump.index}"]`);
    if (!block) return;
    pending.current = null;
    if ("line" in jump) {
      const line = findReviewLine(block, jump.line);
      if (!line) return;
      line.setAttribute("data-search-hit", "");
      marker.current = line;
      line.scrollIntoView({ block: "center", inline: "nearest", behavior: "instant" });
      return;
    }
    if ("column" in jump) {
      const lines = block.querySelectorAll<HTMLElement>(`[data-line^="${jump.column}:"]`);
      const line = lines[jump.last ? lines.length - 1 : 0];
      line?.focus({ preventScroll: true });
      line?.scrollIntoView({ block: "nearest", inline: "nearest" });
    } else if (jump.focus === "hunk") {
      block.querySelector<HTMLElement>("[data-hunk-id]")?.focus({ preventScroll: true });
    }
  }, [items, blocks, listRef, match, selected, current]);

  function crossBlock(event: KeyboardEvent<HTMLDivElement>, index: number) {
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    const { key, target } = event;
    if (
      !(target instanceof HTMLElement) ||
      !target.dataset.line ||
      !["ArrowDown", "ArrowUp", "Home", "End"].includes(key)
    )
      return;
    const column = target.dataset.line.split(":")[0]!;
    const up = key === "ArrowUp" || key === "Home";
    const step = up ? -1 : 1;
    const toEdge = key === "Home" || key === "End";
    const rows = event.currentTarget.querySelectorAll(`[data-line^="${column}:"]`);
    if (!toEdge && target !== rows[up ? 0 : rows.length - 1]) return;
    const hunk = blocks[index]!.file.hunks[0]?.id;
    let next = index;
    while (hunk && blocks[next + step]?.file.hunks[0]?.id === hunk) {
      next += step;
      if (!toEdge) break;
    }
    if (next === index) return;
    event.preventDefault();
    event.stopPropagation();
    reveal({ index: next, column, last: toEdge ? !up : up });
    // A neighbouring block can already be in the overscan range.
    list.scrollToIndex(next, { align: up ? "end" : "start" });
  }

  return (
    <div
      ref={listRef}
      data-slot="diff-review-files"
      style={{ "--diff-pane": `${paneWidth}px` } as CSSProperties}
      className="min-h-0 min-w-0 flex-1 overflow-y-auto overscroll-contain [overflow-anchor:none] [&_[data-search-hit]]:outline-2 [&_[data-search-hit]]:outline-offset-[-2px] [&_[data-search-hit]]:outline-foreground"
      onScroll={(event) => {
        const node = event.currentTarget;
        followRef.current = node.scrollHeight - node.scrollTop - node.clientHeight < 48;
        const top = list.getVirtualItemForOffset(node.scrollTop + 8);
        const id = top && blocks[top.index]?.file.id;
        if (id && id !== state.visibleFile) actions.setVisibleFile(id);
      }}
    >
      <div ref={contentRef} className="relative w-full" style={{ height: list.getTotalSize() }}>
        {items.map((item) => {
          const block = blocks[item.index]!;
          const { file, expanded } = block;
          // The file strip owns disclosure for the entire file. A deletion's
          // individual fragments must be open once the user expands it.
          const gap = hidden[item.index]!;
          const body: ReviewFile = file.status === "deleted" ? { ...file, status: "modified" } : file;
          return (
            <div
              key={item.key}
              data-index={item.index}
              ref={list.measureElement}
              onKeyDownCapture={(event) => crossBlock(event, item.index)}
              className="absolute inset-x-0 top-0"
              style={{ transform: `translateY(${item.start}px)` }}
            >
              {controls(file, block, () => setOpen((old) => new Map(old).set(file.id, !expanded)))}
              {gap > 0 && (
                <p className="flex h-6 items-center bg-foreground/3 px-3 text-[11px] leading-4 text-foreground/50">
                  {plural(gap, "unmodified line")}
                </p>
              )}
              {expanded && !canCompare(file) && (
                <DiffReviewFile
                  file={body}
                  className="transition-none starting:grid-rows-[1fr] starting:opacity-100 [&_[data-slot=diff-review-file-header]]:hidden [&_[data-slot=diff-review-gap]]:hidden [&_[data-slot=diff-review-hunk-header]]:hidden"
                />
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
}
