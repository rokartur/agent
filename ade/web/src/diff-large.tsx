import { canCompare } from "./review-image";
import {
  DiffReviewFile,
  useDiffReviewSurface,
  type DiffHunk,
  type DiffView,
  type ReviewFile,
} from "@rokartur/ui/diff-review";
import { cn } from "cn";
import { useVirtualizer, type Range as VisibleRange } from "@tanstack/react-virtual";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type ReactNode,
} from "react";
import "./diff-body.css";
import { linesAfter, type Reveal } from "./diff-context";
import { useDiffDecoration } from "./diff-decoration";
import { DiffGap } from "./diff-gap";
import { blockForMatch, diffBlocks, linesBefore, type DiffBlock } from "./diff-large-model";
import { SplitBar } from "./diff-split-bar";
import { useRowCopy, withPinned } from "./file-row-copy";
import { spanText } from "./file-row-text";
import type { DiffSearchMatch } from "./review-model";
import { useDevicePreferences } from "./settings-store";

type Header = (file: ReviewFile, block: DiffBlock, toggle: () => void) => ReactNode;
type Gaps = {
  /** How many lines the file has, once it was read. */
  total: (file: ReviewFile) => number | undefined;
  reveal: (file: ReviewFile, index: number, how: Reveal) => void;
};
const NOBODY: Record<string, number[]> = {};
const NONE: ReadonlySet<string> = new Set();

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

/** Lines wrap as the device prefers until the diff's own button says otherwise. */
export function usePreferredWrap() {
  const { actions } = useDiffReviewSurface();
  const { wordWrap } = useDevicePreferences();
  const setWrap = useRef(actions.setWrap);
  useLayoutEffect(() => setWrap.current(wordWrap), [wordWrap]);
}

const HEADER = 32;
const GAP = 24;
const LINE = 20;
const AFTER_FILE = 8;

/** DiffReviewRoot owns all files, their counts, hunk ids and comments. Only
 * actual rows in and around the viewport need DOM nodes and syntax tokens. */
