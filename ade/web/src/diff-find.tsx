import {
  DiffGutterMarkerContext,
  DiffReviewBody,
  DiffReviewCounts,
  DiffReviewFile,
  DiffReviewFiles,
  DiffReviewSidebar,
  DiffReviewTitle,
  DiffReviewToolbar,
  DiffReviewViewOptions,
  DiffReviewViewToggle,
  useDiffReviewSurface,
  type ReviewFile,
} from "@rokartur/ui/diff-review";
import { useLayoutEffect, useMemo, useRef, useState } from "react";
import { FindBar } from "./find-bar";
import { IconButton } from "./icon";
import { LargeDiffFile, type LargeDiffHit } from "./diff-large";

type HitLine = { file: string; side: "old" | "new"; line: number; text: string; first: number };

// ASCII folding preserves UTF-16 offsets for the range drawn across Shiki's token spans.
const fold = (text: string) => text.replace(/[A-Z]+/g, (part) => part.toLowerCase());

function search(files: ReviewFile[], needle: string) {
  const lines: HitLine[] = [];
  let count = 0;
  if (!needle) return { lines, count };
  for (const file of files) {
    for (const hunk of file.hunks) {
      for (const row of hunk.rows) {
        const text = fold(row.text);
        const first = count;
        for (let at = text.indexOf(needle); at >= 0; at = text.indexOf(needle, at + needle.length)) count++;
        const line = row.new ?? row.old;
        if (count > first && line !== undefined)
          lines.push({ file: file.id, side: row.new === undefined ? "old" : "new", line, text, first });
      }
    }
  }
  return { lines, count };
}

function textRange(element: HTMLElement, start: number, end: number) {
  const walk = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
  const range = document.createRange();
  let offset = 0;
  for (let node = walk.nextNode(); node; node = walk.nextNode()) {
    const next = offset + (node as Text).length;
    if (offset <= start && start < next) range.setStart(node, start - offset);
    if (offset < end && end <= next) {
      range.setEnd(node, end - offset);
      return range;
    }
    offset = next;
  }
}

type Span = [start: number, end: number];

function* occurrences(text: string, needle: string): Generator<Span> {
  const folded = fold(text);
  for (let at = folded.indexOf(needle); at >= 0; at = folded.indexOf(needle, at + needle.length)) {
    yield [at, at + needle.length];
  }
}

function* whitespaceSpans(text: string): Generator<Span> {
  let trailing = text.length;
  while (trailing && (text[trailing - 1] === " " || text[trailing - 1] === "\t")) trailing--;
  for (let at = text.indexOf("\t"); at >= 0 && at < trailing; at = text.indexOf("\t", at + 1)) yield [at, at + 1];
  if (trailing < text.length) yield [trailing, text.length];
}

// Only allocate DOM ranges for visible lines. Redraw if Shiki replaces their text nodes.
function highlightVisible(list: HTMLElement, name: string, selector: string, spans: (text: string) => Iterable<Span>) {
  const highlight = CSS.highlights.get(name) ?? new Highlight();
  highlight.priority = name === "diff-whitespace" ? -1 : 0;
  CSS.highlights.set(name, highlight);
  const painted = new Map<Element, Range[]>();
  const clear = (element: Element) => {
    for (const range of painted.get(element) ?? []) highlight.delete(range);
    painted.delete(element);
  };
  const observer = new IntersectionObserver(
    (entries) => {
      for (const entry of entries) {
        clear(entry.target);
        if (!entry.isIntersecting) continue;
        const element = entry.target as HTMLElement;
        const ranges: Range[] = [];
        for (const [start, end] of spans(element.textContent)) {
          const range = textRange(element, start, end);
          if (range) {
            highlight.add(range);
            ranges.push(range);
          }
        }
        painted.set(entry.target, ranges);
      }
    },
    { root: list },
  );
  const reset = () => {
    observer.disconnect();
    for (const element of painted.keys()) clear(element);
  };
  const bind = () => {
    reset();
    for (const element of list.querySelectorAll(selector)) observer.observe(element);
  };
  bind();
  const mutations = new MutationObserver(bind);
  mutations.observe(list, { childList: true, subtree: true, characterData: true });
  return () => {
    mutations.disconnect();
    reset();
  };
}

function AttributedFile({
  file,
  lines,
  reveal,
  hit,
}: {
  file: ReviewFile;
  lines?: number[];
  reveal: boolean;
  hit?: LargeDiffHit;
}) {
  const {
    state: { largeDiffLines, layout },
  } = useDiffReviewSurface();
  const marker = useMemo(() => {
    if (!Array.isArray(lines) || !lines.length) return null;
    const written = new Set(lines);
    return (_old?: number, current?: number) =>
      current !== undefined && written.has(current) ? (
        <span
          role="img"
          aria-label="Written by the agent"
          title="Written by the agent"
          className="absolute start-1 top-2.5 size-1.5 rounded-full bg-accent forced-colors:border"
        />
      ) : null;
  }, [lines]);
  if (layout === "unified" && !file.binary && file.added + file.removed > largeDiffLines) {
    return <LargeDiffFile file={file} lines={lines} reveal={reveal} hit={hit} />;
  }
  return (
    <DiffGutterMarkerContext.Provider value={marker}>
      <DiffReviewFile file={file} reveal={reveal} />
    </DiffGutterMarkerContext.Provider>
  );
}

