// What a native window does with a press, a key or a selection, where a web view behaves as a web page. For the whole
// window at once, so no view has to know of it.
import { MotionGlobalConfig, hasReducedMotionListener, prefersReducedMotion } from "motion/react";
import { notify } from "./add-project-toasts";
import { watchFileDrops } from "./file-drop";
import { localeStore } from "./internationalization";
import { openLink, pressTitleTwice } from "./ipc";
import { watchWindow } from "./window-state";

const mac = navigator.userAgent.includes("Mac");
/** Whether a button of the pointer is down. */
let pressed = false;

export function installNative() {
  document.documentElement.dataset.native = "";
  if (mac) document.documentElement.dataset.mac = "";
  watchWindow();
  watchFileDrops(window);
  window.addEventListener("pointerdown", () => (pressed = true), true);
  for (const end of ["pointerup", "pointercancel", "blur"]) window.addEventListener(end, () => (pressed = false), true);
  window.addEventListener("focusin", plainField);
  window.addEventListener("focusin", keepSelection);
  window.addEventListener("mousedown", focusablePress, true);
  window.addEventListener("contextmenu", ownMenuOnly);
  window.addEventListener("keydown", clearSearch, true);
  window.addEventListener("keydown", pressDefaultButton);
  window.addEventListener("click", openOutside);
  // The kit takes a press beside an open menu at the window: what lies under the menu must not see it.
  document.addEventListener("pointerdown", (event) => event.defaultPrevented && event.stopImmediatePropagation(), true);
  selectOneViewOnly();
  if (mac) {
    pinchAsWheel();
    titlePresses();
  } else window.addEventListener("wheel", (event) => event.ctrlKey && event.preventDefault(), { passive: false });
}

/** The motion library knows only the system's setting, and reads it once as a component mounts. */
export function setReducedMotion(reduced: boolean) {
  // Set, or the library starts to follow the system's setting on its own.
  hasReducedMotionListener.current = true;
  prefersReducedMotion.current = reduced;
  MotionGlobalConfig.skipAnimations = reduced;
}

/** Paths, names, addresses and searches are not prose. What is written for people keeps the system's spelling. */
export function isProse(field: { tagName: string; spellcheck: boolean; getAttribute(name: string): string | null }) {
  if (field.tagName === "INPUT") return field.getAttribute("spellcheck") === "true";
  return field.spellcheck;
}

function plainField({ target }: Event) {
  if (!(target instanceof HTMLElement) || !target.matches("input, textarea, [contenteditable]") || isProse(target))
    return;
  target.spellcheck = false;
  target.setAttribute("autocorrect", "off");
  target.setAttribute("autocapitalize", "off");
}

/** A press into a field that selects its text on focus: WebKit would put the caret there as the button comes up. */
function keepSelection({ target: field }: Event) {
  if (!pressed || !(field instanceof HTMLInputElement) || !field.value) return;
  if (field.selectionStart !== 0 || field.selectionEnd !== field.value.length) return;
  window.addEventListener("mouseup", (event) => event.preventDefault(), { capture: true, once: true });
}

/** WebKit gives a pressed button no focus and takes it from the field that had it, unless the button has a tabindex. */
function focusablePress({ target }: Event) {
  if (!(target instanceof Element)) return;
  const control = target.closest<HTMLElement>("button, a[href], summary, select, input");
  if (control && !control.hasAttribute("tabindex")) control.tabIndex = 0;
}

type Box = Pick<DOMRect, "left" | "right" | "top" | "bottom">;

export const isOver = (boxes: Iterable<Box>, x: number, y: number) =>
  [...boxes].some((box) => box.left <= x && x <= box.right && box.top <= y && y <= box.bottom);

/** The system's own menu is for text: in a field and on a selection. Elsewhere it would offer to reload the page. */
function ownMenuOnly(event: MouseEvent) {
  if (event.defaultPrevented || !(event.target instanceof Element)) return;
  if (event.target.closest("input, textarea, [contenteditable]:not([contenteditable='false'])")) return;
  const selection = getSelection();
  if (selection && !selection.isCollapsed) {
    if (isOver(selection.getRangeAt(0).getClientRects(), event.clientX, event.clientY)) return;
  }
  event.preventDefault();
}

/** Escape empties a search field first; what the field is in closes on the next one. */
export function clearSearch(event: KeyboardEvent) {
  const field = event.target;
  if (event.key !== "Escape" || event.isComposing || !(field instanceof HTMLInputElement)) return;
  if (field.type !== "search" || !field.value || field.readOnly) return;
  event.preventDefault();
  event.stopImmediatePropagation();
  // As typed, so the page hears of it and undo brings the text back.
  field.select();
  document.execCommand("delete");
}

