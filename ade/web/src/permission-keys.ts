import { useLayoutEffect, useRef } from "react";
import { panelCancel } from "./panel-keys";

type Option = { kind: string; id: string };
const order = ["allow_once", "allow_always", "reject_once"];
/** The CLI's keys for its first three options. */
const letters: Record<string, string> = { y: "1", a: "2", n: "3" };

/** The option `agent` adds for a window: its answer says what to do instead. While it is offered, the agent also reads
 * a note with any other option. */
export const REJECT_WITH_NOTE = "reject_with_note";

/** The options for a place with no field for a note. */
export const withoutNote = <T extends Option>(options: T[]) => options.filter((o) => o.id !== REJECT_WITH_NOTE);

/** Only the pending request for the active composer owns these keys. A typed
 * digit in another field must never authorize the request. `openNote` opens the note for an option. */
export function usePermissionKeys(
  options: Option[],
  busy: boolean,
  choose: (id: string) => void,
  openNote: (id: string) => void,
) {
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
    if (!root || busy) return;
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
      // With the note open the options are gone, and so are their keys.
      const rows = Array.from(root.querySelectorAll<HTMLElement>("[data-permission-option]"));
      if (!rows.length) return;
      const cancel = panelCancel(event);
      if (event.ctrlKey && !cancel) return;
      const pressed = cancel ? "Escape" : event.key;
      const key = letters[pressed.toLowerCase()] ?? pressed;
      const settling = performance.now() - opened.current < 400;
      // Words typed for the message as the request opened are not an answer, so each letter starts the pause again.
      if (settling && !cancel && pressed.length === 1) opened.current = performance.now();
      if (key === "PageUp" || key === "PageDown") {
        const text = root.querySelector("[data-permission-text]");
        if (!text || text.scrollHeight <= text.clientHeight) return;
        event.preventDefault();
        event.stopPropagation();
        text.scrollBy({ top: (key === "PageDown" ? 1 : -1) * text.clientHeight * 0.875 });
        return;
      }
      const noted = options.some((option) => option.id === REJECT_WITH_NOTE);
      const focused = rows.indexOf(document.activeElement as HTMLElement);
      if (noted && (key === "4" || key === "Tab")) {
        event.preventDefault();
        event.stopPropagation();
        if (!event.repeat) openNote(key === "4" ? REJECT_WITH_NOTE : options[Math.max(0, focused)].id);
        return;
      }
      if (!["Escape", "1", "2", "3", "ArrowDown", "ArrowUp", "Enter"].includes(key)) return;
      event.preventDefault();
      event.stopPropagation();
      const at = Math.max(0, focused);
      if (key === "ArrowDown" || key === "ArrowUp") {
        rows[Math.min(rows.length - 1, Math.max(0, at + (key === "ArrowDown" ? 1 : -1)))]?.focus();
        return;
      }
      if (event.repeat || (settling && key !== "3" && key !== "Escape")) return;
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
  }, [options, busy, choose, openNote]);
  return panel;
}
