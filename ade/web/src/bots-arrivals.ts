import { useLayoutEffect, useRef, type RefObject } from "react";
import { ease, ms, play } from "./motion";

/** The entries of a list that came since it was last drawn rise into it. The first ones are there without a move. */
export function useArrivals(list: RefObject<HTMLElement | null>, ids: readonly string[], rise: (id: string) => number) {
  const known = useRef<ReadonlySet<string> | null>(null);
  useLayoutEffect(() => {
    const before = known.current;
    known.current = new Set(ids);
    if (!before || !list.current) return;
    for (const [index, id] of ids.entries())
      if (!before.has(id))
        play(
          list.current.children[index]!,
          [
            { opacity: 0, translate: `0 ${rise(id)}px` },
            { opacity: 1, translate: "0 0" },
          ],
          {
            duration: ms.standard,
            ease: ease.enter,
          },
        );
  });
}
