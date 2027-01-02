import { useLayoutEffect, useRef, type RefObject } from "react";
import { ghostOf } from "./list-motion";
import { ease, ms, play, still } from "./motion";

type Seen = { element: HTMLElement; left: number };

/** Tabs come and go in their strip, and what stands beside them slides to its new place. Not when the strip shows the
 * tabs of another thread, nor when they were dragged to another order. */
export function useTabMotion(strip: RefObject<HTMLElement | null>, keys: readonly string[]) {
  const seen = useRef<{ keys: readonly string[]; places: Map<string, Seen> }>({ keys: [], places: new Map() });
  const sliding = useRef(new Map<Element, Animation>());
  const at = keys.join("\n");

  useLayoutEffect(() => {
    const list = strip.current!;
    const before = seen.current;
    const places = placesIn(list);
    seen.current = { keys, places };
    const change = tabsChanged(before.keys, keys);
    if (change && !still()) {
      for (const key of change.gone) leave(list, before.places.get(key));
      for (const key of change.come) {
        const tab = places.get(key)?.element;
        if (tab) play(tab, [{ opacity: 0, scale: 0.92 }, {}], { duration: ms.standard, ease: ease.enter });
      }
      let room = 0;
      for (const [key, { element, left }] of places) {
        const old = before.places.get(key);
        if (!old || change.come.includes(key)) continue;
        const running = sliding.current.get(element);
        const by = old.left + (running ? parseFloat(getComputedStyle(element).translate) || 0 : 0) - left;
        running?.cancel();
        sliding.current.delete(element);
        if (Math.abs(by) < 1) continue;
        const slide = play(element, [{ translate: `${by}px` }, { translate: "0px" }], {
          duration: ms.spring,
          ease: ease.spring,
        })!;
        sliding.current.set(element, slide);
        slide.onfinish = () => {
          sliding.current.delete(element);
          if (!sliding.current.size) list.style.removeProperty("--sliding-in");
        };
        room = Math.max(room, by);
      }
      // The strip has shrunk already: without this room it cuts off the tabs on their way in.
      if (room) list.style.setProperty("--sliding-in", `${room}px`);
    }
    // Titles grow, and the user scrolls the strip, without a render.
    const read = () => (seen.current.places = placesIn(list));
    const observer = new ResizeObserver(read);
    for (const { element } of places.values()) observer.observe(element);
    list.addEventListener("scroll", read, { passive: true });
    return () => {
      observer.disconnect();
      list.removeEventListener("scroll", read);
    };
  }, [at]);
}

/** Which tabs came and went. Undefined when nothing should move for it: another thread's tabs, or a file that takes the
 * place of the last one looked at. */
export function tabsChanged(before: readonly string[], now: readonly string[]) {
  const gone = before.filter((key) => !now.includes(key));
  const come = now.filter((key) => !before.includes(key));
  if (!gone.length && !come.length) return;
  if (gone.length === before.length) return;
  if (gone.length === 1 && come.length === 1 && before.indexOf(gone[0]!) === now.indexOf(come[0]!)) return;
  return { gone, come };
}

/** The tabs, and under "" what follows the strip, by where they are seen. */
function placesIn(strip: HTMLElement) {
  const places = new Map<string, Seen>();
  for (const element of strip.querySelectorAll<HTMLElement>("[data-tab]"))
    places.set(element.dataset.tab!, { element, left: strip.offsetLeft + element.offsetLeft - strip.scrollLeft });
  const after = strip.nextElementSibling;
  if (after instanceof HTMLElement && !after.dataset.ghost) places.set("", { element: after, left: after.offsetLeft });
  return places;
}

function leave(strip: HTMLElement, tab: Seen | undefined) {
  const row = strip.parentElement!;
  if (!tab || tab.left < strip.offsetLeft || tab.left > row.clientWidth) return;
  const ghost = ghostOf({ element: tab.element, left: tab.left, width: 0 }, { start: 0, size: 0 });
  // Gone from the page, the tab has no size to read: its own style gives it.
  Object.assign(ghost.style, { width: "", height: "", top: "50%", translate: "0 -50%" });
  ghost.dataset.tab = "";
  ghost.removeAttribute("data-active-tab");
  row.append(ghost);
  play(ghost, [{ opacity: 1 }, { opacity: 0, scale: 0.92 }], { duration: ms.exit, ease: ease.exit })!.onfinish = () =>
    ghost.remove();
}
