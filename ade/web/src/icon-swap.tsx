import { cn } from "cn";
import { AnimatePresence, motion, type TargetAndTransition } from "motion/react";
import type { ReactNode } from "react";
import { arriving, leaving, ms } from "./motion";

const springing = { type: "spring", visualDuration: ms.standard / 1000, bounce: 0 } as const;

/** One glyph becomes another in the same place each time `at` changes. The first one is there without a move. */
export function IconSwap({
  at,
  leave = { opacity: 0, scale: 0.6, transition: leaving },
  className,
  children,
}: {
  at: string | number | boolean;
  /** How the glyph shown now goes. */
  leave?: TargetAndTransition;
  className?: string;
  children: ReactNode;
}) {
  return (
    <span
      data-glyph=""
      className={cn("inline-grid shrink-0 place-items-center [button[aria-label]>&:only-child]:grid", className)}
    >
      <AnimatePresence initial={false}>
        <motion.span
          key={String(at)}
          className="col-start-1 row-start-1 grid"
          initial={{ opacity: 0, scale: 0.6, filter: "blur(2px)" }}
          animate={{ opacity: 1, scale: 1, filter: "blur(0px)", transitionEnd: { filter: "none" } }}
          exit={leave}
          transition={{ ...arriving, scale: springing }}
        >
          {children}
        </motion.span>
      </AnimatePresence>
    </span>
  );
}

/** A check that is drawn as it comes: on its own each time it mounts, in an `IconSwap` only when it is swapped in. */
export function DrawnCheck({ className }: { className?: string }) {
  return (
    <svg
      aria-hidden
      viewBox="0 0 12 12"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.5}
      strokeLinecap="round"
      strokeLinejoin="round"
      className={cn("size-3 shrink-0", className)}
    >
      <motion.path
        d="M2.4 6.4 4.9 8.8 9.7 3.4"
        strokeDasharray={12}
        initial={{ strokeDashoffset: 12 }}
        animate={{ strokeDashoffset: 0 }}
        transition={{ ...arriving, duration: ms.layout / 1000 }}
      />
    </svg>
  );
}
