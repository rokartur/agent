import {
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

// Keep the full result count, but only allocate DOM ranges for matches near the viewport.
function highlightVisible(list: HTMLElement, lines: HitLine[], needle: string) {
  const highlight = CSS.highlights.get("diff-find") ?? new Highlight();
  CSS.highlights.set("diff-find", highlight);
  const byFile = new Map<string, Map<string, HitLine>>();
  for (const line of lines) {
    const rows = byFile.get(line.file) ?? new Map<string, HitLine>();
    rows.set(`${line.side}:${line.line}`, line);
    byFile.set(line.file, rows);
  }
  const candidates = new Map<Element, HitLine>();
  const painted = new Map<Element, Range[]>();
  const clear = (element: Element) => {
    for (const range of painted.get(element) ?? []) highlight.delete(range);
    painted.delete(element);
  };
  const observer = new IntersectionObserver(
    (entries) => {
      for (const entry of entries) {
        clear(entry.target);
        const line = candidates.get(entry.target);
        if (!entry.isIntersecting || !line) continue;
        const element = entry.target.querySelector<HTMLElement>('[data-slot="code-line-content"]');
        if (!element) continue;
        const ranges: Range[] = [];
        for (let at = line.text.indexOf(needle); at >= 0; at = line.text.indexOf(needle, at + needle.length)) {
          const range = textRange(element, at, at + needle.length);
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
    candidates.clear();
  };
  const bind = () => {
    reset();
    for (const file of list.querySelectorAll<HTMLElement>("[data-file-id]")) {
      const rows = byFile.get(file.dataset.fileId!);
      if (!rows) continue;
      for (const element of file.querySelectorAll<HTMLElement>("[data-line]")) {
        const line = rows.get(`new:${element.dataset.newLine}`) ?? rows.get(`old:${element.dataset.oldLine}`);
        if (line) {
          candidates.set(element, line);
          observer.observe(element);
        }
      }
    }
  };
  bind();
  const mutations = new MutationObserver(bind);
  mutations.observe(list, { childList: true, subtree: true, characterData: true });
  return () => {
    mutations.disconnect();
    reset();
  };
}

export function SearchableDiff() {
  const {
    state: { review, listRef, layout },
  } = useDiffReviewSurface();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(-1);
  const input = useRef<HTMLInputElement>(null);
  const toggle = useRef<HTMLDivElement>(null);
  const needle = open ? fold(query) : "";
  const { lines, count } = useMemo(() => search(review.files, needle), [review.files, needle]);
  useLayoutEffect(() => {
    if (listRef.current && lines.length) return highlightVisible(listRef.current, lines, needle);
  }, [listRef, lines, needle]);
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
        <DiffReviewFiles renderItem={(file) => <DiffReviewFile file={file} reveal={file.id === hit?.file} />} />
      </DiffReviewBody>
    </div>
  );
}
