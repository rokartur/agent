import { useLayoutEffect, useRef, type CSSProperties } from "react";
import { ease, ms, play } from "./motion";

/** The filled part of a bar, `percent` wide: it grows from nothing when it comes, then from what was drawn. Its
 * `transform-origin` is the end it grows from. Inside a trigger of the kit, not around it: the kit replaces the
 * trigger's element as it mounts. */
export function GrowingBar({
  percent,
  className,
  style,
}: {
  percent: number;
  className?: string;
  style?: CSSProperties;
}) {
  const ref = useRef<HTMLSpanElement>(null);
  const before = useRef(0);
  useLayoutEffect(() => {
    const from = before.current;
    before.current = percent;
    if (!percent || from === percent) return;
    const bar = ref.current!;
    // `none` at rest, and a part of it while the change before this one still runs.
    const scale = Number.parseFloat(getComputedStyle(bar).scale);
    const drawn = Number.isNaN(scale) ? from : from * scale;
    for (const running of bar.getAnimations()) running.cancel();
    play(
      bar,
      [{ scale: `${drawn / percent} 1` }, { scale: "1 1" }],
      from ? { duration: ms.considered, ease: ease.spring } : { duration: ms.travel, ease: ease.enter },
    );
  }, [percent]);
  return <span ref={ref} className={className} style={{ width: `${percent}%`, ...style }} />;
}
