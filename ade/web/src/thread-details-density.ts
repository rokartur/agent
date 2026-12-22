// How much of the thread details card shows when the window is short: all of it, then without the places a click away
// elsewhere, then the essentials. Ported from T3 Code (ThreadDetailsCard.tsx and threadDetailsCardLayout.ts at
// 146d4b69). Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { useLayoutEffect, useState, type RefObject } from "react";
import type { Item } from "./thread-details-prefs";

export type Density = "full" | "compact" | "essential";
const COMPACT = new Set<Item>(["environment", "workspace", "servers", "automations", "lineage", "sideChats"]);
const ESSENTIAL = new Set<Item>([...COMPACT, "openIn", "repositories"]);
export const hiddenAt = (density: Density, item: Item) =>
  density !== "full" && (density === "compact" ? COMPACT : ESSENTIAL).has(item);

/** The fullest density whose measured height fits; a height of 0 is not measured yet. */
export function densityFor(height: number, content: { full: number; compact: number }): Density {
  if (!height || !content.full || content.full <= height) return "full";
  return !content.compact || content.compact <= height ? "compact" : "essential";
}

/** `key` changes with the items chosen, whose heights are then measured again. */
export function useDensity(card: RefObject<HTMLElement | null>, content: RefObject<HTMLElement | null>, key: string) {
  const [measured, setMeasured] = useState({ key, height: 0, full: 0, compact: 0 });
  const now = measured.key === key ? measured : { key, height: measured.height, full: 0, compact: 0 };
  const density = densityFor(now.height, now);
  useLayoutEffect(() => {
    const element = content.current;
    const room = card.current?.offsetParent;
    if (!element || !room) return;
    const measure = () => {
      // Lists that grow with the work scroll instead: opening one must not fold the rest of the card away.
      let lists = 0;
      for (const list of element.querySelectorAll<HTMLElement>("[data-details-list]"))
        if (!list.parentElement?.closest("[data-details-list]")) lists += list.offsetHeight;
      const fitting = element.offsetHeight + 2 - lists;
      const height = room.clientHeight - 20;
      setMeasured((old) => {
        const base = old.key === key ? old : { key, height: 0, full: 0, compact: 0 };
        const next = { ...base, height, ...(density !== "essential" && { [density]: fitting }) };
        return next.height === old.height && next.full === old.full && next.compact === old.compact && old.key === key
          ? old
          : next;
      });
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    observer.observe(room);
    return () => observer.disconnect();
  }, [card, content, density, key]);
  return density;
}