export function SearchableDiff({ agentLines }: { agentLines: Record<string, number[] | undefined> }) {
  const {
    state: { review, listRef, layout },
  } = useDiffReviewSurface();
  const [open, setOpen] = useState(false);
  const [whitespace, setWhitespace] = useState(false);
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(-1);
  const input = useRef<HTMLInputElement>(null);
  const toggle = useRef<HTMLDivElement>(null);
  const needle = open ? fold(query) : "";
  const { lines, count } = useMemo(() => search(review.files, needle), [review.files, needle]);
  useLayoutEffect(() => {
    if (listRef.current && count)
      return highlightVisible(
        listRef.current,
        "diff-find",
        '[data-slot="diff-review-hunk"] [data-slot="code-line-content"]',
        (text) => occurrences(text, needle),
      );
  }, [listRef, count, needle]);
  useLayoutEffect(() => {
    if (listRef.current && whitespace)
      return highlightVisible(listRef.current, "diff-whitespace", '[data-slot="code-line-content"]', whitespaceSpans);
  }, [listRef, whitespace]);
  const active = index < count ? index : -1;
  const hit = active < 0 ? undefined : lines.findLast((line) => line.first <= active);
  const close = () => {
    setOpen(false);
    setIndex(-1);
    toggle.current?.querySelector("button")?.focus();
  };
  useLayoutEffect(() => {
    if (open) input.current?.select();
  }, [open]);
  useLayoutEffect(() => {
    if (!hit || !listRef.current) return;
    const file = listRef.current.querySelector(`[data-file-id="${CSS.escape(hit.file)}"]`);
    if (!file) return;
    let offset = hit.text.indexOf(needle);
    for (let i = hit.first; i < active; i++) offset = hit.text.indexOf(needle, offset + needle.length);
    const selector = `[data-${hit.side}-line="${hit.line}"] [data-slot="code-line-content"]`;
    const highlight = CSS.highlights.get("diff-find-current") ?? new Highlight();
    highlight.priority = 1;
    CSS.highlights.set("diff-find-current", highlight);
    let range: Range | undefined;
    let scrolled = false;
    const draw = () => {
      if (range) highlight.delete(range);
      const element = file.querySelector<HTMLElement>(selector);
      if (!element) return;
      range = textRange(element, offset, offset + needle.length);
      if (!range) return;
      highlight.add(range);
      if (!scrolled) {
        element.scrollIntoView({ block: "center", inline: "nearest" });
        const scroller = element.closest<HTMLElement>(".overflow-x-auto");
        if (scroller) {
          const box = range.getBoundingClientRect();
          const viewport = scroller.getBoundingClientRect();
          const gutter = element.parentElement?.querySelector('[data-slot="code-line-gutter"]');
          const start = viewport.left + (gutter?.getBoundingClientRect().width ?? 0);
          if (box.left < start || box.right > viewport.right) scroller.scrollLeft += box.left - start;
        }
        scrolled = true;
      }
    };
    draw();
    // Highlighting can replace the original text node after a grammar loads.
    const observer = new MutationObserver(draw);
    observer.observe(file, { childList: true, characterData: true, subtree: true });
    return () => {
      observer.disconnect();
      if (range) highlight.delete(range);
    };
  }, [hit, active, needle, listRef, layout]);

  return (
    <div
      className="relative flex min-h-0 flex-1 flex-col"
      onKeyDownCapture={(e) => {
        if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "f" && !e.altKey && !e.shiftKey) {
          e.preventDefault();
          e.stopPropagation();
          setOpen(true);
          input.current?.select();
        }
      }}
    >
      <DiffReviewToolbar>
        <DiffReviewTitle />
        <DiffReviewCounts />
        <div ref={toggle}>
          <IconButton
            icon="search"
            label="Find in diff"
            pressed={open}
            onClick={() => (open ? close() : setOpen(true))}
          />
        </div>
        <IconButton
          icon="eye"
          label="Mark tabs and trailing whitespace"
          pressed={whitespace}
          onClick={() => setWhitespace((value) => !value)}
        />
        <DiffReviewViewToggle />
        <DiffReviewViewOptions />
      </DiffReviewToolbar>
      {open && (
        <div className="relative z-10">
          <FindBar
            label="Find in diff"
            inputRef={input}
            query={query}
            count={active < 0 ? String(count) : `${active + 1}/${count}`}
            onQuery={(next) => {
              setQuery(next);
              setIndex(-1);
            }}
            onStep={(by) => {
              if (count) setIndex(active < 0 ? (by > 0 ? 0 : count - 1) : (active + by + count) % count);
            }}
            onClose={close}
          />
        </div>
      )}
      <DiffReviewBody>
        <DiffReviewSidebar />
        <DiffReviewFiles
          renderItem={(file) => (
            <AttributedFile
              file={file}
              lines={agentLines[file.path]}
              reveal={file.id === hit?.file}
              hit={file.id === hit?.file && hit ? { side: hit.side, line: hit.line } : undefined}
            />
          )}
        />
      </DiffReviewBody>
    </div>
  );
}
