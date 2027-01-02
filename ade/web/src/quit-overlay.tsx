import { AnimatePresence, motion } from "motion/react";
import { useTranslation } from "./internationalization";
import { arriving, leaving, ms, still } from "./motion";

/** How long cmd-q is held to quit, and how long its hint stays once the key is let go. */
export const QUIT_HOLD_MS = 1200;

/** `released`: the key came up before its time. */
export type QuitHint = { phase: "hold" | "twice"; shortcut: string; released?: boolean };

/** What quits the app while its key is down or waits for the second press: T3 Code's `QuitHoldOverlay`. */
export function QuitOverlay({ hint }: { hint: QuitHint | null }) {
  const t = useTranslation();
  return (
    <AnimatePresence>
      {hint && (
        <motion.div
          role="status"
          className="pointer-events-none fixed inset-x-0 top-[22%] z-150 flex justify-center"
          initial={{ opacity: 0, scale: 0.96, y: 6 }}
          animate={{ opacity: 1, scale: 1, y: 0, transition: arriving }}
          exit={{ opacity: 0, transition: leaving }}
        >
          <p className="relative overflow-hidden rounded-full bg-foreground/95 px-8 py-4 text-center text-2xl font-bold text-background shadow-floating">
            {hint.phase === "hold" && !still() && <HeldFor released={!!hint.released} />}
            <span className="relative">
              {hint.phase === "twice"
                ? t("Press {shortcut} again to quit", { shortcut: hint.shortcut })
                : t("Hold {shortcut} or press twice to quit", { shortcut: hint.shortcut })}
            </span>
          </p>
        </motion.div>
      )}
    </AnimatePresence>
  );
}

/** Fills the pill for as long as the key has to be held. */
function HeldFor({ released }: { released: boolean }) {
  return (
    <motion.span
      aria-hidden
      className="absolute inset-0 origin-left bg-background/20"
      initial={{ scaleX: 0 }}
      animate={{ scaleX: released ? 0 : 1 }}
      transition={
        released ? { ...leaving, duration: ms.considered / 1000 } : { duration: QUIT_HOLD_MS / 1000, ease: "linear" }
      }
    />
  );
}
