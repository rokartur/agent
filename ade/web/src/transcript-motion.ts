import type { Virtualizer } from "@tanstack/react-virtual";
import { useLayoutEffect, useRef, type RefObject } from "react";
import { ghostOf } from "./list-motion";
import { ease, ms, play, still } from "./motion";
import type { Row } from "./thread";

type Drawn = { element: HTMLElement; start: number; size: number };

type Before = {
  /** Where the top of each row is seen, whether it is drawn or not. */
  tops: ReadonlyMap<number, number>;
  drawn: { id: number; element: HTMLElement; size: number }[];
  footer?: number;
};

type Options = {
  session: string;
  list: readonly Row[];
  virtual: Virtualizer<HTMLDivElement, Element>;
  /** Under the last row. */
  footer: RefObject<HTMLElement | null>;
  loaded: boolean;
  replayedTo: number;
  /** The open request. */
  asked?: number;
};

/**
 * The rows of a thread that move: a new one at its tail arrives, the record of an answer fades in where the request
 * was, and what a press opens or closes glides the others to their places. Scrolling moves none.
 * `hold` is called at the press, before the change.
 */
export function useRowMotion({ session, list, virtual, footer, loaded, replayedTo, asked }: Options) {
  const rowOf = (id: number) => virtual.elementsCache.get(id) as HTMLElement | undefined;

  /** A row that is gone, where it was. */
  const fadeOut = ({ element, start, size }: Drawn) => {
    const mounted = virtual.getVirtualItems().find(({ key }) => rowOf(key as number));
    // The copy of a frame would load its page again.
    if (still() || !mounted || element.querySelector("iframe")) return;
    const ghost = ghostOf({ element, left: 0, width: virtual.scrollElement!.clientWidth }, { start, size });
    rowOf(mounted.key as number)!.parentElement!.append(ghost);
    play(ghost, [{ opacity: 1 }, { opacity: 0 }], { duration: ms.exit, ease: ease.exit })!.onfinish = () =>
      ghost.remove();
  };

  const seen = useRef<{ session: string; newest: number } | null>(null);
  useLayoutEffect(() => {
    if (list.length === 0 && !loaded) return;
    const before = seen.current;
    seen.current = { session, newest: newestOf(list, replayedTo) };
    if (!loaded || before?.session !== session) return;
    for (const { index } of virtual.getVirtualItems()) {
      const row = list[index]!;
      if (row.id > before.newest) arrive(rowOf(row.id)?.firstElementChild, row.kind === "user");
    }
  }, [session, list, loaded, replayedTo]);

  const waited = useRef<{ session: string; asked?: number; card?: Drawn }>({ session });
  useLayoutEffect(() => {
    const before = waited.current;
    const item = asked === undefined ? undefined : virtual.getVirtualItems().find(({ key }) => key === asked);
    const card = item && { element: rowOf(asked!)!, start: item.start, size: item.size };
    waited.current = { session, asked, card };
    if (before.session !== session || before.asked === undefined || before.asked === asked) return;
    // The virtualizer still knows a row that this very commit took away.
    const record = rowOf(before.asked);
    if (record?.isConnected)
      play(record.firstElementChild!, [{ opacity: 0 }, {}], { duration: ms.standard, ease: ease.enter });
    // An answer that the call itself tells has no record.
    else if (before.card) fadeOut(before.card);
  });

  const before = useRef<Before | null>(null);
  const gliding = useRef(new Map<HTMLElement, { animation: Animation; from: number }>());
  const offsetOf = (element: HTMLElement) => {
    const glide = gliding.current.get(element);
    return glide ? glide.from * (1 - (glide.animation.effect?.getComputedTiming().progress ?? 1)) : 0;
  };
  const glide = (element: HTMLElement, from: number) => {
    gliding.current.get(element)?.animation.cancel();
    const animation = play(element, [{ translate: `0 ${from}px` }, { translate: "0 0" }], {
      duration: ms.spring,
      ease: ease.spring,
    })!;
    gliding.current.set(element, { animation, from });
    animation.onfinish = () => gliding.current.delete(element);
  };

  useLayoutEffect(() => {
    const was = before.current;
    const view = virtual.scrollElement;
    if (!was || !view) return;
    const items = virtual.getVirtualItems();
    // Rows measured under the 64px estimate widen the range at once: the render that mounts the rest runs this again.
    if (items.some(({ key }) => !rowOf(key as number))) return;
    // Their heights are known a frame later otherwise, and until then one row would lie over another.
    const grown = items.filter(({ key, size }) => rowOf(key as number)!.offsetHeight !== size);
    if (grown.length > 0) {
      for (const { index, key } of grown) virtual.resizeItem(index, rowOf(key as number)!.offsetHeight);
      return;
    }
    const { scrollTop, clientHeight } = view;
    const sight = (top: number, size: number) => top + size > 0 && top < clientHeight;
    for (const { key, start, size } of items) {
      const element = rowOf(key as number)!;
      const top = start - scrollTop;
      const old = was.tops.get(key as number);
      if (old === undefined) arrive(element.firstElementChild);
      else if (Math.abs(old - top) >= 1 && (sight(old, size) || sight(top, size)))
        glide(element, Math.max(-clientHeight, Math.min(clientHeight, old - top)));
    }
    if (footer.current && was.footer !== undefined) {
      const by = was.footer - (footer.current.offsetTop - scrollTop);
      if (Math.abs(by) >= 1 && Math.abs(by) <= clientHeight) glide(footer.current, by);
    }
    const kept = new Set(list.map((row) => row.id));
    for (const { id, element, size } of was.drawn) {
      const top = was.tops.get(id)!;
      if (kept.has(id) || !sight(top, size)) continue;
      fadeOut({ element, start: top + scrollTop, size });
    }
    was.drawn = [];
  });

  return {
    hold() {
      const view = virtual.scrollElement;
      if (still() || !view) return;
      const { scrollTop } = view;
      const drawn = virtual.getVirtualItems().flatMap(({ key, size }) => {
        const element = rowOf(key as number);
        return element ? [{ id: key as number, element, size }] : [];
      });
      const tops = new Map(
        list.map((row, ix) => [row.id, (virtual.measurementsCache[ix]?.start ?? 0) - scrollTop] as const),
      );
      for (const { id, element } of drawn) tops.set(id, tops.get(id)! + offsetOf(element));
      const now: Before = {
        tops,
        drawn,
        footer: footer.current ? footer.current.offsetTop - scrollTop + offsetOf(footer.current) : undefined,
      };
      before.current = now;
      // A press is drawn before the next frame. What moves the rows later is no part of it.
      requestAnimationFrame(() => {
        if (before.current === now) before.current = null;
      });
    },
  };
}

/** The greatest id of what the thread has shown. During a replay `replayedTo` is Infinity: all that comes is old. */
export function newestOf(list: readonly { id: number }[], replayedTo: number) {
  let newest = replayedTo - 1;
  for (const { id } of list) if (id > newest) newest = id;
  return newest;
}

/** What is new comes up into its place, a prompt from further away. */
export function arrive(row: Element | null | undefined, prompt = false) {
  if (!row) return;
  play(row, [{ opacity: 0, translate: `0 ${prompt ? 8 : 4}px` }, {}], {
    duration: prompt ? ms.spring : ms.standard,
    ease: ease.enter,
  });
}
