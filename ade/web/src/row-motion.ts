import { useLayoutEffect, useRef, useState } from "react";
import { useListMotion } from "./list-motion";
import { ms } from "./motion";

/** `useListMotion` for a short list whose rows also grow by themselves, as with a `Fold`: they glide only when the list
 * itself is another one. Returns the ref of their container. */
export function useRowMotion<Item>(items: readonly Item[], key: (item: Item) => string, scope?: string) {
  const [container, setContainer] = useState<HTMLElement | null>(null);
  const order = items.map(key).join("\n");
  const shown = useRef({ order, since: -ms.layout });
  useListMotion(container, items, {
    key,
    scope,
    // While they glide, another render of the same list leaves them to it.
    when: () => shown.current.order !== order || performance.now() - shown.current.since < ms.layout,
  });
  useLayoutEffect(() => {
    if (shown.current.order !== order) shown.current = { order, since: performance.now() };
  }, [order]);
  return setContainer;
}
