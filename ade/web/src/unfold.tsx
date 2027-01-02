import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { ease, ms, play } from "./motion";

/** Taller than this only fades: an edge that runs through a whole view in 180 ms is a flash. */
export const TALL = 1200;
const COVERED = "inset(0 0 100% 0)";

/** What stands under a row that opens. It is uncovered as the row opens and covered as it closes, and the room it takes
 * or leaves is there at once. A row that the list draws anew, open already, stands still. */
export function Unfold({ open, children }: { open: boolean; children: ReactNode }) {
  const box = useRef<HTMLDivElement>(null);
  const was = useRef(open);
  const [shown, setShown] = useState(open);
  const last = useRef(children);
  if (open) last.current = children;
  if (open && !shown) setShown(true);
  useLayoutEffect(() => {
    if (was.current === open) return;
    was.current = open;
    const node = box.current;
    if (!node) return;
    const { opacity, clipPath } = seenNow(node, open);
    for (const running of node.getAnimations()) running.cancel();
    const tall = node.offsetHeight > TALL;
    if (open) {
      node.style.cssText = "";
      play(
        node,
        [
          { opacity, ...(!tall && { clipPath }) },
          { opacity: 1, ...(!tall && { clipPath: "inset(0)" }) },
        ],
        {
          duration: ms.spring,
          ease: ease.spring,
        },
      );
      return;
    }
    // Opaque once more for a frame otherwise, between the end of the motion and the render that takes it away.
    node.style.cssText = `position:absolute;width:${node.offsetWidth}px;opacity:0;pointer-events:none`;
    const going = play(
      node,
      [
        { opacity, clipPath },
        { opacity: 0, ...(!tall && { clipPath: COVERED }) },
      ],
      {
        duration: ms.exit,
        ease: ease.exit,
      },
    );
    if (going) going.onfinish = () => setShown(false);
    else setShown(false);
  }, [open]);
  if (!open && !shown) return null;
  return (
    <div ref={box} inert={!open}>
      {open ? children : last.current}
    </div>
  );
}

function seenNow(node: HTMLElement, open: boolean) {
  if (node.getAnimations().length === 0)
    return open ? { opacity: "0", clipPath: COVERED } : { opacity: "1", clipPath: "inset(0)" };
  const { opacity, clipPath } = getComputedStyle(node);
  return { opacity, clipPath: clipPath === "none" ? "inset(0)" : clipPath };
}
