import { useLayoutEffect, type RefObject } from "react";
import { translate } from "./internationalization";
import type { DiffSearchMatch } from "./review-model";

const fold = (text: string) => text.replace(/[A-Z]+/g, (part) => part.toLowerCase());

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

// Shiki replaces the text nodes after loading its grammar, and the virtual list
// recycles rows. Bind ranges to the mounted cells only and release them on unmount.
export function useDiffDecoration(
  listRef: RefObject<HTMLElement | null>,
  needle: string,
  marks: boolean,
  match: DiffSearchMatch | null,
  authors: Record<string, number[]>,
) {
  useLayoutEffect(() => {
    const list = listRef.current;
    if (!list) return;
    const selector = '[data-slot="code-line-content"]';
    const clearMatches = needle
      ? highlightVisible(list, "diff-find", selector, (text) => occurrences(text, fold(needle)))
      : undefined;
    const clearMarks = marks ? highlightVisible(list, "diff-whitespace", selector, whitespaceSpans) : undefined;
    const current = CSS.highlights.get("diff-find-current") ?? new Highlight();
    current.priority = 1;
    CSS.highlights.set("diff-find-current", current);
    let active: Range | undefined;
    let last: Element | undefined;
    const written = new Map(Object.entries(authors).map(([path, lines]) => [path, new Set(lines)]));
    function paint() {
      if (active) current.delete(active);
      for (const row of list!.querySelectorAll<HTMLElement>("[data-line]")) {
        const gutter = row.querySelector<HTMLElement>("[data-slot=code-line-gutter]");
        if (!gutter) continue;
        const column = row.dataset.line?.split(":")[0];
        const file = row.closest<HTMLElement>("[data-file-id]")?.dataset.fileId;
        if (!file) continue;
        const number = (fromEnd: number) => gutter.children[gutter.children.length - fromEnd]?.textContent?.trim();
        const old = column === "unified" ? number(3) : column === "old" ? number(2) : undefined;
        const next = column === "old" ? undefined : number(2);
        if (old) row.dataset.oldLine = old;
        else delete row.dataset.oldLine;
        if (next) row.dataset.newLine = next;
        else delete row.dataset.newLine;
        const mark = gutter.querySelector("[data-agent-mark]");
        if (next && written.get(file)?.has(Number(next))) {
          if (!mark) {
            const dot = document.createElement("span");
            dot.dataset.agentMark = "";
            dot.setAttribute("role", "img");
            dot.title = translate("Written by the agent");
            dot.setAttribute("aria-label", dot.title);
            dot.className = "absolute start-1 top-2.5 size-1.5 rounded-full bg-accent forced-colors:border";
            gutter.prepend(dot);
          }
        } else mark?.remove();
        if (!match || file !== match.filePath || String(match.lineNumber) !== (match.side === "old" ? old : next))
          continue;
        const element = row.querySelector<HTMLElement>(selector);
        if (!element) continue;
        const start = match.offset ?? 0;
        active = textRange(element, start, start + needle.length);
        if (!active) continue;
        current.add(active);
        if (last !== element) {
          last = element;
          element.scrollIntoView({ block: "center", inline: "nearest", behavior: "instant" });
          const own = element.closest<HTMLElement>(".overflow-x-auto");
          const scroll = own ?? list!.querySelector<HTMLElement>("[data-split-bar]");
          if (scroll) {
            const box = active.getBoundingClientRect();
            const bounds = (own ?? row).getBoundingClientRect();
            const left = bounds.left + gutter.getBoundingClientRect().width;
            if (box.left < left || box.right > bounds.right) scroll.scrollLeft += box.left - left;
          }
        }
      }
    }
    const observer = new MutationObserver(paint);
    observer.observe(list, { subtree: true, childList: true, characterData: true });
    paint();
    return () => {
      observer.disconnect();
      clearMatches?.();
      clearMarks?.();
      if (active) current.delete(active);
    };
  }, [listRef, needle, marks, match, authors]);
}
