// A thread that gets another width wraps anew, and its virtual list corrects the scroll by whole rows: a reader in the
// middle of a long reply ended up to 5 screens away. This keeps the first line in view where it was until the rows rest.

const RESTS_AFTER = 400;
const AT_END = 32;
const LETS_GO = ["wheel", "touchmove", "pointerdown", "keydown"] as const;

type Hold = { until: number };
const holds = new WeakMap<HTMLElement, Hold>();

/** Call it before the width changes; again while it does, to hold on for longer. */
export function holdReading(scroller: HTMLElement) {
  const until = performance.now() + RESTS_AFTER;
  const held = holds.get(scroller);
  if (held) {
    held.until = until;
    return;
  }
  // The list itself keeps a held prompt at the top, and a followed end at the bottom.
  if ("held" in scroller.dataset) return;
  if (scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < AT_END) return;
  const line = firstLine(scroller);
  if (!line) return;
  const offset = () => line.getBoundingClientRect().top - scroller.getBoundingClientRect().top;
  const at = offset();
  const hold: Hold = { until };
  holds.set(scroller, hold);

  const keep = () => {
    if (!line.isConnected) return stop();
    const moved = offset() - at;
    if (Math.abs(moved) >= 1) scroller.scrollTop += moved;
  };
  // Made after the list's own observer, so it runs after the list has corrected the scroll, in the same frame.
  const observer = new ResizeObserver(keep);
  observer.observe(line.closest("[data-row]")!.firstElementChild!);
  let frame = requestAnimationFrame(function next() {
    keep();
    if (performance.now() < hold.until) frame = requestAnimationFrame(next);
    else stop();
  });
  const stop = () => {
    cancelAnimationFrame(frame);
    observer.disconnect();
    holds.delete(scroller);
    for (const type of LETS_GO) scroller.removeEventListener(type, stop);
  };
  for (const type of LETS_GO) scroller.addEventListener(type, stop, { passive: true });
}

function firstLine(scroller: HTMLElement) {
  const { top } = scroller.getBoundingClientRect();
  for (const row of scroller.querySelectorAll<HTMLElement>("[data-row]")) {
    if (row.getBoundingClientRect().bottom <= top) continue;
    for (const block of row.querySelectorAll<HTMLElement>("p, li, pre, tr, h1, h2, h3, h4, h5, h6"))
      if (block.getBoundingClientRect().top >= top) return block;
  }
}
