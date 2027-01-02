import { useLayoutEffect, useRef } from "react";

const KEY_STEP = 40;

/** Moves both sides of a split diff whose lines do not wrap: each keeps its half of the pane, and the bar under them
 * shifts the text of both by `--diff-x` (diff-body.css). Its parent is the list, whose ref React sets only later. */
export function SplitBar() {
  const barRef = useRef<HTMLDivElement>(null);
  const widest = useRef(0);

  function measure() {
    const bar = barRef.current!;
    for (const text of bar.parentElement!.querySelectorAll('[data-line] > [data-slot="code-line-content"]')) {
      const hidden = text.scrollWidth - text.clientWidth;
      if (hidden > 0) widest.current = Math.max(widest.current, hidden + bar.scrollLeft);
    }
    (bar.firstElementChild as HTMLElement).style.width = `calc(100% + ${widest.current}px)`;
  }

  // The list draws other lines as it scrolls, and each may be the widest yet.
  useLayoutEffect(measure);

  useLayoutEffect(() => {
    const bar = barRef.current!;
    const list = bar.parentElement!;
    const wheel = (event: WheelEvent) => {
      if (Math.abs(event.deltaX) <= Math.abs(event.deltaY)) return;
      event.preventDefault();
      measure();
      bar.scrollLeft += event.deltaX;
    };
    const key = (event: KeyboardEvent) => {
      const step = { ArrowLeft: -KEY_STEP, ArrowRight: KEY_STEP }[event.key];
      if (!step || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
      if (!(event.target instanceof HTMLElement) || !event.target.dataset.line) return;
      event.preventDefault();
      bar.scrollLeft += step;
    };
    list.addEventListener("wheel", wheel, { passive: false });
    list.addEventListener("keydown", key);
    return () => {
      list.removeEventListener("wheel", wheel);
      list.removeEventListener("keydown", key);
      list.style.removeProperty("--diff-x");
    };
  }, []);

  return (
    <div
      ref={barRef}
      dir="ltr"
      data-split-bar
      className="sticky bottom-0 z-4 overflow-x-auto overscroll-x-contain"
      onScroll={({ currentTarget: bar }) => bar.parentElement!.style.setProperty("--diff-x", `${bar.scrollLeft}px`)}
    >
      <div className="h-px" />
    </div>
  );
}