export function LargeDiffFiles({
  collapsed,
  match,
  header,
  preview,
  gaps,
  hunkActions,
  folded = NONE,
  selected,
  needle = "",
  markWhitespace = false,
  agentLines = NOBODY,
}: {
  match: DiffSearchMatch | null;
  /** The row over a file's lines, which stays at the top while they pass. */
  header: Header;
  /** Drawn in place of the lines of a file that has none to show. */
  preview?: (file: ReviewFile) => ReactNode;
  /** Shows the unchanged lines a patch leaves out; without it their number alone is told. */
  gaps?: Gaps;
  /** What Git can do with the change a block starts with, over its first line while the pointer is on it. */
  hunkActions?: (file: ReviewFile, block: DiffBlock) => ReactNode;
  collapsed: boolean;
  /** Paths that stay folded until opened by hand. */
  folded?: ReadonlySet<string>;
  selected: { path: string } | null;
  needle?: string;
  markWhitespace?: boolean;
  agentLines?: Record<string, number[]>;
}) {
  const { state, actions } = useDiffReviewSurface();
  const { review, layout, wrap, hideWhitespace, contentRef, followRef } = state;
  const splitScroll = layout === "split" && !wrap;
  const listRef = useRef<HTMLDivElement>(null);
  // The kit forces one column on a list under 600 px it measured as it mounted; given the list later it keeps the choice.
  const kitList = state.listRef;
  useEffect(() => {
    kitList.current = listRef.current;
    return () => {
      kitList.current = null;
    };
  }, [kitList]);
  useDiffDecoration(listRef, needle, markWhitespace, match, agentLines);
  const [opened, setOpened] = useState<string | null>(null);
  const [byHand, setOpen] = useState<ReadonlyMap<string, boolean>>(new Map());
  // Folding or unfolding a path anew outdoes what was done to it by hand before.
  const [knownFolded, setKnownFolded] = useState(folded);
  if (knownFolded !== folded) {
    setKnownFolded(folded);
    setOpen(new Map([...byHand].filter(([id]) => knownFolded.has(id) === folded.has(id))));
  }
  const open = useMemo(
    () =>
      new Map([
        ...review.files.filter(({ path }) => folded.has(path)).map(({ id }) => [id, false] as const),
        ...byHand,
      ]),
    [review.files, folded, byHand],
  );
  const blocks = useMemo(
    () => diffBlocks(review.files, layout, open, collapsed),
    [review.files, layout, open, collapsed],
  );
  const files = useMemo(() => new Map(review.files.map((file) => [file.id, file])), [review.files]);
  /** The first and the last block of each file. */
  const spans = useMemo(() => {
    const spans = new Map<string, { from: number; to: number }>();
    for (const [index, { file }] of blocks.entries())
      spans.set(file.id, { from: spans.get(file.id)?.from ?? index, to: index });
    return spans;
  }, [blocks]);
  const hidden = useMemo(
    () =>
      blocks.map(({ file, hunkIndex, continuation, expanded }, index) => {
        const whole = files.get(file.id)!;
        if (!expanded || !whole.hunks.length) return { before: 0, after: 0 };
        const last = gaps && spans.get(file.id)!.to === index;
        return {
          before: continuation ? 0 : linesBefore(whole.hunks, hunkIndex),
          after: last ? linesAfter(whole, gaps.total(whole)) : 0,
        };
      }),
    [files, spans, blocks, gaps],
  );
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
      const { before, after } = hidden[index]!;
      const rest = spans.get(block.file.id)!.to === index ? AFTER_FILE : 0;
      const gaps = (before ? GAP : 0) + (after === 0 ? 0 : GAP);
      return (block.first ? HEADER : 0) + gaps + rest + Math.max(1, block.file.rows) * LINE;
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
      if (offset && listRef.current) listRef.current.scrollTop = offset[0] - (blocks[jump.index]!.first ? 0 : HEADER);
    },
    [list, listRef, blocks],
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

  /** The file's own box spans all its blocks, so its header sticks until the last of them has passed. */
  function fileHeader(id: string) {
    const { from, to } = spans.get(id)!;
    const first = blocks[from]!;
    const top = list.measurementsCache[from]!.start;
    return (
      <div
        key={`file:${id}`}
        className="pointer-events-none absolute inset-x-0"
        style={{ top, height: list.measurementsCache[to]!.end - top }}
      >
        <div className="pointer-events-auto sticky top-0 z-3">
          {header(first.file, first, () => {
            setOpen((old) => new Map(old).set(id, !first.expanded));
            setOpened(first.expanded ? null : id);
          })}
        </div>
      </div>
    );
  }

  return (
    <div
      ref={listRef}
      data-slot="diff-review-files"
      data-split-scroll={splitScroll || undefined}
      style={{ "--diff-pane": "100cqi", scrollPaddingTop: HEADER } as CSSProperties}
      className="diff-body @container min-h-0 min-w-0 flex-1 overflow-y-auto overscroll-contain [overflow-anchor:none] [&_[data-search-hit]]:outline-2 [&_[data-search-hit]]:outline-offset-[-2px] [&_[data-search-hit]]:outline-foreground"
      onScroll={(event) => {
        const node = event.currentTarget;
        followRef.current = node.scrollHeight - node.scrollTop - node.clientHeight < 48;
        const top = list.getVirtualItemForOffset(node.scrollTop + 8);
        const id = top && blocks[top.index]?.file.id;
        if (id && id !== state.visibleFile) actions.setVisibleFile(id);
      }}
    >
      <div ref={contentRef} className="relative w-full" style={{ height: list.getTotalSize() }}>
        {items.flatMap((item, at) => {
          const block = blocks[item.index]!;
          const { file, expanded } = block;
          const { before, after } = hidden[item.index]!;
          // The file strip owns disclosure for the entire file. A deletion's
          // individual fragments must be open once the user expands it.
          const body: ReviewFile = file.status === "deleted" ? { ...file, status: "modified" } : file;
          const lines = (
            <div
              key={item.key}
              data-index={item.index}
              ref={list.measureElement}
              onKeyDownCapture={(event) => crossBlock(event, item.index)}
              className={cn(
                "group/block absolute inset-x-0 top-0",
                expanded && spans.get(file.id)!.to === item.index && "pb-2",
              )}
              style={{ transform: `translateY(${item.start}px)` }}
            >
              {block.first && <div style={{ height: HEADER }} />}
              {expanded && preview?.(file)}
              <div
                className="relative"
                data-opened={opened === file.id ? "" : undefined}
                onAnimationEnd={() => setOpened(null)}
              >
                {hunkActions?.(file, block)}
                {before > 0 && (
                  <DiffGap
                    lines={before}
                    at={block.hunkIndex ? "middle" : "start"}
                    onReveal={gaps && ((how) => gaps.reveal(files.get(file.id)!, block.hunkIndex, how))}
                  />
                )}
                {expanded && !canCompare(file) && (
                  <DiffReviewFile
                    file={body}
                    className="transition-none starting:grid-rows-[1fr] starting:opacity-100 [&_[data-slot=diff-review-file-header]]:hidden [&_[data-slot=diff-review-gap]]:hidden [&_[data-slot=diff-review-hunk-header]]:hidden"
                  />
                )}
                {after !== 0 && (
                  <DiffGap
                    lines={after}
                    at="end"
                    onReveal={(how) => gaps!.reveal(files.get(file.id)!, block.hunkIndex + 1, how)}
                  />
                )}
              </div>
            </div>
          );
          const above = items[at - 1];
          return above && blocks[above.index]!.file.id === file.id ? [lines] : [fileHeader(file.id), lines];
        })}
      </div>
      {splitScroll && <SplitBar />}
    </div>
  );
}
