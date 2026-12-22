import { useLayoutEffect, useRef } from "react";
import { panelCancel } from "./panel-keys";

type Option = { kind: string; id: string };
const order = ["allow_once", "allow_always", "reject_once"];

/** Only the pending request for the active composer owns these keys. A typed
 * digit in another field must never authorize the request. */
export function usePermissionKeys(options: Option[] | null, busy: boolean, choose: (id: string) => void) {
  const panel = useRef<HTMLDivElement>(null);
  const opened = useRef(0);
  useLayoutEffect(() => {
    const root = panel.current;
    if (!root) return;
    opened.current = performance.now();
    const active = document.activeElement;
    if (
      active === document.body
        ? document.querySelectorAll(".composer-wrap").length === 1
        : active?.closest(".composer-wrap") === root.closest(".composer-wrap")
    ) {
      if (!root.closest("[inert]") && !document.querySelector('[aria-modal="true"],[role="menu"]'))
        root.focus({ preventScroll: true });
    }
  }, []);
  useLayoutEffect(() => {
    const root = panel.current;
    if (!root || !options || busy) return;
    const buttons = () => Array.from(root.querySelectorAll("button"));
    const down = (event: KeyboardEvent) => {
      if (
        event.isComposing ||
        event.defaultPrevented ||
        event.keyCode === 229 ||
        event.altKey ||
        event.metaKey ||
        event.shiftKey
      )
        return;
      const cancel = panelCancel(event);
      if (event.ctrlKey && !cancel) return;
      const key = cancel ? "Escape" : event.key;
      if (!["Escape", "1", "2", "3", "ArrowDown", "ArrowUp", "Enter"].includes(key)) return;
      event.preventDefault();
      event.stopPropagation();
      const rows = buttons();
      const focused = rows.indexOf(document.activeElement as HTMLButtonElement);
      const at = Math.max(0, focused);
      if (key === "ArrowDown" || key === "ArrowUp") {
        rows[Math.min(rows.length - 1, Math.max(0, at + (key === "ArrowDown" ? 1 : -1)))]?.focus();
        return;
      }
      if (event.repeat || (performance.now() - opened.current < 400 && key !== "3" && key !== "Escape")) return;
      const option =
        key === "Enter"
          ? focused < 0
            ? options.find((o) => o.kind === "allow_once")
            : options[focused]
          : options.find((o) => o.kind === order[key === "Escape" ? 2 : Number(key) - 1]);
      if (option) choose(option.id);
    };
    root.addEventListener("keydown", down, true);
    return () => root.removeEventListener("keydown", down, true);
  }, [options, busy, choose]);
  return panel;
}
