import { useSyncExternalStore } from "react";

let dragging = false;
const listeners = new Set<() => void>();

export function setDockDragging(next: boolean) {
  if (dragging === next) return;
  dragging = next;
  for (const listener of listeners) listener();
}

/** Whether a dock tab is being dragged. A native page steps aside for it, or it would cover the drop preview. */
export function useDockDragging(): boolean {
  return useSyncExternalStore(subscribe, () => dragging);
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => void listeners.delete(listener);
}

/** Follows a press until it ends. `ended` hears false when the window loses the focus or the pointer before a release. */
export function followPress(moved: (event: PointerEvent) => void, ended: (released: boolean) => void) {
  const listening = new AbortController();
  const { signal } = listening;
  const end = (released: boolean) => {
    listening.abort();
    ended(released);
  };
  addEventListener("pointermove", moved, { signal });
  addEventListener("pointerup", () => end(true), { signal });
  addEventListener("pointercancel", () => end(false), { signal });
  addEventListener("blur", () => end(false), { signal });
}
