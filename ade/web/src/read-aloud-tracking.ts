import { useEffect, useRef, type RefObject } from "react";
import { readAloud } from "./read-aloud";

type Word = { node: Text; start: number; end: number; offset: number };

// Keep React's Markdown untouched, including links, code and text selection. Match from the end
// because "Read from here" speaks only a suffix, possibly with earlier copies of the same words.
function indexWords(source: Element, text: string, skipCode: boolean) {
  const nodes: Text[] = [];
  const walk = document.createTreeWalker(source, NodeFilter.SHOW_TEXT);
  for (let n = walk.nextNode(); n; n = walk.nextNode()) {
    const el = n.parentElement;
    if (
      !el ||
      el.closest("button,[aria-hidden=true],.sr-only,[data-find-ignore]") ||
      (skipCode && el.closest("pre,.transcript-code"))
    )
      continue;
    nodes.push(n as Text);
  }
  const words: Word[] = [];
  let end = text.length;
  for (const node of nodes.reverse()) {
    for (const match of Array.from(node.data.matchAll(/\S+/gu)).reverse()) {
      const at = text.lastIndexOf(match[0], end - match[0].length);
      if (at < 0 || at + match[0].length > end) continue;
      words.push({ node, start: match.index, end: match.index + match[0].length, offset: at });
      end = at;
      if (!end) return words.reverse();
    }
  }
  return words.reverse();
}

export function useReadingPosition(
  session: string,
  scroll: RefObject<HTMLDivElement | null>,
  rows: readonly { id: number }[],
  show: (index: number) => void,
  releaseEnd: () => void,
) {
  const latest = useRef({ rows, show, releaseEnd });
  useEffect(() => {
    latest.current = { rows, show, releaseEnd };
  });
  useEffect(() => {
    const root = scroll.current;
    if (!root) return;
    const reader = readAloud();
    const prefix = session + "-";
    const mine = (owner: string | null) =>
      !!owner && owner.startsWith(prefix) && /^\d+$/.test(owner.slice(prefix.length));
    let words: Word[] = [];
    let spoken = "";
    let source: Element | null = null;
    let frame = 0;
    let highlight: Highlight | undefined;
    const clear = () => {
      if (highlight && CSS.highlights?.get("read-aloud") === highlight) CSS.highlights.delete("read-aloud");
      highlight = undefined;
    };
    const update = (retry = true) => {
      cancelAnimationFrame(frame);
      const state = reader.state();
      const { owner, text, offset, detached } = state;
      clear();
      if (!owner || !mine(owner)) {
        source = null;
        words = [];
        spoken = "";
        return;
      }
      if (
        !source?.isConnected ||
        spoken !== text ||
        source.closest("[data-reading-id]")?.getAttribute("data-reading-id") !== owner
      ) {
        const index = latest.current.rows.findIndex((row) => prefix + row.id === owner);
        if (index < 0) return;
        source = root.querySelector('[data-index="' + index + '"] [data-cite-source]');
        if (!source) {
          if (!detached && retry) {
            latest.current.show(index);
            frame = requestAnimationFrame(() => update(false));
          }
          return;
        }
        words = indexWords(source, text, state.skipCode ?? true);
        spoken = text;
      }
      const word = words.find((w) => w.offset + w.end - w.start > offset);
      if (!word || !word.node.isConnected) return;
      const range = document.createRange();
      range.setStart(word.node, word.start);
      range.setEnd(word.node, word.end);
      if (CSS.highlights) {
        highlight = new Highlight(range);
        CSS.highlights.set("read-aloud", highlight);
      }
      if (detached) return;
      latest.current.releaseEnd();
      const box = range.getBoundingClientRect();
      const view = root.getBoundingClientRect();
      if (box.top < view.top + 12 || box.bottom > view.bottom - 12)
        root.scrollTop += box.top - view.top - view.height / 3;
    };
    const manual = () => {
      if (mine(reader.state().owner)) reader.follow(false);
    };
    const key = (e: KeyboardEvent) => {
      if (["PageUp", "PageDown", "Home", "End", "ArrowUp", "ArrowDown", " "].includes(e.key)) manual();
    };
    const press = (e: PointerEvent) => {
      if (e.target === root) manual();
    };
    const seek = (e: MouseEvent) => {
      if (
        e.button !== 0 ||
        e.detail > 1 ||
        e.defaultPrevented ||
        e.metaKey ||
        e.altKey ||
        e.ctrlKey ||
        e.shiftKey ||
        window.getSelection()?.isCollapsed === false
      )
        return;
      const target = e.target;
      const state = reader.state();
      if (
        !(target instanceof Element) ||
        !source?.contains(target) ||
        !state.owner ||
        target.closest("a,button,input,textarea,select,[role=button],[contenteditable=true]")
      )
        return;
      const [node, at] = caretAt(e.clientX, e.clientY) ?? [];
      if (!node || at === undefined) return;
      const word = words.find((w) => w.node === node && w.start <= at && at <= w.end);
      if (!word) return;
      const bounds = document.createRange();
      bounds.setStart(word.node, word.start);
      bounds.setEnd(word.node, word.end);
      if (
        !Array.from(bounds.getClientRects()).some(
          (r) => r.left <= e.clientX && e.clientX <= r.right && r.top <= e.clientY && e.clientY <= r.bottom,
        )
      )
        return;
      reader.read(state.owner, state.text, { plain: true, from: word.offset });
    };
    const unsubscribe = reader.subscribe(update);
    root.addEventListener("wheel", manual, { passive: true });
    root.addEventListener("touchmove", manual, { passive: true });
    root.addEventListener("keydown", key);
    root.addEventListener("pointerdown", press);
    root.addEventListener("click", seek);
    return () => {
      unsubscribe();
      root.removeEventListener("wheel", manual);
      root.removeEventListener("touchmove", manual);
      root.removeEventListener("keydown", key);
      root.removeEventListener("pointerdown", press);
      root.removeEventListener("click", seek);
      clear();
      cancelAnimationFrame(frame);
      if (mine(reader.state().owner)) reader.stop();
    };
  }, [scroll, session]);
}

/** The text node under a point and the place in it. */
function caretAt(x: number, y: number): [node: Node, offset: number] | null {
  // Safari has caretPositionFromPoint only from 26.2.
  if (!document.caretPositionFromPoint) {
    const range = document.caretRangeFromPoint(x, y);
    return range && [range.startContainer, range.startOffset];
  }
  const point = document.caretPositionFromPoint(x, y);
  return point && [point.offsetNode, point.offset];
}
