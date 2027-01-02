import { flushSync } from "react-dom";

/** Runs `changed` before the next paint: an ordinary update would leave a frame at the old size. */
export function observeResize(element: Element, changed: () => void): () => void {
  const observer = new ResizeObserver(() => flushSync(changed));
  observer.observe(element);
  return () => observer.disconnect();
}
