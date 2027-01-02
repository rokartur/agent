import { cn } from "cn";
import { AnimatePresence, motion, useMotionValue } from "motion/react";
import type { ReactNode } from "react";
import { leaving, spring } from "./motion";

/** Opens and closes what is under a heading by its height. Not in the transcript, a diff or a virtual list. */
export function Fold({
  open,
  id,
  className,
  children,
}: {
  open: boolean;
  id?: string;
  className?: string;
  children: ReactNode;
}) {
  // Visible at rest: the focus outline of what is inside reaches past its row.
  const overflow = useMotionValue(open ? "visible" : "hidden");
  return (
    <AnimatePresence initial={false} onExitComplete={() => overflow.set("hidden")}>
      {open && (
        <motion.div
          id={id}
          // Its own flow, or a margin inside counts for the height only once the overflow is visible again.
          className={cn("flow-root", className)}
          style={{ overflow }}
          initial={{ height: 0, opacity: 0 }}
          animate={{ height: "auto", opacity: 1 }}
          exit={{ height: 0, opacity: 0, transition: leaving }}
          transition={spring.smooth}
          onAnimationStart={() => overflow.set("hidden")}
          onAnimationComplete={() => overflow.set("visible")}
        >
          {children}
        </motion.div>
      )}
    </AnimatePresence>
  );
}
