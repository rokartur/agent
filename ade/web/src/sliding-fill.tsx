import { cn } from "cn";
import { useLayoutEffect, useRef } from "react";

/** The fill behind the active item of a strip. It slides when another item is active or the items change places, and
 * jumps with them when they are resized. The strip has the classes `relative isolate`; each item has `data-key` and no
 * positioned element between it and the strip. */
export function SlidingFill({ of, className }: { of: string | undefined; className?: string }) {
  const ref = useRef<HTMLSpanElement>(null);
  const shown = useRef<{ item?: HTMLElement; at: string }>({ at: "" });
  const resized = useRef<ResizeObserver>(null);

  useLayoutEffect(() => {
    const fill = ref.current!;
    shown.current = { at: "" };
    resized.current = new ResizeObserver(() => {
      // A slide that runs goes on to the new box: the active label may be a bolder one.
      if (shown.current.item) place(fill, shown.current.item, fill.getAnimations().length > 0);
    });
    return () => resized.current!.disconnect();
  }, []);

  useLayoutEffect(() => {
    const fill = ref.current!;
    const strip = fill.parentElement!;
    const items = [...strip.querySelectorAll<HTMLElement>("[data-key]")];
    const at = [of, ...items.map((item) => item.dataset.key)].join("\n");
    const before = shown.current;
    if (before.at === at) return;
    const item = items.find((each) => each.dataset.key === of);
    shown.current = { item, at };
    resized.current!.disconnect();
    for (const box of [strip, ...items]) resized.current!.observe(box);
    if (item) place(fill, item, !!before.item && fill.offsetWidth > 0);
    fill.hidden = !item;
  });

  return <span ref={ref} aria-hidden hidden className={cn("sliding-fill", className)} />;
}

function place(fill: HTMLElement, item: HTMLElement, slides: boolean) {
  fill.toggleAttribute("data-slides", slides);
  fill.style.translate = `${item.offsetLeft}px ${item.offsetTop}px`;
  fill.style.width = `${item.offsetWidth}px`;
  fill.style.height = `${item.offsetHeight}px`;
}
