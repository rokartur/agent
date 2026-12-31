import { useEffect, useRef } from "react";

const chat = '[data-tab-content="chat"]';
const conversation = chat + " [data-thread-scroll]";
const composer = chat + " .composer-wrap";
const sidebar = ".session-list";
const panes = '[data-tab-content]:not([data-tab-content="chat"])';
const settings = [".settings-nav", ".settings-main"];
/** A page over the panes, and one in a modal over the window. */
const page = "[data-covering-page]";
const modal = ".page-modal";
const areas = [sidebar, conversation, composer, ...settings, panes, page, modal].join(",");
const controls =
  'button:not(:disabled),input:not(:disabled),textarea:not(:disabled),a[href],select:not(:disabled),[contenteditable=true],[tabindex="0"]';

function visible(element: HTMLElement) {
  return (
    !element.closest("[inert],[hidden],[aria-hidden=true]") &&
    element.getClientRects().length > 0 &&
    getComputedStyle(element).visibility === "visible"
  );
}

const find = (...selectors: string[]) =>
  selectors.flatMap((selector) => Array.from(document.querySelectorAll<HTMLElement>(selector))).filter(visible);

/** Where the key goes, in order: what a page covers is no stop. */
function findStops() {
  const over = find(modal);
  if (over.length) {
    const parts = find(...settings);
    return parts.length ? parts : over;
  }
  const covering = find(page);
  // The bots' page stands beside the sidebar, the others cover it too.
  if (covering.length) return covering[0]!.matches(".beside-sidebar") ? find(sidebar, page) : covering;
  return find(sidebar, conversation, composer, panes);
}

function first(area: HTMLElement, preferred: string) {
  for (const selector of [preferred, controls]) {
    for (const element of area.querySelectorAll<HTMLElement>(selector)) {
      if (visible(element) && !element.matches(":disabled")) return element;
    }
  }
  return null;
}

let focusSidebarRow: (() => boolean) | undefined;

/** `focus` scrolls the sidebar to the open thread, else its first line, and focuses it; false when it has no line. */
export function registerSidebarFocus(focus: () => boolean) {
  focusSidebarRow = focus;
  return () => {
    if (focusSidebarRow === focus) focusSidebarRow = undefined;
  };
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
    const stops = findStops();
    const active = document.activeElement;
    const tab = active?.closest<HTMLElement>("[data-tab]")?.dataset.tab;
    const index = stops.findIndex(
      (area) => area.contains(active) || (tab !== undefined && area.dataset.tabContent === tab),
    );
    for (let i = 1; i <= stops.length; i++) {
      const start = index === -1 && by < 0 ? 0 : index;
      const area = stops[(start + by * i + stops.length) % stops.length]!;
      const last = memory.current.get(area);
      const back = last && area.contains(last) && visible(last) && !last.matches(":disabled") ? last : undefined;
      // The list draws only the rows in view: the open thread's may have to be scrolled to first.
      if (!back && area.matches(sidebar) && focusSidebarRow?.()) return;
      const target =
        back ??
        (area.matches([conversation, page, modal].join(","))
          ? area
          : first(
              area,
              area.matches(sidebar)
                ? "[data-session][aria-current=true],input"
                : "textarea,[contenteditable=true],input",
            ));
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
  if (field && visible(field) && !document.querySelector(modal)) field.focus({ preventScroll: true });
}
