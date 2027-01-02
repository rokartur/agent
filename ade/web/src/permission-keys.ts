import { useLayoutEffect, useRef } from "react";
import { permissionAct, type PermissionPress } from "./approval-options";
import { panelCancel } from "./panel-keys";

type Option = { kind: string; id: string; name: string };

/** Only the pending request of the thread with the focus owns these keys. A typed digit in another field must never
 * authorize the request. `openNote` opens the note for an option. */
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
    if (!takesFocus(root)) return;
    root.focus({ preventScroll: true });
    // The list places a new row a frame after it mounts.
    const frame = requestAnimationFrame(() => root.scrollIntoView({ block: "nearest" }));
    return () => cancelAnimationFrame(frame);
  }, []);
  useLayoutEffect(() => {
    const root = panel.current;
    if (!root || busy) return;
    const thread = root.closest<HTMLElement>("[data-thread-scroll]");
    const down = (event: KeyboardEvent) => {
      if (
        event.isComposing ||
        event.defaultPrevented ||
        event.keyCode === 229 ||
        event.altKey ||
        event.metaKey ||
        event.shiftKey ||
        !(event.target instanceof HTMLElement)
      )
        return;
      const on = placeOf(root, thread, event.target);
      if (!on) return;
      const cancel = panelCancel(event);
      if (event.ctrlKey && !cancel) return;
      const key = cancel ? "Escape" : event.key;
      const settling = performance.now() - opened.current < 400;
      // Words typed for the message as the request opened are not an answer, so each letter starts the pause again.
      if (settling && !cancel && key.length === 1) opened.current = performance.now();
      const act = permissionAct(options, { key, repeat: event.repeat, settling, on });
      if (!act) return;
      if (typeof act === "object" && "scroll" in act) {
        const text = root.querySelector("[data-permission-text]");
        if (!text || text.scrollHeight <= text.clientHeight) return;
        event.preventDefault();
        event.stopPropagation();
        text.scrollBy({ top: act.scroll * text.clientHeight * 0.875 });
        return;
      }
      event.preventDefault();
      event.stopPropagation();
      if (act === "nothing") return;
      if ("step" in act) return stepFocus(root, act.step);
      // Nobody answers a request they do not see: the key shows it, and the next one counts.
      if (thread && isCut(root, thread)) {
        root.scrollIntoView({ block: "nearest" });
        opened.current = performance.now();
        return;
      }
      if ("note" in act) openNote(act.note);
      else choose(act.choose);
    };
    const target = thread ?? root;
    target.addEventListener("keydown", down, true);
    return () => target.removeEventListener("keydown", down, true);
  }, [options, busy, choose, openNote]);
  return panel;
}

/** The focus goes to the request from its own thread's list or empty composer, and from nowhere when only one is shown. */
function takesFocus(root: HTMLElement) {
  if (root.closest("[inert]") || document.querySelector('[aria-modal="true"],[role="menu"]')) return false;
  const active = document.activeElement;
  const chat = root.closest(".chat-body");
  if (active === document.body) return document.querySelectorAll(".composer-wrap").length === 1;
  if (!active || active.closest(".chat-body") !== chat) return false;
  if (active instanceof HTMLTextAreaElement && active.value) return false;
  return active.matches("[data-thread-scroll]") || active.closest(".composer-wrap") !== null;
}

/** Where a key landed; undefined where it is not the request's: in a note, in the menu, elsewhere in the thread. */
function placeOf(
  root: HTMLElement,
  thread: HTMLElement | null,
  target: HTMLElement,
): PermissionPress["on"] | undefined {
  // With the note open the options are gone, and so are their keys.
  if (!root.querySelector("[data-permission-option]")) return;
  if (target === thread) return "thread";
  if (!root.contains(target) || target.closest('[role="menu"]')) return;
  // The ellipsis carries the attribute with no option in it.
  const option = target.dataset.permissionOption;
  if (option !== undefined) return option ? { option } : "more";
  // Enter on a link or a button of the request's own text is for that one.
  if (target.closest("a, button, summary")) return;
  return "card";
}

function stepFocus(root: HTMLElement, by: 1 | -1) {
  const stops = [...root.querySelectorAll<HTMLElement>("[data-permission-option]")];
  const at = Math.max(0, stops.indexOf(document.activeElement as HTMLElement));
  stops[Math.min(stops.length - 1, Math.max(0, at + by))]?.focus();
}

function isCut(root: HTMLElement, thread: HTMLElement) {
  const [card, view] = [root.getBoundingClientRect(), thread.getBoundingClientRect()];
  if (card.height > view.height) return card.bottom < view.top || card.top > view.bottom;
  return card.top < view.top - 1 || card.bottom > view.bottom + 1;
}
