// A page over the window that asked for it, after T3 Code's AppRouteModal. It is no modal dialog: the window's
// shortcuts go on in it, and dialogs and toasts open above it.
import { AnimatePresence, motion, useIsPresent } from "motion/react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { arriving, leaving, ms } from "./motion";
import "./page-modal.css";

type Props = {
  name: string;
  close: () => void;
  children: ReactNode;
  /** Covers the whole window, for a page with a look of its own. */
  full?: boolean;
};

export function PageModal({ open, ...props }: Props & { open: boolean }) {
  return <AnimatePresence initial={false}>{open && <Panel {...props} />}</AnimatePresence>;
}

const CONTROLS =
  'button:not(:disabled),input:not(:disabled),textarea:not(:disabled),select:not(:disabled),a[href],summary,[contenteditable="true"],[tabindex="0"]';

function Panel({ name, close, children, full }: Props) {
  const panel = useRef<HTMLDivElement>(null);
  // Read as it is drawn first: the page's own field may take the focus as it mounts.
  const [before] = useState(() => document.activeElement);
  const present = useIsPresent();
  useEffect(() => {
    if (!present) return;
    if (!panel.current!.contains(document.activeElement)) panel.current!.focus({ preventScroll: true });
    let byPointer = false;
    const pointer = () => (byPointer = true);
    const key = () => (byPointer = false);
    window.addEventListener("pointerdown", pointer, true);
    window.addEventListener("keydown", key, true);
    return () => {
      window.removeEventListener("pointerdown", pointer, true);
      window.removeEventListener("keydown", key, true);
      // After a click the opener would get the focus ring nobody asked for.
      if (!byPointer && before instanceof HTMLElement && before.isConnected) before.focus({ preventScroll: true });
    };
  }, [before, present]);
  const wrap = (end: 0 | -1) => () =>
    [...panel.current!.querySelectorAll<HTMLElement>(CONTROLS)]
      .filter((control) => control.checkVisibility() && !control.closest("[inert]"))
      .at(end)
      ?.focus();
  return (
    <>
      <motion.div
        aria-hidden
        className="fixed inset-0 z-40 bg-(--scrim)"
        initial={{ opacity: 0 }}
        animate={{ opacity: 1, transition: arriving }}
        exit={{ opacity: 0, pointerEvents: "none", transition: leaving }}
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
        data-full={full || undefined}
        initial={{ opacity: 0, scale: 0.96, y: 8 }}
        animate={{ opacity: 1, scale: 1, y: 0, transition: { ...arriving, duration: ms.considered / 1000 } }}
        exit={{ opacity: 0, scale: 0.98, transition: leaving }}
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
