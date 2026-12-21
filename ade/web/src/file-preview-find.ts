// Find in a preview (T3's RenderedMarkdownFind and threadSearch): case aside, a run of whitespace in the query matches
// any run of whitespace, matches do not overlap, stepping wraps. Highlights use the CSS Custom Highlight API, so the
// rendered DOM is never rewritten.

const escape = (text: string) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** A regular expression for `query`, or null for an empty one. */
export function findPattern(query: string): RegExp | null {
  const words = query.trim().split(/\s+/).filter(Boolean);
  if (words.length === 0) return null;
  return new RegExp(words.map(escape).join("\\s+"), "giu");
}

/** `[start, end)` of each match of `query` in `text`. */
export function occurrences(text: string, query: string): [number, number][] {
  const pattern = findPattern(query);
  if (!pattern) return [];
  const found: [number, number][] = [];
  for (const match of text.matchAll(pattern)) found.push([match.index, match.index + match[0].length]);
  return found;
}

/** The next match index after `active` in `direction`, wrapping; null when there are none. */
export function stepMatch(active: number | null, direction: 1 | -1, count: number): number | null {
  if (count === 0) return null;
  if (active === null) return direction > 0 ? 0 : count - 1;
  return (((active + direction) % count) + count) % count;
}

/** The find field's count, as T3's `formatThreadFindCount`. */
export function findCount(query: string, count: number, active: number | null) {
  if (!query.trim()) return "";
  if (count === 0) return "No results";
  if (active === null) return count === 1 ? "1 result" : `${count} results`;
  return `${active + 1} of ${count}`;
}

const ALL = "ade-file-find";
const CURRENT = "ade-file-find-current";

type HighlightRegistry = { set(name: string, value: unknown): void; delete(name: string): void };

function registry(): { highlights: HighlightRegistry; Highlight: new (...ranges: Range[]) => unknown } | null {
  const css = (globalThis as { CSS?: { highlights?: HighlightRegistry } }).CSS;
  const Highlight = (globalThis as { Highlight?: new (...ranges: Range[]) => unknown }).Highlight;
  return css?.highlights && Highlight ? { highlights: css.highlights, Highlight } : null;
}

/** The ranges of every match of `query` in the text of `root`, in document order. */
export function rangesIn(root: Element, query: string): Range[] {
  const pattern = findPattern(query);
  if (!pattern) return [];
  const walker = root.ownerDocument.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const nodes: Text[] = [];
  let text = "";
  const offsets: number[] = [];
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const parent = node.parentElement;
    if (parent?.closest("[data-find-skip]")) continue;
    nodes.push(node as Text);
    offsets.push(text.length);
    text += node.nodeValue ?? "";
  }
  const locate = (at: number): [Text, number] => {
    let low = 0;
    let high = nodes.length - 1;
    while (low < high) {
      const mid = (low + high + 1) >>> 1;
      if (offsets[mid]! <= at) low = mid;
      else high = mid - 1;
    }
    return [nodes[low]!, at - offsets[low]!];
  };
  const ranges: Range[] = [];
  for (const [start, end] of occurrences(text, query)) {
    const range = root.ownerDocument.createRange();
    const [startNode, startOffset] = locate(start);
    const [endNode, endOffset] = locate(end - 1);
    range.setStart(startNode, startOffset);
    range.setEnd(endNode, endOffset + 1);
    ranges.push(range);
  }
  return ranges;
}

/** Static documents can reveal the active range even without the Highlight API. */
export function paintMatches(ranges: Range[], active: number | null, { reveal = true } = {}) {
  const api = registry();
  if (api) {
    api.highlights.set(ALL, new api.Highlight(...ranges));
    if (active !== null && ranges[active]) api.highlights.set(CURRENT, new api.Highlight(ranges[active]));
    else api.highlights.delete(CURRENT);
  }
  if (reveal && active !== null) {
    ranges[active]?.startContainer.parentElement?.scrollIntoView({ block: "center", inline: "nearest" });
  }
}

export function clearMatches() {
  const api = registry();
  api?.highlights.delete(ALL);
  api?.highlights.delete(CURRENT);
}
