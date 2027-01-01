// A page over the window that asked for it, after T3 Code's AppRouteModal. It is no modal dialog: the window's
// shortcuts go on in it, and dialogs and toasts open above it.
import { motionTokens } from "@rokartur/ui/motion";
import { AnimatePresence, motion, useIsPresent, useReducedMotion } from "motion/react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import "./page-modal.css";

type Props = { name: string; close: () => void; children: ReactNode };

export function PageModal({ open, ...props }: Props & { open: boolean }) {
  return <AnimatePresence>{open && <Panel {...props} />}</AnimatePresence>;
}

const CONTROLS =
  'button:not(:disabled),input:not(:disabled),textarea:not(:disabled),select:not(:disabled),a[href],summary,[contenteditable="true"],[tabindex="0"]';

function Panel({ name, close, children }: Props) {
  const panel = useRef<HTMLDivElement>(null);
  // Read as it is drawn first: the page's own field may take the focus as it mounts.
  const [before] = useState(() => document.activeElement);
  const present = useIsPresent();
  const still = useReducedMotion() ?? false;
  useEffect(() => {
    if (!present) return;
    if (!panel.current!.contains(document.activeElement)) panel.current!.focus({ preventScroll: true });
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus({ preventScroll: true });
    };
  }, [before, present]);
  const wrap = (end: 0 | -1) => () =>
    [...panel.current!.querySelectorAll<HTMLElement>(CONTROLS)]
      .filter((control) => control.checkVisibility() && !control.closest("[inert]"))
      .at(end)
      ?.focus();
  const { duration, spring } = motionTokens;
  const leave = { duration: still ? 0 : duration.exit };
  return (
    <>
      <motion.div
        aria-hidden
        className="fixed inset-0 z-40 bg-(--scrim) backdrop-blur-[7px]"
        initial={{ opacity: 0 }}
        animate={{ opacity: 1 }}
        exit={{ opacity: 0, pointerEvents: "none", transition: leave }}
        transition={{ duration: still ? 0 : duration.standard }}
        onClick={close}
      />
      <span tabIndex={0} className="fixed" onFocus={wrap(-1)} />
      <motion.div
        ref={panel}
        role="dialog"
        aria-label={name}
        tabIndex={-1}
        inert={!present}
        className="page-modal"
        initial={still ? false : { opacity: 0, scale: 0.97, y: 8 }}
        animate={{ opacity: 1, scale: 1, y: 0 }}
        exit={{ opacity: 0, scale: 0.985, transition: leave }}
        transition={{ ...spring.smooth, opacity: { duration: duration.fast } }}
        onKeyDown={(event) => {
          if (event.key === "Escape" && event.target === event.currentTarget) close();
        }}
      >
        <div className="page-modal-strip" data-tauri-drag-region />
        <div className="flex min-h-0 w-full flex-1">{children}</div>
      </motion.div>
      <span tabIndex={0} className="fixed" onFocus={wrap(0)} />
    </>
  );
}
