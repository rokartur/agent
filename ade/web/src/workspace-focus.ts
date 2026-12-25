import { useEffect, useRef } from "react";

const chat = '[data-tab-content="chat"]';
const conversation = chat + " [data-thread-scroll]";
const composer = chat + " .composer-wrap";
const sidebar = ".session-list";
const settings = ".settings-page";
const areas = [
  sidebar,
  conversation,
  composer,
  ".settings-nav",
  ".settings-main",
  '[data-tab-content]:not([data-tab-content="chat"])',
].join(",");
const controls =
  'button:not(:disabled),input:not(:disabled),textarea:not(:disabled),a[href],select:not(:disabled),[contenteditable=true],[tabindex="0"]';

function visible(element: HTMLElement) {
  return (
    !element.closest("[inert],[hidden],[aria-hidden=true]") &&
    element.getClientRects().length > 0 &&
    getComputedStyle(element).visibility === "visible"
  );
}

function first(area: HTMLElement, preferred: string) {
  for (const selector of [preferred, controls]) {
    for (const element of area.querySelectorAll<HTMLElement>(selector)) {
      if (visible(element) && !element.matches(":disabled")) return element;
    }
  }
  return null;
}

export function useWorkspaceFocus() {
  const memory = useRef(new WeakMap<HTMLElement, HTMLElement>());
  useEffect(() => {
    const remember = (event: FocusEvent) => {
      if (!(event.target instanceof HTMLElement)) return;
      const area = event.target.closest<HTMLElement>(areas);
      if (area) memory.current.set(area, event.target);
    };
    document.addEventListener("focusin", remember);
    return () => document.removeEventListener("focusin", remember);
  }, []);
  return (by: 1 | -1) => {
    if (document.querySelector("[aria-modal=true],dialog[open]")) return;
    const overlay = document.querySelector<HTMLElement>(settings);
    const order =
      overlay && visible(overlay)
        ? [sidebar, ".settings-nav", ".settings-main"]
        : [sidebar, conversation, composer, '[data-tab-content]:not([data-tab-content="chat"])'];
    const stops = order
      .flatMap((selector) => Array.from(document.querySelectorAll<HTMLElement>(selector)))
      .filter(visible);
    const active = document.activeElement;
    const tab = active?.closest<HTMLElement>("[data-tab]")?.dataset.tab;
    const index = stops.findIndex(
      (area) => area.contains(active) || (tab !== undefined && area.dataset.tabContent === tab),
    );
    for (let i = 1; i <= stops.length; i++) {
      const start = index === -1 && by < 0 ? 0 : index;
      const area = stops[(start + by * i + stops.length) % stops.length]!;
      const last = memory.current.get(area);
      const target =
        last && area.contains(last) && visible(last) && !last.matches(":disabled")
          ? last
          : area.matches(conversation)
            ? area
            : first(
                area,
                area.matches(sidebar)
                  ? "[data-session][aria-current=true],input"
                  : "textarea,[contenteditable=true],input",
              );
      target?.focus({ preventScroll: area.matches(conversation) });
      if (target && document.activeElement === target) return;
      if (area.dataset.tabContent) {
        const tab = document.querySelector<HTMLElement>(`[data-tab="${CSS.escape(area.dataset.tabContent)}"]`);
        if (tab && visible(tab)) {
          tab.focus();
          return;
        }
      }
    }
  };
}

// A cancelled palette in a conversation restores typing. A selected command manages its own destination.
export function restorePaletteFocus() {
  const field = document.querySelector<HTMLElement>(composer + " textarea");
  if (field && visible(field) && !document.querySelector(settings)) field.focus({ preventScroll: true });
}