/** A link no view took opens in the system's browser: a web view would put the site in place of the app. */
export function openOutside(event: MouseEvent) {
  if (event.defaultPrevented || !(event.target instanceof Element)) return;
  const href = event.target.closest("a[href]")?.getAttribute("href");
  if (!href || !/^(https?|mailto):/i.test(href)) return;
  event.preventDefault();
  void openLink("", href).catch(() =>
    notify({ type: "warning", title: localeStore.get().translate("Could not open this link.") }),
  );
}

/** Return presses the one filled button of a dialog, unless what has the focus takes Return itself. */
export function pressDefaultButton(event: KeyboardEvent) {
  if (event.key !== "Enter" || event.defaultPrevented || event.isComposing || event.repeat) return;
  if (event.shiftKey || event.altKey || event.ctrlKey || event.metaKey || !(event.target instanceof Element)) return;
  const { target } = event;
  const dialog = target.closest(
    "[role='dialog']:not(.page-modal, .sidebar-overlay, [data-panels]), [role='alertdialog']",
  );
  if (
    !dialog ||
    target.closest(
      "[data-no-default], form, textarea, select, summary, a[href], [contenteditable], [role='menu'], [role='listbox']",
    )
  )
    return;
  if (
    target.matches("[aria-haspopup], [role='combobox'], [role='option'], [role='tab'], [role='treeitem'], [role='row']")
  )
    return;
  if (target.matches("button, [role='button']") && target.matches(":focus-visible")) return;
  const filled = dialog.querySelectorAll<HTMLButtonElement>(
    "[data-variant='primary']:not(:disabled, [aria-disabled='true'])",
  );
  if (filled.length !== 1) return;
  event.preventDefault();
  filled[0]!.click();
}

const VIEWS =
  "[data-select-scope], [role='dialog']:not(.page-modal), [role='alertdialog'], [role='document'], [role='log'], [data-diff-review], [data-slot='markdown'], pre";

/** Select All takes the view the user is in, as the selection of a page would take the sidebar and every button too. */
function selectOneViewOnly() {
  let last: Element | null = null;
  const note = ({ target }: Event) => {
    if (target instanceof Element && target !== document.body) last = target;
  };
  window.addEventListener("focusin", note);
  window.addEventListener("pointerdown", note, true);
  document.addEventListener("selectstart", (event) => {
    if (pressed || event.target !== document.body) return;
    event.preventDefault();
    // A reply is part of the transcript, not a view of its own.
    const view = last?.isConnected && (last.closest(".transcript") ?? last.closest(VIEWS));
    if (view) getSelection()!.selectAllChildren(view);
  });
}

/** The second press on a title bar is the system's to answer, and leaves the keyboard where it is like the first one. */
function titlePresses() {
  let second: MouseEvent | undefined;
  window.addEventListener("mousedown", (event) => {
    second = event.button === 0 && event.detail === 2 && onTitle(event.target) ? event : undefined;
    if (second) event.preventDefault();
  });
  document.addEventListener(
    "mouseup",
    (event) => {
      if (!second || event.detail !== 2) return;
      event.stopImmediatePropagation();
      if (event.clientX === second.clientX && event.clientY === second.clientY) void pressTitleTwice();
      second = undefined;
    },
    true,
  );
}

const onTitle = (target: EventTarget | null) =>
  target instanceof Element &&
  !!target
    .closest("button, a, input, select, textarea, label, summary, [role], [tabindex], [data-tauri-drag-region]")
    ?.matches("[data-tauri-drag-region='deep'], [data-tauri-drag-region='true']");

/** The wheel turn that scales by `ratio` in the views that zoom, which know a pinch as Chromium sends it. */
export const pinchDelta = (ratio: number) => -100 * Math.log(ratio);

/** WebKit tells of a pinch in gesture events of its own, and would scale the page. */
function pinchAsWheel() {
  type Pinch = MouseEvent & { scale: number };
  let scale = 1;
  window.addEventListener("gesturestart", (event) => {
    event.preventDefault();
    scale = 1;
  });
  window.addEventListener("gesturechange", (raw) => {
    raw.preventDefault();
    const event = raw as Pinch;
    const { clientX, clientY } = event;
    const deltaY = pinchDelta(event.scale / scale);
    scale = event.scale;
    const wheel = { bubbles: true, cancelable: true, composed: true, ctrlKey: true, clientX, clientY, deltaY };
    event.target?.dispatchEvent(new WheelEvent("wheel", wheel));
  });
}
