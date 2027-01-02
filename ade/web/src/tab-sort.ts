import { ease, ms, play } from "./motion";

export type TabBox = { left: number; width: number };

/** Where `count` tabs from `from` land when dragged `dx` pixels along their strip: how far each tab slides meanwhile,
 * and at what place among the others the dragged ones go in. */
export function sortTabs(boxes: readonly TabBox[], from: number, count: number, dx: number) {
  const right = (box: TabBox) => box.left + box.width;
  const [start, end] = [boxes[from]!, boxes[from + count - 1]!];
  const gap = boxes.length > 1 ? boxes[1]!.left - right(boxes[0]!) : 0;
  const room = right(end) - start.left + gap;
  const by = Math.min(Math.max(dx, boxes[0]!.left - start.left), right(boxes.at(-1)!) - right(end));
  let index = from;
  const shifts = boxes.map((box, at) => {
    const middle = box.left + box.width / 2;
    if (at >= from && at < from + count) return by;
    if (at < from && start.left + by < middle) {
      index--;
      return room;
    }
    if (at >= from + count && right(end) + by > middle) {
      index++;
      return -room;
    }
    return 0;
  });
  return { index, shifts };
}

/** Slides `tab` home from where the drag let go of it. */
export function settleTab(tab: HTMLElement, from: number) {
  const by = from - tab.getBoundingClientRect().left;
  if (Math.abs(by) < 1) return;
  play(tab, [{ transform: `translateX(${by}px)` }, { transform: "none" }], { duration: ms.layout, ease: ease.spring });
}

/** How far above or below its strip a dragged tab still sorts; beyond that it looks for another pane. */
const LEAVE = 24;

/** Follows a drag of the tabs `keys` in `strip` past React, which renders every tab's content with the strip. */
export function liftTabs(strip: HTMLElement, keys: ReadonlySet<string>) {
  const tabs = [...strip.querySelectorAll<HTMLElement>("[data-tab]")];
  const lifted = tabs.filter((tab) => keys.has(tab.dataset.tab!));
  const boxes = tabs.map((tab) => tab.getBoundingClientRect());
  const bar = strip.getBoundingClientRect();
  const pane = strip.closest("[data-group]")!.getBoundingClientRect();
  return {
    /** The place among the other tabs, undefined once the pointer has left the strip. */
    move({ clientX, clientY }: PointerEvent, dx: number) {
      const inside =
        clientY > bar.top - LEAVE && clientY < bar.bottom + LEAVE && clientX > pane.left && clientX < pane.right;
      const { index, shifts } = sortTabs(boxes, tabs.indexOf(lifted[0]!), lifted.length, inside ? dx : 0);
      strip.toggleAttribute("data-sorting", true);
      tabs.forEach((tab, at) => {
        tab.toggleAttribute("data-lifted", inside && lifted.includes(tab));
        tab.style.transform = shifts[at] ? `translateX(${shifts[at]}px)` : "";
      });
      return inside ? index : undefined;
    },
    /** Lets go. What it returns slides the tabs home once the strip has their new order. */
    drop() {
      const from = lifted.map((tab) => tab.getBoundingClientRect().left);
      strip.removeAttribute("data-sorting");
      for (const tab of tabs) {
        tab.removeAttribute("data-lifted");
        tab.style.transform = "";
      }
      return () => {
        lifted.forEach((tab, at) => settleTab(tab, from[at]!));
        // The active tab keeps its fill on, while the strip's own slides over out of sight.
        strip.toggleAttribute("data-settling", true);
        setTimeout(() => strip.removeAttribute("data-settling"), ms.layout);
      };
    },
  };
}
